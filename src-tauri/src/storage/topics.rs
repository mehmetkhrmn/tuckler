//! Konu etiketleri (konu modeli).
//!
//! Bir kopyanın konusu `item_topics` satırıdır; `source`:
//! - `model`: modelin tahmini (olasılık `score`),
//! - `user`: kullanıcı seçti; modelin tahmini bunun üstüne yazılmaz.
//!
//! Boş adlı (`''`) satır "bakıldı, konu yok" demektir: `model` ise model emin
//! olamadı (bildirimde sorulabilir), `user` ise kullanıcı konuyu kaldırdı.
//!
//! Kullanıcı etiketlerinden öğrenilen model düzeltmeleri `topic_model` tablosunda
//! tek satır olarak durur (veritabanıyla birlikte şifreli).

use rusqlite::{params, Connection, OptionalExtension};

use super::{Result, Store};
use crate::topic::LABELS;

pub(super) fn migrate_v15(conn: &Connection) -> rusqlite::Result<()> {
    let tx = conn.unchecked_transaction()?;
    tx.execute_batch(
        "CREATE TABLE IF NOT EXISTS item_topics (
             item_id INTEGER NOT NULL REFERENCES items(id) ON DELETE CASCADE,
             topic   TEXT    NOT NULL,
             score   REAL    NOT NULL,
             source  TEXT    NOT NULL CHECK (source IN ('model', 'user')),
             PRIMARY KEY (item_id, topic)
         ) WITHOUT ROWID;
         CREATE INDEX IF NOT EXISTS item_topics_by_topic ON item_topics (topic);
         CREATE TABLE IF NOT EXISTS topic_model (
             id    INTEGER PRIMARY KEY CHECK (id = 1),
             delta BLOB    NOT NULL
         );
         PRAGMA user_version = 15;",
    )?;
    tx.commit()
}

/// Konu etiketi alabilecek kopyalar: kural kategorisi olmayan, gizli ya da kasada olmayan metin.
pub(super) const ELIGIBLE_SQL: &str = "kind = 'text' AND category IS NULL AND sensitive = 0 AND vault_id IS NULL";

/// Konudaki kopyalar için SQL koşulu. Etiket adı sabit listeden gelir.
pub(super) fn member_sql(topic: usize) -> String {
    format!("id IN (SELECT item_id FROM item_topics WHERE topic = '{}')", LABELS[topic])
}

/// Herhangi bir konusu olan kopyalar.
pub(super) const ANY_SQL: &str = "id IN (SELECT item_id FROM item_topics WHERE topic <> '')";

impl Store {
    /// Modelin etiketlerini yazar. Kullanıcının seçtiği bir konu varsa dokunmaz.
    pub fn set_model_topics(&self, id: i64, topics: &[(usize, f32)]) -> Result<()> {
        let tx = self.conn.unchecked_transaction()?;
        let user: bool = tx.query_row(
            "SELECT EXISTS (SELECT 1 FROM item_topics WHERE item_id = ?1 AND source = 'user')",
            [id],
            |r| r.get(0),
        )?;
        if !user {
            tx.execute("DELETE FROM item_topics WHERE item_id = ?1", [id])?;
            let rows: Vec<(&str, f32)> = if topics.is_empty() {
                vec![("", 0.0)]
            } else {
                topics.iter().map(|(t, score)| (LABELS[*t], *score)).collect()
            };
            for (name, score) in rows {
                tx.execute(
                    "INSERT INTO item_topics (item_id, topic, score, source)
                     SELECT ?1, ?2, ?3, 'model' WHERE EXISTS (SELECT 1 FROM items WHERE id = ?1)",
                    params![id, name, f64::from(score)],
                )?;
            }
        }
        tx.commit()?;
        Ok(())
    }

