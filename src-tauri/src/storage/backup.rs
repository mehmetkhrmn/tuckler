//! Şifreli yedek: geçmişin tamamı aynı anahtarla şifreli ayrı bir dosyaya yazılır.
//! Yedeği açmak için o geçmişin kurtarma anahtarı gerekir.

use std::path::Path;

use super::{hex, Key, Store};

impl Store {
    /// Geçmişi `path` dosyasına şifreli kopyalar. Var olan dosyanın üstüne yazılır
    /// (kaydet penceresi bunu kullanıcıya zaten sorar).
    pub fn backup_to(&self, path: &Path, key: &Key) -> std::io::Result<()> {
        if path.exists() {
            std::fs::remove_file(path)?;
        }
        let path = path.to_string_lossy();
        // ATTACH'ın dosya adı parametreyle; anahtar biçimi sabit (64 hex).
        self.conn
            .execute(&format!("ATTACH DATABASE ?1 AS backup KEY \"x'{}'\"", hex(key)), [path.as_ref()])
            .map_err(std::io::Error::other)?;
        let done = self
            .conn
            .query_row("SELECT sqlcipher_export('backup')", [], |_| Ok(()))
            .and_then(|_| {
                let version: i32 = self.conn.query_row("PRAGMA user_version", [], |r| r.get(0))?;
                self.conn.execute_batch(&format!("PRAGMA backup.user_version = {version};"))
            });
        let detached = self.conn.execute_batch("DETACH DATABASE backup");
        done.map_err(std::io::Error::other)?;
        detached.map_err(std::io::Error::other)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{at, text_item};
    use super::super::StoreError;
    use super::*;

    #[test]
    fn backup_opens_with_the_same_key_only() {
        let dir = std::env::temp_dir().join(format!("tuckler-backup-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (db, copy) = (dir.join("history.db"), dir.join("copy.tuckler"));
        let key: Key = [9; 32];
        {
            let mut s = Store::open(&db, &key).unwrap();
            s.record(&text_item("first", at(1))).unwrap();
            s.record(&text_item("second", at(2))).unwrap();
            // Var olan dosyanın üstüne yazılır.
            std::fs::write(&copy, b"old").unwrap();
            s.backup_to(&copy, &key).unwrap();
        }
        let restored = Store::open(&copy, &key).unwrap();
        let texts: Vec<String> = restored.recent(10).unwrap().into_iter().map(|r| r.preview).collect();
        assert_eq!(texts, ["second", "first"]);
        drop(restored);
        assert!(matches!(Store::open(&copy, &[1; 32]), Err(StoreError::WrongKeyOrNotADatabase)));
        // Dosyada düz metin yoktur.
        let raw = std::fs::read(&copy).unwrap();
        assert!(!raw.windows(6).any(|w| w == b"second"));
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
