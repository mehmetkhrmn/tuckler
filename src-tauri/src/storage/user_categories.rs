//! Kullanıcı kategorileri (OQ-82 – OQ-87).
//!
//! Bir kopyanın bir kategoriyle bağı `item_user_categories` satırıdır; `source`:
//! - `rule`: kurala uyduğu için,
//! - `manual`: elle eklendi; kategorinin örneğidir,
//! - `suggested`: bir örneğe benziyor, kullanıcının onayını bekliyor,
//! - `rejected`: öneri reddedildi ya da elle çıkarıldı; bir daha eklenmez.

use rusqlite::{params, Connection, OptionalExtension};

use super::{read_row, Result, Row, Store, StoreError, ROW_COLUMNS};
use crate::user_category::{self, Rule, UserCategory};

/// Yeni bir örnekten sonra öneri için taranan en yeni kopya sayısı.
const SUGGEST_SCAN: i64 = 500;
/// Benzerlik için kullanılan en yeni örnek sayısı.
const MAX_EXAMPLES: i64 = 50;

/// Kategorideki (görünen) kopyalar için SQL koşulu.
pub(super) fn member_sql(id: i64) -> String {
    format!(
        "id IN (SELECT item_id FROM item_user_categories WHERE category_id = {id} AND source IN ('rule', 'manual'))"
    )
}

pub(super) fn migrate_v6(conn: &Connection) -> rusqlite::Result<()> {
    let tx = conn.unchecked_transaction()?;
    tx.execute_batch(
        "CREATE TABLE user_categories (
             id            INTEGER PRIMARY KEY,
             name          TEXT    NOT NULL UNIQUE COLLATE NOCASE,
             keywords      TEXT    NOT NULL,
             apps          TEXT    NOT NULL,
             pattern       TEXT,
             created_at_ms INTEGER NOT NULL
         );
         CREATE TABLE item_user_categories (
             item_id     INTEGER NOT NULL REFERENCES items(id) ON DELETE CASCADE,
             category_id INTEGER NOT NULL REFERENCES user_categories(id) ON DELETE CASCADE,
             source      TEXT    NOT NULL CHECK (source IN ('rule', 'manual', 'suggested', 'rejected')),
             PRIMARY KEY (item_id, category_id)
         ) WITHOUT ROWID;
         CREATE INDEX item_user_categories_by_category ON item_user_categories (category_id, source);
         PRAGMA user_version = 6;",
    )?;
    tx.commit()
}

/// Kopyanın kurallarda kullanılan metni: düz metin ya da dosya yolları.
fn text_of(plain: Option<String>, files: Option<String>) -> Option<String> {
    plain.or(files)
}

fn read_category(r: &rusqlite::Row<'_>) -> rusqlite::Result<UserCategory> {
    let list = |i: usize| -> rusqlite::Result<Vec<String>> {
        Ok(serde_json::from_str(&r.get::<_, String>(i)?).unwrap_or_default())
    };
    Ok(UserCategory { id: r.get(0)?, name: r.get(1)?, keywords: list(2)?, apps: list(3)?, pattern: r.get(4)? })
}

fn categories(conn: &Connection) -> rusqlite::Result<Vec<UserCategory>> {
    let mut stmt =
        conn.prepare("SELECT id, name, keywords, apps, pattern FROM user_categories ORDER BY created_at_ms, id")?;
    let rows = stmt.query_map([], read_category)?;
    rows.collect()
}

/// Kategorinin örneklerinin (elle eklenenler) kelimeleri.
fn example_tokens(conn: &Connection, category: i64) -> rusqlite::Result<Vec<std::collections::HashSet<String>>> {
    let mut stmt = conn.prepare(
        "SELECT i.plain, i.files FROM items i JOIN item_user_categories u ON u.item_id = i.id
         WHERE u.category_id = ?1 AND u.source = 'manual'
         ORDER BY i.last_used_at_ms DESC LIMIT ?2",
    )?;
    let rows = stmt.query_map(params![category, MAX_EXAMPLES], |r| Ok(text_of(r.get(0)?, r.get(1)?)))?;
    let mut out = Vec::new();
    for text in rows {
        if let Some(t) = text? {
            let tokens = user_category::tokens(&t);
            if !tokens.is_empty() {
                out.push(tokens);
            }
        }
    }
    Ok(out)
}