    /// Kullanıcının seçtiği konu; `None` konuyu kaldırır (model de bir daha yazmaz).
    /// Öğe silinmişse `false`.
    pub fn set_user_topic(&self, id: i64, topic: Option<usize>) -> Result<bool> {
        let tx = self.conn.unchecked_transaction()?;
        let exists: bool = tx.query_row("SELECT EXISTS (SELECT 1 FROM items WHERE id = ?1)", [id], |r| r.get(0))?;
        if exists {
            tx.execute("DELETE FROM item_topics WHERE item_id = ?1", [id])?;
            // "Konu yok" seçimi de saklanır; boş adlı bir satır modeli durdurur.
            let (name, score) = match topic {
                Some(t) => (LABELS[t], 1.0),
                None => ("", 0.0),
            };
            tx.execute(
                "INSERT INTO item_topics (item_id, topic, score, source) VALUES (?1, ?2, ?3, 'user')",
                params![id, name, score],
            )?;
        }
        tx.commit()?;
        Ok(exists)
    }

    /// Kopyanın konuları: (etiket, olasılık, kullanıcı mı), en güçlü önce.
    pub fn topics(&self, id: i64) -> Result<Vec<(usize, f32, bool)>> {
        let mut stmt = self.conn.prepare(
            "SELECT topic, score, source = 'user' FROM item_topics WHERE item_id = ?1 ORDER BY score DESC",
        )?;
        let rows = stmt.query_map([id], |r| Ok((r.get::<_, String>(0)?, r.get::<_, f64>(1)?, r.get::<_, bool>(2)?)))?;
        let mut out = Vec::new();
        for row in rows {
            let (name, score, user) = row?;
            if let Some(t) = crate::topic::label_index(&name) {
                out.push((t, score as f32, user));
            }
        }
        Ok(out)
    }

    /// Model bu kopyada emin olamadı mı (bildirimde konu sorulur).
    pub fn topic_unsure(&self, id: i64) -> Result<bool> {
        Ok(self.conn.query_row(
            "SELECT EXISTS (SELECT 1 FROM item_topics WHERE item_id = ?1 AND topic = '' AND source = 'model')",
            [id],
            |r| r.get(0),
        )?)
    }

    /// Konu başına kopya sayısı (etkin projede), `LABELS` sırasıyla.
    pub fn topic_counts(&self) -> Result<Vec<usize>> {
        let project = super::project_scope();
        (0..LABELS.len())
            .map(|t| {
                let n: i64 = self.conn.query_row(
                    &format!("SELECT COUNT(*) FROM items WHERE ({}) AND {project}", member_sql(t)),
                    [],
                    |r| r.get(0),
                )?;
                Ok(n as usize)
            })
            .collect()
    }

