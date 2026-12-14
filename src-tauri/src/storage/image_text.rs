//! Resimlerden OCR ile okunan yazı (şema v8). Boş yazı "okundu, yazı yok" demektir.

use rusqlite::{params, Connection, OptionalExtension};

use super::{Result, Store};

pub(super) fn migrate_v8(conn: &Connection) -> rusqlite::Result<()> {
    conn.execute_batch(
        "BEGIN;
         CREATE TABLE image_text (
             item_id INTEGER PRIMARY KEY REFERENCES items(id) ON DELETE CASCADE,
             text    TEXT    NOT NULL
         );
         PRAGMA user_version = 8;
         COMMIT;",
    )
}

/// Aramada resimlerin yazısını da kapsayan koşul (`?1` LIKE kalıbıdır).
pub(super) const SEARCH_SQL: &str = "id IN (SELECT item_id FROM image_text WHERE text LIKE ?1 ESCAPE '\\')";

impl Store {
    /// Henüz okunmamış resimler, en yeniden eskiye.
    pub fn images_without_text(&self, limit: usize) -> Result<Vec<i64>> {
        let mut stmt = self.conn.prepare(
            "SELECT id FROM items WHERE kind = 'image' AND id NOT IN (SELECT item_id FROM image_text)
             ORDER BY last_used_at_ms DESC LIMIT ?1",
        )?;
        let ids = stmt.query_map([limit as i64], |r| r.get(0))?;
        Ok(ids.collect::<rusqlite::Result<_>>()?)
    }

    /// Okunması gereken resmin baytları; okunmuşsa, silinmişse ya da resim değilse `None`.
    pub fn image_needing_text(&self, id: i64) -> Result<Option<Vec<u8>>> {
        Ok(self
            .conn
            .query_row(
                "SELECT image FROM item_images WHERE item_id = ?1
                   AND item_id NOT IN (SELECT item_id FROM image_text)",
                [id],
                |r| r.get::<_, Option<Vec<u8>>>(0),
            )
            .optional()?
            .flatten())
    }

    /// Resimde okunan yazı; henüz okunmadıysa ya da yazı yoksa `None`.
    pub fn image_text(&self, id: i64) -> Result<Option<String>> {
        Ok(self
            .conn
            .query_row("SELECT text FROM image_text WHERE item_id = ?1", [id], |r| r.get::<_, String>(0))
            .optional()?
            .filter(|t| !t.is_empty()))
    }

    pub fn set_image_text(&self, id: i64, text: &str) -> Result<()> {
        // Öğe bu arada silindiyse yabancı anahtar ekler; sessizce geçilir.
        self.conn.execute(
            "INSERT OR REPLACE INTO image_text (item_id, text)
             SELECT ?1, ?2 WHERE EXISTS (SELECT 1 FROM items WHERE id = ?1)",
            params![id, text.trim()],
        )?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{at, store};
    use crate::watcher::{ClipContent, ClipItem};

    fn image(n: u8) -> ClipItem {
        let content = ClipContent::Image { bmp: vec![n; 16] };
        ClipItem { hash: content.content_hash(), content, source_app: None, captured_at: at(n as u64), origin: Default::default() }
    }

    #[test]
    fn image_text_is_found_by_search() {
        let mut s = store();
        let a = s.record(&image(1)).unwrap().id();
        let b = s.record(&image(2)).unwrap().id();
        assert_eq!(s.images_without_text(10).unwrap(), vec![b, a]);
        assert!(s.image_needing_text(a).unwrap().is_some());
        s.set_image_text(a, "  Fatura No 2026-118  ").unwrap();
        s.set_image_text(b, "").unwrap();
        assert_eq!(s.image_text(a).unwrap().as_deref(), Some("Fatura No 2026-118"));
        assert_eq!(s.image_text(b).unwrap(), None);
        assert_eq!(s.images_without_text(10).unwrap(), Vec::<i64>::new());
        assert!(s.image_needing_text(a).unwrap().is_none());
        let found: Vec<i64> = s.search("fatura", None, 10).unwrap().into_iter().map(|r| r.id).collect();
        assert_eq!(found, vec![a]);
        s.delete(a).unwrap();
        s.set_image_text(a, "late").unwrap();
        assert!(s.search("late", None, 10).unwrap().is_empty());
    }
}
