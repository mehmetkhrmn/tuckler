//! Resim önizlemeleri (şema v7). İlk istendiğinde üretilir ve saklanır;
//! öğe silinince önizlemesi de gider.

use rusqlite::{params, Connection, OptionalExtension};

use super::{Result, Store};
use crate::thumbnail;

pub(super) fn migrate_v7(conn: &Connection) -> rusqlite::Result<()> {
    conn.execute_batch(
        "BEGIN;
         CREATE TABLE thumbnails (
             item_id INTEGER PRIMARY KEY REFERENCES items(id) ON DELETE CASCADE,
             jpeg    BLOB    NOT NULL
         );
         PRAGMA user_version = 7;
         COMMIT;",
    )
}

impl Store {
    /// Resim öğesinin önizlemesi (JPEG). Resim değilse ya da okunamıyorsa `None`.
    /// Okunamayan resim için boş kayıt tutulur ki her seferinde yeniden denenmesin.
    pub fn thumbnail(&self, id: i64) -> Result<Option<Vec<u8>>> {
        let cached: Option<Vec<u8>> = self
            .conn
            .query_row("SELECT jpeg FROM thumbnails WHERE item_id = ?1", [id], |r| r.get(0))
            .optional()?;
        if let Some(jpeg) = cached {
            return Ok((!jpeg.is_empty()).then_some(jpeg));
        }
        let bmp: Option<Vec<u8>> = self
            .conn
            .query_row("SELECT image FROM items WHERE id = ?1 AND kind = 'image'", [id], |r| r.get(0))
            .optional()?
            .flatten();
        let Some(bmp) = bmp else { return Ok(None) };
        let jpeg = thumbnail::make(&bmp);
        self.conn.execute(
            "INSERT OR REPLACE INTO thumbnails (item_id, jpeg) VALUES (?1, ?2)",
            params![id, jpeg.as_deref().unwrap_or_default()],
        )?;
        Ok(jpeg)
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{at, store};
    use crate::thumbnail::tests::bmp;
    use crate::watcher::{ClipContent, ClipItem};

    fn image_item(bmp: Vec<u8>) -> ClipItem {
        let content = ClipContent::Image { bmp };
        ClipItem { hash: content.content_hash(), content, source_app: None, captured_at: at(1), origin: Default::default() }
    }

    #[test]
    fn thumbnails_are_made_once_and_go_with_the_item() {
        let mut s = store();
        let id = s.record(&image_item(bmp(800, 600))).unwrap().id();
        let first = s.thumbnail(id).unwrap().expect("thumbnail");
        assert_eq!(s.thumbnail(id).unwrap(), Some(first));
        let broken = s.record(&image_item(vec![1, 2, 3])).unwrap().id();
        assert_eq!(s.thumbnail(broken).unwrap(), None);
        assert_eq!(s.thumbnail(broken).unwrap(), None);
        assert!(s.delete(id).unwrap());
        let left: i64 = s.conn.query_row("SELECT COUNT(*) FROM thumbnails", [], |r| r.get(0)).unwrap();
        assert_eq!(left, 1);
    }
}