    /// Henüz bakılmamış uygun kopyalar, `after_id`'den büyük kimlikler artan sırada.
    pub fn text_for_topics(&self, after_id: i64, limit: usize) -> Result<Vec<(i64, String)>> {
        let mut stmt = self.conn.prepare(&format!(
            "SELECT id, plain FROM items
             WHERE id > ?1 AND {ELIGIBLE_SQL} AND plain IS NOT NULL
               AND id NOT IN (SELECT item_id FROM item_topics)
             ORDER BY id LIMIT ?2"
        ))?;
        let rows = stmt.query_map(params![after_id, limit as i64], |r| Ok((r.get(0)?, r.get(1)?)))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Kopyanın metni, yalnızca konu etiketi alabiliyorsa.
    pub fn text_for_topic(&self, id: i64) -> Result<Option<String>> {
        Ok(self
            .conn
            .query_row(
                &format!("SELECT plain FROM items WHERE id = ?1 AND {ELIGIBLE_SQL}"),
                [id],
                |r| r.get::<_, Option<String>>(0),
            )
            .optional()?
            .flatten())
    }

    pub fn model_delta(&self) -> Result<Option<Vec<u8>>> {
        Ok(self.conn.query_row("SELECT delta FROM topic_model WHERE id = 1", [], |r| r.get(0)).optional()?)
    }

    pub fn save_model_delta(&self, delta: &[u8]) -> Result<()> {
        self.conn.execute(
            "INSERT INTO topic_model (id, delta) VALUES (1, ?1) ON CONFLICT(id) DO UPDATE SET delta = excluded.delta",
            [delta],
        )?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{at, store, text_item};
    use super::super::Slice;
    use crate::topic::label_index;

    #[test]
    fn model_topics_replace_and_cascade() {
        let mut s = store();
        let id = s.record(&text_item("toplantı yarın", at(1_000))).unwrap().id();
        let work = label_index("work").unwrap();
        let news = label_index("news").unwrap();
        s.set_model_topics(id, &[(news, 0.6)]).unwrap();
        s.set_model_topics(id, &[(work, 0.9), (news, 0.55)]).unwrap();
        assert_eq!(s.topics(id).unwrap(), vec![(work, 0.9, false), (news, 0.55, false)]);
        assert_eq!(s.by_slice(Slice::Topic(work as u8), 10).unwrap().len(), 1);
        assert_eq!(s.by_slice(Slice::Topics, 10).unwrap().len(), 1);
        assert!(s.text_for_topics(0, 10).unwrap().is_empty());
        assert_eq!(s.topic_counts().unwrap()[work], 1);

        s.set_model_topics(id, &[]).unwrap();
        assert!(s.topics(id).unwrap().is_empty());
        assert!(s.topic_unsure(id).unwrap());
        assert!(s.by_slice(Slice::Topics, 10).unwrap().is_empty());
        assert!(s.text_for_topics(0, 10).unwrap().is_empty());

        s.delete(id).unwrap();
        assert!(s.topics(id).unwrap().is_empty());
        s.set_model_topics(id, &[(work, 0.9)]).unwrap();
        assert!(s.topics(id).unwrap().is_empty());
    }

    #[test]
    fn user_topic_wins_over_model() {
        let mut s = store();
        let id = s.record(&text_item("kargo geldi", at(1_000))).unwrap().id();
        let shop = label_index("shopping").unwrap();
        let food = label_index("food").unwrap();
        s.set_model_topics(id, &[(food, 0.7)]).unwrap();
        assert!(s.set_user_topic(id, Some(shop)).unwrap());
        s.set_model_topics(id, &[(food, 0.9)]).unwrap();
        assert_eq!(s.topics(id).unwrap(), vec![(shop, 1.0, true)]);

        assert!(s.set_user_topic(id, None).unwrap());
        s.set_model_topics(id, &[(food, 0.9)]).unwrap();
        assert!(s.topics(id).unwrap().is_empty());
        assert!(!s.topic_unsure(id).unwrap());
        assert!(s.by_slice(Slice::Topics, 10).unwrap().is_empty());
        assert!(!s.set_user_topic(9_999, Some(shop)).unwrap());
    }

    #[test]
    fn only_plain_text_without_category_is_eligible() {
        let mut s = store();
        let plain = s.record(&text_item("bugün hava güzel", at(1_000))).unwrap().id();
        let link = s.record(&text_item("https://example.com", at(2_000))).unwrap().id();
        let ids: Vec<i64> = s.text_for_topics(0, 10).unwrap().into_iter().map(|r| r.0).collect();
        assert_eq!(ids, vec![plain]);
        assert!(s.text_for_topic(link).unwrap().is_none());
        assert_eq!(s.text_for_topic(plain).unwrap().as_deref(), Some("bugün hava güzel"));
    }

    #[test]
    fn model_delta_round_trips() {
        let s = store();
        assert!(s.model_delta().unwrap().is_none());
        s.save_model_delta(&[1, 2, 3]).unwrap();
        s.save_model_delta(&[4, 5]).unwrap();
        assert_eq!(s.model_delta().unwrap(), Some(vec![4, 5]));
    }
}
