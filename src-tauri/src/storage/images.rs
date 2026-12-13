//! Resimlerin baytları (şema v17), `items` satırından ayrı.
//!
//! SQLite, satırda büyük bir blobdan sonra gelen sütunu okumak için blobun bütün taşma
//! sayfalarını dolaşır (şifreli veritabanında her birini de çözer). Resim `items` içinde
//! dururken her liste sorgusu her ekran görüntüsü için megabaytlarca okuyordu.

use rusqlite::Connection;

pub(super) fn migrate_v17(conn: &Connection) -> rusqlite::Result<()> {
    conn.execute_batch(
        "BEGIN;
         CREATE TABLE item_images (
             item_id INTEGER PRIMARY KEY REFERENCES items(id) ON DELETE CASCADE,
             image   BLOB    NOT NULL
         );
         INSERT INTO item_images (item_id, image) SELECT id, image FROM items WHERE image IS NOT NULL;
         UPDATE items SET image = NULL WHERE image IS NOT NULL;
         PRAGMA user_version = 17;
         COMMIT;",
    )
}

#[cfg(test)]
mod tests {
    use super::super::tests::{at, store};
    use crate::watcher::{ClipContent, ClipItem};

    fn image(seed: u8) -> ClipItem {
        let content = ClipContent::Image { bmp: vec![seed; 64] };
        ClipItem { hash: content.content_hash(), content, source_app: None, captured_at: at(1), origin: Default::default() }
    }

    /// Resim ayrı tabloya yazılır, içerik oradan okunur; öğe silinince resmi de gider.
    #[test]
    fn images_live_in_their_own_table() {
        let mut s = store();
        let id = s.record(&image(9)).unwrap().id();
        let in_items: Option<Vec<u8>> = s.conn.query_row("SELECT image FROM items WHERE id = ?1", [id], |r| r.get(0)).unwrap();
        assert_eq!(in_items, None);
        assert_eq!(s.content(id).unwrap(), Some(ClipContent::Image { bmp: vec![9; 64] }));
        s.conn.execute("DELETE FROM items WHERE id = ?1", [id]).unwrap();
        let left: i64 = s.conn.query_row("SELECT COUNT(*) FROM item_images", [], |r| r.get(0)).unwrap();
        assert_eq!(left, 0);
    }

    /// Eski veritabanındaki resimler v17'de yeni tabloya taşınır.
    #[test]
    fn migration_moves_old_images() {
        let s = store();
        s.conn
            .execute_batch(
                "DROP TABLE item_images;
                 INSERT INTO items (hash, kind, image, size_bytes, created_at_ms, last_used_at_ms)
                 VALUES (x'01', 'image', x'0A0B', 2, 1, 1);",
            )
            .unwrap();
        super::migrate_v17(&s.conn).unwrap();
        let moved: Vec<u8> = s.conn.query_row("SELECT image FROM item_images", [], |r| r.get(0)).unwrap();
        assert_eq!(moved, vec![0x0A, 0x0B]);
        let old: i64 = s.conn.query_row("SELECT COUNT(*) FROM items WHERE image IS NOT NULL", [], |r| r.get(0)).unwrap();
        assert_eq!(old, 0);
    }
}