/// Yeni kaydedilen kopyayı kurallara ve örneklere göre kategorilere koyar.
pub(super) fn classify_new(conn: &Connection, item_id: i64) -> rusqlite::Result<()> {
    let (text, app): (Option<String>, Option<String>) = conn.query_row(
        "SELECT plain, files, source_app FROM items WHERE id = ?1",
        [item_id],
        |r| Ok((text_of(r.get(0)?, r.get(1)?), r.get(2)?)),
    )?;
    let tokens = text.as_deref().map(user_category::tokens);
    for c in categories(conn)? {
        // Kaydedilmiş kurallar kaydederken denetlendi; bozulduysa yalnız o kural atlanır.
        if let Ok(rule) = Rule::compile(&c)
            && rule.matches(text.as_deref(), app.as_deref())
        {
            conn.execute(
                "INSERT OR IGNORE INTO item_user_categories (item_id, category_id, source) VALUES (?1, ?2, 'rule')",
                params![item_id, c.id],
            )?;
            continue;
        }
        if let Some(tokens) = &tokens
            && example_tokens(conn, c.id)?.iter().any(|e| user_category::similar(tokens, e))
        {
            conn.execute(
                "INSERT OR IGNORE INTO item_user_categories (item_id, category_id, source) VALUES (?1, ?2, 'suggested')",
                params![item_id, c.id],
            )?;
        }
    }
    Ok(())
}

impl Store {
    /// Kullanıcı kategorileri, oluşturulma sırasıyla.
    pub fn user_categories(&self) -> Result<Vec<UserCategory>> {
        Ok(categories(&self.conn)?)
    }

    pub fn user_category(&self, id: i64) -> Result<Option<UserCategory>> {
        Ok(self
            .conn
            .query_row("SELECT id, name, keywords, apps, pattern FROM user_categories WHERE id = ?1", [id], read_category)
            .optional()?)
    }

    /// Kategoriyi oluşturur (`id` 0) ya da günceller; sonra bütün kopyaları
    /// kurala göre yeniden tarar (OQ-86). Elle eklenenler ve çıkarılanlar korunur.
    pub fn save_user_category(&self, c: UserCategory) -> Result<UserCategory> {
        let c = c.cleaned();
        let rule = Rule::compile(&c).map_err(|e| StoreError::InvalidCategory(e.to_string()))?;
        let keywords = serde_json::to_string(&c.keywords).expect("strings serialize");
        let apps = serde_json::to_string(&c.apps).expect("strings serialize");
        let taken = |e: rusqlite::Error| {
            if matches!(&e, rusqlite::Error::SqliteFailure(f, _) if f.extended_code == rusqlite::ffi::SQLITE_CONSTRAINT_UNIQUE) {
                StoreError::CategoryNameTaken
            } else {
                e.into()
            }
        };
        let tx = self.conn.unchecked_transaction()?;
        let id = if c.id == 0 {
            tx.execute(
                "INSERT INTO user_categories (name, keywords, apps, pattern, created_at_ms) VALUES (?1, ?2, ?3, ?4, ?5)",
                params![c.name, keywords, apps, c.pattern, super::to_ms(std::time::SystemTime::now())],
            )
            .map_err(taken)?;
            tx.last_insert_rowid()
        } else {
            let n = tx
                .execute(
                    "UPDATE user_categories SET name = ?2, keywords = ?3, apps = ?4, pattern = ?5 WHERE id = ?1",
                    params![c.id, c.name, keywords, apps, c.pattern],
                )
                .map_err(taken)?;
            if n == 0 {
                return Err(StoreError::CategoryNotFound);
            }
            c.id
        };
        tx.execute("DELETE FROM item_user_categories WHERE category_id = ?1 AND source = 'rule'", [id])?;
        {
            let mut stmt = tx.prepare("SELECT id, plain, files, source_app FROM items")?;
            let rows = stmt.query_map([], |r| Ok((r.get::<_, i64>(0)?, text_of(r.get(1)?, r.get(2)?), r.get::<_, Option<String>>(3)?)))?;
            for row in rows {
                let (item, text, app) = row?;
                if rule.matches(text.as_deref(), app.as_deref()) {
                    // Öneri kurala uyunca kurala döner; elle çıkarılan (rejected) çıkarılmış kalır.
                    tx.execute(
                        "INSERT INTO item_user_categories (item_id, category_id, source) VALUES (?1, ?2, 'rule')
                         ON CONFLICT (item_id, category_id) DO UPDATE SET source = 'rule' WHERE source = 'suggested'",
                        params![item, id],
                    )?;
                }
            }
        }
        tx.commit()?;
        self.user_category(id)?.ok_or(StoreError::CategoryNotFound)
    }

