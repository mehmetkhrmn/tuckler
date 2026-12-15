//! Kopyalara kullanıcının yazdığı kısa notlar (şema v18). Aramada notlar da bulunur.

use rusqlite::{params, Connection};

use super::{Result, Store};

/// Notun en uzun hali (karakter).
pub const MAX_NOTE: usize = 200;

pub(super) fn migrate_v18(conn: &Connection) -> rusqlite::Result<()> {
    conn.execute_batch(
        "BEGIN;
         CREATE TABLE item_notes (
             item_id INTEGER PRIMARY KEY REFERENCES items(id) ON DELETE CASCADE,
             note    TEXT    NOT NULL
         );
         PRAGMA user_version = 18;
         COMMIT;",
    )
}

/// Aramada notu eşleşen kopyalar (`?1` LIKE kalıbı).
pub(super) const SEARCH_SQL: &str = "id IN (SELECT item_id FROM item_notes WHERE note LIKE ?1 ESCAPE '\\')";

impl Store {
    /// Notu yazar; boş not silinir. Satır sonları boşluk olur, uzunluk kısaltılır.
    pub fn set_note(&self, id: i64, note: &str) -> Result<()> {
        let note: String = note.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(MAX_NOTE).collect();
        if note.is_empty() {
            self.conn.execute("DELETE FROM item_notes WHERE item_id = ?1", [id])?;
        } else {
            self.conn.execute(
                "INSERT INTO item_notes (item_id, note) VALUES (?1, ?2)
                 ON CONFLICT(item_id) DO UPDATE SET note = excluded.note",
                params![id, note],
            )?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{at, store};
    use crate::watcher::{ClipContent, ClipItem};

    fn text(s: &str) -> ClipItem {
        let content = ClipContent::Text { plain: s.into(), html: None, rtf: None };
        ClipItem { hash: content.content_hash(), content, source_app: None, captured_at: at(1), origin: Default::default() }
    }

    #[test]
    fn notes_show_up_and_are_searchable() {
        let mut s = store();
        let id = s.record(&text("4471-2290")).unwrap().id();
        assert_eq!(s.row(id).unwrap().unwrap().note, None);
        s.set_note(id, "  kargo\n takip  ").unwrap();
        assert_eq!(s.row(id).unwrap().unwrap().note.as_deref(), Some("kargo takip"));
        assert_eq!(s.search("kargo", None, 10).unwrap().iter().map(|r| r.id).collect::<Vec<_>>(), vec![id]);
        s.set_note(id, " ").unwrap();
        assert_eq!(s.row(id).unwrap().unwrap().note, None);
        assert!(s.search("kargo", None, 10).unwrap().is_empty());
    }

    #[test]
    fn long_notes_are_cut() {
        let mut s = store();
        let id = s.record(&text("x")).unwrap().id();
        s.set_note(id, &"a".repeat(500)).unwrap();
        assert_eq!(s.row(id).unwrap().unwrap().note.unwrap().len(), super::MAX_NOTE);
    }
}
