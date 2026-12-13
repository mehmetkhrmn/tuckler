//! Şifre kasası tablosu (şema v11). Değerler burada DPAPI ile şifreli
//! (`sealed`) durur; açmak `crate::vault` ile, doğrulamadan sonra yapılır.
//! Token biçiminde geçmişte bir satır kalır: `items.vault_id` kasadaki
//! kaydı gösterir ve satırın metni yalnızca maskeli etikettir.

use rusqlite::{params, Connection, OptionalExtension};
use serde::Serialize;

use super::{Result, Store, to_ms};
use std::time::SystemTime;

pub(super) fn migrate_v11(conn: &Connection) -> rusqlite::Result<()> {
    conn.execute_batch(
        "BEGIN;
         CREATE TABLE vault (
             id            INTEGER PRIMARY KEY,
             name          TEXT    NOT NULL DEFAULT '',
             sealed        BLOB    NOT NULL,
             source_app    TEXT,
             created_at_ms INTEGER NOT NULL
         );
         ALTER TABLE items ADD COLUMN vault_id INTEGER REFERENCES vault(id) ON DELETE CASCADE;
         PRAGMA user_version = 11;
         COMMIT;",
    )
}

/// Kasadaki bir kayıt; değerin kendisi yok.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VaultEntry {
    pub id: i64,
    pub name: String,
    pub source_app: Option<String>,
    pub created_at_ms: u64,
}

fn random_hash() -> Result<[u8; 32]> {
    let mut h = [0u8; 32];
    getrandom::fill(&mut h).map_err(|e| rusqlite::Error::ToSqlConversionFailure(Box::new(std::io::Error::other(e.to_string()))))?;
    Ok(h)
}

impl Store {
    pub fn vault_add(&self, name: &str, sealed: &[u8], source_app: Option<&str>, now: SystemTime) -> Result<i64> {
        self.conn.execute(
            "INSERT INTO vault (name, sealed, source_app, created_at_ms) VALUES (?1, ?2, ?3, ?4)",
            params![name.trim(), sealed, source_app, to_ms(now)],
        )?;
        Ok(self.conn.last_insert_rowid())
    }

    pub fn vault_entries(&self) -> Result<Vec<VaultEntry>> {
        let mut stmt = self
            .conn
            .prepare("SELECT id, name, source_app, created_at_ms FROM vault ORDER BY created_at_ms DESC, id DESC")?;
        let rows = stmt.query_map([], |r| {
            Ok(VaultEntry { id: r.get(0)?, name: r.get(1)?, source_app: r.get(2)?, created_at_ms: r.get::<_, i64>(3)? as u64 })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn vault_entry(&self, id: i64) -> Result<Option<VaultEntry>> {
        Ok(self.vault_entries()?.into_iter().find(|e| e.id == id))
    }

    pub fn vault_sealed(&self, id: i64) -> Result<Option<Vec<u8>>> {
        Ok(self.conn.query_row("SELECT sealed FROM vault WHERE id = ?1", [id], |r| r.get(0)).optional()?)
    }

    /// Kaydı ve (varsa) geçmişteki token satırını siler.
    pub fn vault_delete(&self, id: i64) -> Result<bool> {
        Ok(self.conn.execute("DELETE FROM vault WHERE id = ?1", [id])? == 1)
    }

    /// Adı değiştirir; token satırlarının etiketi de `label` olur.
    pub fn vault_rename(&self, id: i64, name: &str, label: &str) -> Result<bool> {
        let n = self.conn.execute("UPDATE vault SET name = ?2 WHERE id = ?1", params![id, name.trim()])?;
        self.conn.execute(
            "UPDATE items SET plain = ?2, size_bytes = ?3 WHERE vault_id = ?1",
            params![id, label, label.len() as i64],
        )?;
        Ok(n == 1)
    }

    /// Geçmişteki bir metin satırını token'a çevirir: içerik silinir, yerine etiket yazılır.
    pub fn make_token(&self, item_id: i64, vault_id: i64, label: &str) -> Result<bool> {
        let n = self.conn.execute(
            "UPDATE items SET vault_id = ?2, hash = ?3, kind = 'text', plain = ?4, html = NULL, rtf = NULL,
                              files = NULL, image = NULL, size_bytes = ?5, category = NULL, sensitive = 0
             WHERE id = ?1",
            params![item_id, vault_id, &random_hash()?[..], label, label.len() as i64],
        )?;
        self.conn.execute("DELETE FROM item_images WHERE item_id = ?1", [item_id])?;
        Ok(n == 1)
    }

    /// Kasaya doğrudan eklenen değer için geçmişe token satırı ekler.
    pub fn add_token(&self, vault_id: i64, label: &str, source_app: Option<&str>, now: SystemTime) -> Result<i64> {
        let at = to_ms(now);
        self.conn.execute(
            "INSERT INTO items (hash, kind, plain, size_bytes, source_app, created_at_ms, last_used_at_ms, vault_id)
             VALUES (?1, 'text', ?2, ?3, ?4, ?5, ?5, ?6)",
            params![&random_hash()?[..], label, label.len() as i64, source_app, at, vault_id],
        )?;
        Ok(self.conn.last_insert_rowid())
    }

    /// Satır bir token ise gösterdiği kasa kaydı.
    pub fn item_vault(&self, item_id: i64) -> Result<Option<i64>> {
        Ok(self
            .conn
            .query_row("SELECT vault_id FROM items WHERE id = ?1", [item_id], |r| r.get::<_, Option<i64>>(0))
            .optional()?
            .flatten())
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{at, store, text_item};
    use crate::watcher::ClipContent;

    #[test]
    fn moving_an_item_into_the_vault_as_a_token() {
        let mut s = store();
        let item = s.record(&text_item("Xk9#mP2$vL7q", at(1_000))).unwrap().id();
        let v = s.vault_add("GitHub", b"sealed-bytes", Some("chrome.exe"), at(2_000)).unwrap();
        assert!(s.make_token(item, v, "GitHub ••••••").unwrap());
        assert_eq!(s.item_vault(item).unwrap(), Some(v));
        let content = s.content(item).unwrap().unwrap();
        assert_eq!(content, ClipContent::Text { plain: "GitHub ••••••".into(), html: None, rtf: None });
        // Gerçek değer artık aranınca bulunmaz.
        assert!(s.search("Xk9", None, 10).unwrap().is_empty());
        assert_eq!(s.vault_sealed(v).unwrap().as_deref(), Some(&b"sealed-bytes"[..]));

        assert!(s.vault_rename(v, "Work GitHub", "Work GitHub ••••••").unwrap());
        assert_eq!(s.row(item).unwrap().unwrap().preview, "Work GitHub ••••••");
        // Kasa kaydı silinince token satırı da gider.
        assert!(s.vault_delete(v).unwrap());
        assert!(s.row(item).unwrap().is_none());
    }

    #[test]
    fn direct_vault_entries_and_tokens() {
        let s = store();
        let v = s.vault_add(" Bank ", b"x", None, at(5)).unwrap();
        let entries = s.vault_entries().unwrap();
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].name, "Bank");
        let t = s.add_token(v, "Bank ••••••", None, at(6)).unwrap();
        assert_eq!(s.item_vault(t).unwrap(), Some(v));
        assert_eq!(s.recent(10).unwrap()[0].id, t);
    }
}