    /// Kategoriyi siler; kopyalar kalır.
    pub fn delete_user_category(&self, id: i64) -> Result<()> {
        if self.conn.execute("DELETE FROM user_categories WHERE id = ?1", [id])? == 0 {
            return Err(StoreError::CategoryNotFound);
        }
        Ok(())
    }

    /// Kopyayı elle kategoriye ekler ya da çıkarır (OQ-87). Öneriyi kabul etmek
    /// eklemek, reddetmek çıkarmaktır. Eklenen kopya örnek olur ve benzer
    /// kopyalar öneri olarak gelir (OQ-83).
    pub fn set_in_user_category(&self, item: i64, category: i64, on: bool) -> Result<()> {
        let source = if on { "manual" } else { "rejected" };
        let tx = self.conn.unchecked_transaction()?;
        tx.execute(
            "INSERT INTO item_user_categories (item_id, category_id, source) VALUES (?1, ?2, ?3)
             ON CONFLICT (item_id, category_id) DO UPDATE SET source = excluded.source",
            params![item, category, source],
        )?;
        if on {
            let examples = example_tokens(&tx, category)?;
            let mut stmt = tx.prepare(
                "SELECT id, plain, files FROM items
                 WHERE id NOT IN (SELECT item_id FROM item_user_categories WHERE category_id = ?1)
                 ORDER BY last_used_at_ms DESC LIMIT ?2",
            )?;
            let candidates: Vec<(i64, Option<String>)> = stmt
                .query_map(params![category, SUGGEST_SCAN], |r| Ok((r.get(0)?, text_of(r.get(1)?, r.get(2)?))))?
                .collect::<rusqlite::Result<_>>()?;
            drop(stmt);
            for (id, text) in candidates {
                let Some(text) = text else { continue };
                let tokens = user_category::tokens(&text);
                if examples.iter().any(|e| user_category::similar(&tokens, e)) {
                    tx.execute(
                        "INSERT OR IGNORE INTO item_user_categories (item_id, category_id, source) VALUES (?1, ?2, 'suggested')",
                        params![id, category],
                    )?;
                }
            }
        }
        tx.commit()?;
        Ok(())
    }

