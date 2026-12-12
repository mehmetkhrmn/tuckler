//! Snippetler (şema v12, OQ-99 – OQ-102). Projelere bağlı değildir.

use rusqlite::{params, Connection, OptionalExtension};

use super::{Result, Store, StoreError};
use crate::snippet::{self, Snippet};

pub(super) fn migrate_v12(conn: &Connection) -> rusqlite::Result<()> {
    conn.execute_batch(
        "BEGIN;
         CREATE TABLE snippets (
             id              INTEGER PRIMARY KEY,
             name            TEXT    NOT NULL UNIQUE COLLATE NOCASE,
             body            TEXT    NOT NULL,
             created_at_ms   INTEGER NOT NULL,
             last_used_at_ms INTEGER NOT NULL
         );
         PRAGMA user_version = 12;
         COMMIT;",
    )
}

/// Her snippetin kaç kez yapıştırıldığı (`{counter}`).
pub(super) fn migrate_v14(conn: &Connection) -> rusqlite::Result<()> {
    conn.execute_batch(
        "BEGIN;
         ALTER TABLE snippets ADD COLUMN uses INTEGER NOT NULL DEFAULT 0;
         PRAGMA user_version = 14;
         COMMIT;",
    )
}

fn read_snippet(r: &rusqlite::Row<'_>) -> rusqlite::Result<Snippet> {
    Ok(Snippet { id: r.get(0)?, name: r.get(1)?, body: r.get(2)?, last_used_at_ms: r.get(3)? })
}

fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

fn name_taken(e: &rusqlite::Error) -> bool {
    matches!(e, rusqlite::Error::SqliteFailure(f, _) if f.extended_code == rusqlite::ffi::SQLITE_CONSTRAINT_UNIQUE)
}

impl Store {
    /// Tüm snippetler: en son kullanılan önce, sonra ada göre.
    pub fn snippets(&self) -> Result<Vec<Snippet>> {
        let mut stmt = self.conn.prepare(
            "SELECT id, name, body, last_used_at_ms FROM snippets
             ORDER BY last_used_at_ms DESC, name COLLATE NOCASE",
        )?;
        let rows = stmt.query_map([], read_snippet)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn snippet(&self, id: i64) -> Result<Option<Snippet>> {
        Ok(self
            .conn
            .query_row("SELECT id, name, body, last_used_at_ms FROM snippets WHERE id = ?1", [id], read_snippet)
            .optional()?)
    }

    /// Yeni snippet ekler (`id` yoksa) ya da var olanı değiştirir.
    pub fn save_snippet(&self, id: Option<i64>, name: &str, body: &str) -> Result<Snippet> {
        let name = name.trim();
        snippet::check(name, body).map_err(|why| StoreError::InvalidSnippet(why.into()))?;
        let at = now_ms();
        let result = match id {
            Some(id) => self
                .conn
                .execute("UPDATE snippets SET name = ?2, body = ?3 WHERE id = ?1", params![id, name, body])
                .and_then(|n| if n == 1 { Ok(id) } else { Err(rusqlite::Error::QueryReturnedNoRows) }),
            None => self
                .conn
                .execute(
                    "INSERT INTO snippets (name, body, created_at_ms, last_used_at_ms) VALUES (?1, ?2, ?3, ?3)",
                    params![name, body, at],
                )
                .map(|_| self.conn.last_insert_rowid()),
        };
        let id = match result {
            Ok(id) => id,
            Err(e) if name_taken(&e) => return Err(StoreError::SnippetNameTaken),
            Err(rusqlite::Error::QueryReturnedNoRows) => return Err(StoreError::SnippetNotFound),
            Err(e) => return Err(e.into()),
        };
        self.snippet(id)?.ok_or(StoreError::SnippetNotFound)
    }

    pub fn delete_snippet(&self, id: i64) -> Result<bool> {
        Ok(self.conn.execute("DELETE FROM snippets WHERE id = ?1", [id])? == 1)
    }

    /// Yapıştırılınca en üste çıkar ve sayacı bir artar; yeni sayaç döner.
    pub fn touch_snippet(&self, id: i64) -> Result<u64> {
        Ok(self.conn.query_row(
            "UPDATE snippets SET last_used_at_ms = ?2, uses = uses + 1 WHERE id = ?1 RETURNING uses",
            params![id, now_ms()],
            |r| r.get(0),
        )?)
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::store;
    use crate::storage::StoreError;

    #[test]
    fn snippets_are_saved_edited_and_deleted() {
        let store = store();
        let a = store.save_snippet(None, " imza ", "Saygılarımla,\nMehmet").unwrap();
        assert_eq!(a.name, "imza");
        assert!(matches!(store.save_snippet(None, "IMZA", "x"), Err(StoreError::SnippetNameTaken)));
        assert!(matches!(store.save_snippet(None, "iki kelime", "x"), Err(StoreError::InvalidSnippet(_))));
        let b = store.save_snippet(None, "adres", "Ankara").unwrap();
        assert_eq!(store.touch_snippet(a.id).unwrap(), 1);
        assert_eq!(store.touch_snippet(a.id).unwrap(), 2);
        let edited = store.save_snippet(Some(b.id), "adres", "İstanbul").unwrap();
        assert_eq!(edited.body, "İstanbul");
        assert!(matches!(store.save_snippet(Some(999), "yok", "x"), Err(StoreError::SnippetNotFound)));
        assert_eq!(store.snippets().unwrap().len(), 2);
        assert!(store.delete_snippet(a.id).unwrap());
        assert_eq!(store.snippets().unwrap().iter().map(|s| s.name.as_str()).collect::<Vec<_>>(), ["adres"]);
    }
}
