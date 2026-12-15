//! Kopyayı düzenleme, toplu silme, sabitlenmemişleri temizleme ve filtreli arama.

use rusqlite::{params, OptionalExtension};

use super::{Result, Row, Slice, Store};
use crate::category;
use crate::search_filter::Filter;
use crate::watcher::ClipContent;

/// Filtre yalnızken (arama yazısı boş) bakılan en fazla satır.
const FILTER_SCAN: usize = 5000;

/// Düzenlemenin sonucu.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Edited {
    Done,
    /// Yalnızca kasada olmayan metin kopyaları düzenlenir.
    NotText,
    /// Aynı metin geçmişte zaten var (o kopyanın kimliği).
    Duplicate(i64),
}

impl Store {
    /// Metin kopyasının içeriğini değiştirir. Biçimli hali (HTML/RTF) atılır, kategori
    /// yeniden belirlenir; eski metinden çıkarılan bağ anahtarları ve benzerlik vektörü
    /// silinir (konu etiketi çağıran tarafından yeniden verilir).
    pub fn edit_text(&mut self, id: i64, text: &str) -> Result<Edited> {
        let tx = self.conn.transaction()?;
        let editable: Option<bool> = tx
            .query_row("SELECT kind = 'text' AND vault_id IS NULL FROM items WHERE id = ?1", [id], |r| r.get(0))
            .optional()?;
        if editable != Some(true) {
            return Ok(Edited::NotText);
        }
        let content = ClipContent::Text { plain: text.to_string(), html: None, rtf: None };
        let hash = content.content_hash();
        let other: Option<i64> = tx
            .query_row("SELECT id FROM items WHERE hash = ?1 AND id <> ?2", params![&hash[..], id], |r| r.get(0))
            .optional()?;
        if let Some(other) = other {
            return Ok(Edited::Duplicate(other));
        }
        tx.execute(
            "UPDATE items SET plain = ?2, html = NULL, rtf = NULL, hash = ?3, size_bytes = ?4, category = ?5
             WHERE id = ?1",
            params![
                id,
                text,
                &hash[..],
                content.size_bytes() as i64,
                category::classify_on_disk(text).map(category::Category::id)
            ],
        )?;
        tx.execute("DELETE FROM item_keys WHERE item_id = ?1", [id])?;
        tx.execute("DELETE FROM item_vectors WHERE item_id = ?1", [id])?;
        tx.commit()?;
        Ok(Edited::Done)
    }

    /// Verilen kopyaları siler; silinen sayısını döndürür.
    pub fn delete_many(&mut self, ids: &[i64]) -> Result<usize> {
        let tx = self.conn.transaction()?;
        let mut n = 0;
        for id in ids {
            n += tx.execute("DELETE FROM items WHERE id = ?1", [id])?;
        }
        tx.commit()?;
        Ok(n)
    }

    /// Sabitlenmemiş bütün kopyaları siler. Kasa kayıtları kalır (kasadan silinir).
    pub fn clear_unpinned(&self) -> Result<usize> {
        Ok(self.conn.execute("DELETE FROM items WHERE pinned = 0 AND vault_id IS NULL", [])?)
    }