    /// Kopyanın içinde göründüğü kullanıcı kategorileri.
    pub fn item_user_categories(&self, item: i64) -> Result<Vec<i64>> {
        let mut stmt = self.conn.prepare(
            "SELECT category_id FROM item_user_categories WHERE item_id = ?1 AND source IN ('rule', 'manual')",
        )?;
        let rows = stmt.query_map([item], |r| r.get(0))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Kategori için onay bekleyen öneriler, en son kullanılan önce.
    pub fn user_category_suggestions(&self, category: i64, limit: usize) -> Result<Vec<Row>> {
        let mut stmt = self.conn.prepare(&format!(
            "SELECT {ROW_COLUMNS} FROM items
             WHERE id IN (SELECT item_id FROM item_user_categories WHERE category_id = ?1 AND source = 'suggested')
             ORDER BY last_used_at_ms DESC, id DESC LIMIT ?2"
        ))?;
        let rows = stmt.query_map(params![category, limit as i64], read_row)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{at, store, text_item};
    use super::*;
    use crate::storage::Slice;

    fn work(keywords: &[&str]) -> UserCategory {
        UserCategory {
            id: 0,
            name: "Work".into(),
            keywords: keywords.iter().map(|s| s.to_string()).collect(),
            apps: vec![],
            pattern: None,
        }
    }

    #[test]
    fn creating_a_category_scans_old_copies_and_new_copies_follow() {
        let mut s = store();
        let old = s.record(&text_item("Ekim faturası", at(1))).unwrap().id();
        s.record(&text_item("selam", at(2))).unwrap();
        let c = s.save_user_category(work(&["fatura"])).unwrap();
        let slice = Slice::User(c.id);
        assert_eq!(s.by_slice(slice, 10).unwrap().iter().map(|r| r.id).collect::<Vec<_>>(), [old]);
        let new = s.record(&text_item("Kasım FATURA", at(3))).unwrap().id();
        assert_eq!(s.by_slice(slice, 10).unwrap().len(), 2);
        assert_eq!(s.item_user_categories(new).unwrap(), [c.id]);
        // Kurallar değişince kurala uyanlar yeniden hesaplanır.
        s.save_user_category(UserCategory { keywords: vec!["selam".into()], ..c.clone() }).unwrap();
        assert_eq!(s.by_slice(slice, 10).unwrap().len(), 1);
    }

    #[test]
    fn names_are_unique_and_rules_are_checked() {
        let s = store();
        s.save_user_category(work(&["a"])).unwrap();
        assert!(matches!(s.save_user_category(UserCategory { name: "work".into(), ..work(&["b"]) }), Err(StoreError::CategoryNameTaken)));
        assert!(matches!(s.save_user_category(work(&[])), Err(StoreError::InvalidCategory(_))));
        assert!(matches!(s.delete_user_category(99), Err(StoreError::CategoryNotFound)));
    }

    #[test]
    fn manual_add_and_remove_survive_rule_edits() {
        let mut s = store();
        let a = s.record(&text_item("fatura", at(1))).unwrap().id();
        let b = s.record(&text_item("başka bir şey", at(2))).unwrap().id();
        let c = s.save_user_category(work(&["fatura"])).unwrap();
        s.set_in_user_category(b, c.id, true).unwrap();
        s.set_in_user_category(a, c.id, false).unwrap();
        s.save_user_category(c.clone()).unwrap();
        let ids: Vec<i64> = s.by_slice(Slice::User(c.id), 10).unwrap().iter().map(|r| r.id).collect();
        assert_eq!(ids, [b]);
        // Kategori silinince kopyalar kalır.
        s.delete_user_category(c.id).unwrap();
        assert_eq!(s.by_slice(Slice::Recent, 10).unwrap().len(), 2);
    }

    #[test]
    fn examples_bring_suggestions_that_can_be_accepted_or_rejected() {
        let mut s = store();
        let c = s.save_user_category(UserCategory { apps: vec!["nothing.exe".into()], ..work(&[]) }).unwrap();
        let example = s.record(&text_item("Sprint planning notes team Alpha", at(1))).unwrap().id();
        let older = s.record(&text_item("planning notes for team Alpha", at(2))).unwrap().id();
        s.record(&text_item("grocery list milk eggs", at(3))).unwrap();
        s.set_in_user_category(example, c.id, true).unwrap();
        let ids = |rows: Vec<Row>| rows.iter().map(|r| r.id).collect::<Vec<_>>();
        assert_eq!(ids(s.user_category_suggestions(c.id, 10).unwrap()), [older], "existing look-alikes are suggested");
        let fresh = s.record(&text_item("Alpha team planning notes v2", at(4))).unwrap().id();
        assert_eq!(ids(s.user_category_suggestions(c.id, 10).unwrap()), [fresh, older], "new look-alikes too");
        // Öneriler kategoride görünmez; kabul edilince görünür.
        assert_eq!(ids(s.by_slice(Slice::User(c.id), 10).unwrap()), [example]);
        s.set_in_user_category(fresh, c.id, true).unwrap();
        s.set_in_user_category(older, c.id, false).unwrap();
        assert!(s.user_category_suggestions(c.id, 10).unwrap().is_empty());
        assert_eq!(ids(s.by_slice(Slice::User(c.id), 10).unwrap()), [fresh, example]);
    }
}
