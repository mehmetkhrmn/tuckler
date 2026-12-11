//! Hassas öğeler (şema v9): "Save anyway" ile kaydedilen gizli içerik.
//! Ayardaki süre dolunca kendiliğinden silinir; sabitlenenler kalır.

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use rusqlite::Connection;

use super::{Result, Store, to_ms};

pub(super) fn migrate_v9(conn: &Connection) -> rusqlite::Result<()> {
    conn.execute_batch(
        "BEGIN;
         ALTER TABLE items ADD COLUMN sensitive INTEGER NOT NULL DEFAULT 0;
         PRAGMA user_version = 9;
         COMMIT;",
    )
}

impl Store {
    /// Geçmişte kopya yapılmış uygulamaların adları (uygulama seçici için).
    pub fn source_apps(&self) -> Result<Vec<String>> {
        let mut stmt = self.conn.prepare(
            "SELECT source_app FROM items WHERE source_app IS NOT NULL
             GROUP BY lower(source_app) ORDER BY MAX(last_used_at_ms) DESC LIMIT 200",
        )?;
        let apps = stmt.query_map([], |r| r.get(0))?;
        Ok(apps.collect::<rusqlite::Result<_>>()?)
    }

    pub fn mark_sensitive(&self, id: i64) -> Result<()> {
        self.conn
            .execute("UPDATE items SET sensitive = 1 WHERE id = ?1", [id])?;
        Ok(())
    }

    /// Son kullanımı `now - lifetime` öncesinde kalan, sabitlenmemiş hassas öğeleri siler.
    pub fn purge_sensitive(&self, now: SystemTime, lifetime: Duration) -> Result<usize> {
        let cutoff = to_ms(now.checked_sub(lifetime).unwrap_or(UNIX_EPOCH));
        Ok(self.conn.execute(
            "DELETE FROM items WHERE sensitive = 1 AND pinned = 0 AND last_used_at_ms < ?1",
            [cutoff],
        )?)
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::super::tests::{at, store, text_item};

    #[test]
    fn sensitive_items_go_after_their_lifetime_unless_pinned() {
        let mut s = store();
        let secret = s
            .record(&text_item("Xk9#mP2$vL7q", at(1_000)))
            .unwrap()
            .id();
        let pinned = s.record(&text_item("hunter2!Q", at(1_000))).unwrap().id();
        let plain = s.record(&text_item("hello", at(1_000))).unwrap().id();
        s.mark_sensitive(secret).unwrap();
        s.mark_sensitive(pinned).unwrap();
        s.set_pinned(pinned, true).unwrap();
        assert!(s.row(secret).unwrap().unwrap().sensitive);
        assert!(!s.row(plain).unwrap().unwrap().sensitive);
        let hour = Duration::from_secs(3600);
        assert_eq!(s.purge_sensitive(at(1_000) + hour / 2, hour).unwrap(), 0);
        assert_eq!(s.purge_sensitive(at(1_000) + hour * 2, hour).unwrap(), 1);
        assert!(s.row(secret).unwrap().is_none());
        assert!(s.row(pinned).unwrap().is_some());
        assert!(s.row(plain).unwrap().is_some());
    }
}