    /// `search_with` + filtreler. Arama yazısı boşsa yalnızca filtrelere uyanlar gelir.
    pub fn search_filtered(
        &self,
        query: &str,
        filter: &Filter,
        within: Option<Slice>,
        limit: usize,
        fuzzy: bool,
    ) -> Result<Vec<Row>> {
        if filter.is_empty() {
            return self.search_with(query, within, limit, fuzzy);
        }
        let candidates = if query.trim().is_empty() {
            let scope = within.unwrap_or(Slice::Recent).sql_filter();
            let mut stmt = self.conn.prepare(&format!(
                "SELECT {} FROM items WHERE ({scope}) ORDER BY last_used_at_ms DESC, id DESC LIMIT ?1",
                super::ROW_COLUMNS
            ))?;
            let rows = stmt.query_map([FILTER_SCAN as i64], super::read_row)?;
            rows.collect::<rusqlite::Result<Vec<_>>>()?
        } else {
            self.search_with(query, within, FILTER_SCAN.min(limit * 20), fuzzy)?
        };
        Ok(candidates.into_iter().filter(|r| filter.matches(r)).take(limit).collect())
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{at, store, text_item};
    use super::*;
    use crate::category::Category;
    use crate::search_filter;

    #[test]
    fn edit_changes_text_category_and_search() {
        let mut s = store();
        let id = s.record(&text_item("helo wrld", at(1))).unwrap().id();
        assert_eq!(s.edit_text(id, "https://example.com").unwrap(), Edited::Done);
        let row = s.row(id).unwrap().unwrap();
        assert_eq!(row.category, Some(Category::Link));
        assert_eq!(s.search_with("example", None, 10, false).unwrap().len(), 1);
        assert!(s.search_with("wrld", None, 10, false).unwrap().is_empty());
        // Aynı metin tekrar kopyalanınca düzenlenmiş kopya öne gelir, yenisi açılmaz.
        let again = s.record(&text_item("https://example.com", at(2))).unwrap().id();
        assert_eq!(again, id);
    }

    #[test]
    fn edit_refuses_duplicates_and_images() {
        let mut s = store();
        let a = s.record(&text_item("one", at(1))).unwrap().id();
        let b = s.record(&text_item("two", at(2))).unwrap().id();
        assert_eq!(s.edit_text(b, "one").unwrap(), Edited::Duplicate(a));
        let img = ClipContent::Image { bmp: vec![1; 16] };
        let item = crate::watcher::ClipItem {
            hash: img.content_hash(),
            content: img,
            source_app: None,
            captured_at: at(3),
            origin: Default::default(),
        };
        let i = s.record(&item).unwrap().id();
        assert_eq!(s.edit_text(i, "x").unwrap(), Edited::NotText);
        assert_eq!(s.edit_text(999, "x").unwrap(), Edited::NotText);
    }

    #[test]
    fn bulk_delete_and_clear_keep_pinned() {
        let mut s = store();
        let ids: Vec<i64> = (1..=4).map(|n| s.record(&text_item(&format!("t{n}"), at(n))).unwrap().id()).collect();
        assert_eq!(s.delete_many(&ids[..2]).unwrap(), 2);
        s.set_pinned(ids[3], true).unwrap();
        assert_eq!(s.clear_unpinned().unwrap(), 1);
        let left: Vec<i64> = s.recent(10).unwrap().into_iter().map(|r| r.id).collect();
        assert_eq!(left, vec![ids[3]]);
    }

    #[test]
    fn filters_narrow_search() {
        let mut s = store();
        let day = 24 * 60 * 60 * 1000;
        let link = s.record(&text_item("https://example.com/report", at(10 * day))).unwrap().id();
        let mut other = text_item("report draft", at(10 * day + 1));
        other.source_app = Some("WINWORD.EXE".into());
        let word = s.record(&other).unwrap().id();
        let old = s.record(&text_item("old report", at(2 * day))).unwrap().id();
        let ids = |q: &str| -> Vec<i64> {
            let (rest, f) = search_filter::parse(q, 10 * day as i64, 10 * day as i64 + 1000);
            s.search_filtered(&rest, &f, None, 10, false).unwrap().into_iter().map(|r| r.id).collect()
        };
        assert_eq!(ids("report"), vec![word, link, old]);
        assert_eq!(ids("report today"), vec![word, link]);
        assert_eq!(ids("type:link"), vec![link]);
        assert_eq!(ids("app:winword"), vec![word]);
        assert_eq!(ids("report son 30 gün"), vec![word, link, old]);
        assert_eq!(ids("report son 2 gün"), vec![word, link]);
    }
}
