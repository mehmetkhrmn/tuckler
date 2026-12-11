//! "Related" bağları (şema v10, OQ-88/OQ-89): hassas bir öğe, aynı uygulamada
//! kısa süre içinde kopyalanan öğelerle kendiliğinden bağlanır (ör. kullanıcı
//! adı ve ardından şifresi). Kullanıcı öğeleri elle de bağlayıp çözebilir.
//! Bağ yönsüzdür; (küçük kimlik, büyük kimlik) olarak bir kez saklanır.

use rusqlite::{params, Connection};

use super::{read_row, Result, Row, Store, ROW_COLUMNS};
use crate::user_category::app_key;

/// Kendiliğinden bağ için iki kopya arasındaki en uzun süre.
pub const RELATED_WINDOW_MS: u64 = 2 * 60 * 1000;

pub(super) fn migrate_v10(conn: &Connection) -> rusqlite::Result<()> {
    conn.execute_batch(
        "BEGIN;
         CREATE TABLE item_links (
             a      INTEGER NOT NULL REFERENCES items(id) ON DELETE CASCADE,
             b      INTEGER NOT NULL REFERENCES items(id) ON DELETE CASCADE,
             manual INTEGER NOT NULL DEFAULT 0,
             PRIMARY KEY (a, b),
             CHECK (a < b)
         );
         CREATE INDEX item_links_b ON item_links (b);
         PRAGMA user_version = 10;
         COMMIT;",
    )
}

fn ordered(x: i64, y: i64) -> (i64, i64) {
    if x < y { (x, y) } else { (y, x) }
}

impl Store {
    /// İki öğeyi bağlar. Aynı öğe ya da zaten bağlıysa bir şey yapmaz (elle bağ işareti eklenir).
    pub fn link_items(&self, x: i64, y: i64, manual: bool) -> Result<bool> {
        if x == y {
            return Ok(false);
        }
        let (a, b) = ordered(x, y);
        let n = self.conn.execute(
            "INSERT INTO item_links (a, b, manual) VALUES (?1, ?2, ?3)
             ON CONFLICT (a, b) DO UPDATE SET manual = MAX(manual, excluded.manual)",
            params![a, b, manual],
        )?;
        Ok(n > 0)
    }

    pub fn unlink_items(&self, x: i64, y: i64) -> Result<bool> {
        let (a, b) = ordered(x, y);
        Ok(self.conn.execute("DELETE FROM item_links WHERE a = ?1 AND b = ?2", params![a, b])? == 1)
    }

    /// Bir öğeyle bağlı öğeler, en son kullanılan önce.
    pub fn related(&self, id: i64) -> Result<Vec<Row>> {
        let mut stmt = self.conn.prepare(&format!(
            "SELECT {ROW_COLUMNS} FROM items WHERE id IN (
                 SELECT b FROM item_links WHERE a = ?1
                 UNION SELECT a FROM item_links WHERE b = ?1)
             ORDER BY last_used_at_ms DESC, id DESC"
        ))?;
        let rows = stmt.query_map([id], read_row)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Kendiliğinden bağlar: öğe hassassa aynı uygulamada ±2 dakika içinde kopyalanan
    /// bütün öğelerle, değilse yalnızca o aralıktaki hassas öğelerle bağlanır.
    /// Yeni bağ sayısını döndürür.
    pub fn auto_link(&self, id: i64) -> Result<usize> {
        let Some(item) = self.row(id)? else { return Ok(0) };
        let Some(app) = item.source_app.as_deref().map(app_key) else { return Ok(0) };
        let at = item.last_used_at_ms as i64;
        let window = RELATED_WINDOW_MS as i64;
        let mut stmt = self.conn.prepare(&format!(
            "SELECT {ROW_COLUMNS} FROM items
             WHERE id != ?1 AND source_app IS NOT NULL AND last_used_at_ms BETWEEN ?2 AND ?3
               AND (?4 OR sensitive = 1)"
        ))?;
        let rows: Vec<Row> = stmt
            .query_map(params![id, at - window, at + window, item.sensitive], read_row)?
            .collect::<rusqlite::Result<_>>()?;
        let mut linked = 0;
        for other in rows {
            if other.source_app.as_deref().map(app_key).as_deref() == Some(app.as_str()) {
                let (a, b) = ordered(id, other.id);
                linked += self.conn.execute(
                    "INSERT OR IGNORE INTO item_links (a, b, manual) VALUES (?1, ?2, 0)",
                    params![a, b],
                )?;
            }
        }
        Ok(linked)
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{at, store, text_item};
    use crate::watcher::{ClipContent, ClipItem};

    fn from_app(s: &str, app: &str, ms: u64) -> ClipItem {
        let content = ClipContent::Text { plain: s.into(), html: None, rtf: None };
        ClipItem { hash: content.content_hash(), content, source_app: Some(app.into()), captured_at: at(ms) }
    }

    fn ids(rows: Vec<super::Row>) -> Vec<i64> {
        let mut v: Vec<i64> = rows.into_iter().map(|r| r.id).collect();
        v.sort();
        v
    }

    #[test]
    fn sensitive_item_links_to_same_app_copies_close_in_time() {
        let mut s = store();
        let user = s.record(&from_app("mehmet", "C:\\Chrome\\chrome.exe", 100_000)).unwrap().id();
        let other_app = s.record(&from_app("notes", "notepad.exe", 110_000)).unwrap().id();
        let pass = s.record(&from_app("Xk9#mP2$vL7q", "chrome.exe", 130_000)).unwrap().id();
        let late = s.record(&from_app("much later", "chrome.exe", 600_000)).unwrap().id();
        s.mark_sensitive(pass).unwrap();
        assert_eq!(s.auto_link(pass).unwrap(), 1);
        assert_eq!(ids(s.related(pass).unwrap()), vec![user]);
        assert_eq!(ids(s.related(user).unwrap()), vec![pass]);
        assert!(s.related(other_app).unwrap().is_empty());
        assert!(s.related(late).unwrap().is_empty());

        // Sonradan aynı uygulamada kopyalanan öğe de hassas öğeye bağlanır.
        let next = s.record(&from_app("2fa 123456", "chrome.exe", 200_000)).unwrap().id();
        assert_eq!(s.auto_link(next).unwrap(), 1);
        assert_eq!(ids(s.related(pass).unwrap()), vec![user, next]);
        // Hassas olmayan iki öğe kendiliğinden bağlanmaz.
        assert!(!ids(s.related(next).unwrap()).contains(&user));
    }

    #[test]
    fn manual_links_and_deletes() {
        let mut s = store();
        let a = s.record(&text_item("a", at(1))).unwrap().id();
        let b = s.record(&text_item("b", at(2))).unwrap().id();
        assert!(!s.link_items(a, a, true).unwrap());
        assert!(s.link_items(b, a, true).unwrap());
        assert_eq!(ids(s.related(a).unwrap()), vec![b]);
        assert!(s.unlink_items(a, b).unwrap());
        assert!(s.related(a).unwrap().is_empty());
        s.link_items(a, b, true).unwrap();
        s.delete(b).unwrap();
        assert!(s.related(a).unwrap().is_empty());
    }
}
