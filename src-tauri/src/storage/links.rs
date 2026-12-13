//! "Related" bağları (şema v10, OQ-88/OQ-89): hassas bir öğe, aynı uygulamada
//! kısa süre içinde kopyalanan öğelerle kendiliğinden bağlanır (ör. kullanıcı
//! adı ve ardından şifresi). Kullanıcı öğeleri elle de bağlayıp çözebilir.
//! Bağ yönsüzdür; (küçük kimlik, büyük kimlik) olarak bir kez saklanır.
//!
//! Şema v16 (13 Ara 2026): her bağın bir türü var (`relate::LinkKind`): hassas, elle,
//! aynı sekme, yapıştır → kopyala, ortak değer, benzer, görselden. Kullanıcının çözdüğü
//! kendiliğinden bağ silinmez, `removed` olur; böylece aynı kural onu yeniden kurmaz.
//! Ayarlarda kapatılan türün bağları gösterilmez ve yenisi kurulmaz.

use rusqlite::{params, Connection, OptionalExtension};

use super::{read_row, Result, Row, Store, ROW_COLUMNS};
use crate::relate::{self, LinkKind};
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

pub(super) fn migrate_v16(conn: &Connection) -> rusqlite::Result<()> {
    conn.execute_batch(
        "BEGIN;
         ALTER TABLE item_links ADD COLUMN kind TEXT NOT NULL DEFAULT 'sensitive';
         UPDATE item_links SET kind = 'manual' WHERE manual = 1;
         ALTER TABLE items ADD COLUMN context INTEGER;
         ALTER TABLE items ADD COLUMN context_at_ms INTEGER;
         CREATE INDEX items_context_at ON items (context_at_ms);
         CREATE TABLE item_keys (
             item_id INTEGER NOT NULL REFERENCES items(id) ON DELETE CASCADE,
             kind    TEXT    NOT NULL,
             hash    INTEGER NOT NULL,
             PRIMARY KEY (item_id, hash)
         ) WITHOUT ROWID;
         CREATE INDEX item_keys_hash ON item_keys (hash);
         CREATE TABLE item_vectors (
             item_id INTEGER PRIMARY KEY REFERENCES items(id) ON DELETE CASCADE,
             vec     BLOB    NOT NULL
         );
         PRAGMA user_version = 16;
         COMMIT;",
    )
}

/// Bağlı bir öğe ve bağın türü. Ortak değer bağında `shared` hangi tür değer
/// olduğunu söyler ("iban", "email", "phone", "number"); değerin kendisi yok.
#[derive(Debug, Clone)]
pub struct RelatedRow {
    pub row: Row,
    pub kind: LinkKind,
    pub shared: Option<String>,
}

fn ordered(x: i64, y: i64) -> (i64, i64) {
    if x < y { (x, y) } else { (y, x) }
}

impl Store {
    /// İki öğeyi elle bağlar (`manual`) ya da hassas bağ kurar. Aynı öğe ya da zaten
    /// bağlıysa bir şey yapmaz; elle bağ var olan bağı "elle"ye çevirir.
    pub fn link_items(&self, x: i64, y: i64, manual: bool) -> Result<bool> {
        self.link(x, y, if manual { LinkKind::Manual } else { LinkKind::Sensitive })
    }

    /// İki öğeyi verilen türle bağlar. Kendiliğinden bağ var olan (çözülmüş olanlar dahil)
    /// bağa dokunmaz; elle bağ her zaman "elle" olur. Öğelerden biri yoksa `false`.
    pub fn link(&self, x: i64, y: i64, kind: LinkKind) -> Result<bool> {
        if x == y || kind == LinkKind::Removed {
            return Ok(false);
        }
        let (a, b) = ordered(x, y);
        let manual = kind == LinkKind::Manual;
        let conflict = if manual { "DO UPDATE SET manual = 1, kind = 'manual'" } else { "DO NOTHING" };
        let n = self.conn.execute(
            &format!(
                "INSERT INTO item_links (a, b, manual, kind)
                 SELECT ?1, ?2, ?3, ?4
                 WHERE EXISTS (SELECT 1 FROM items WHERE id = ?1) AND EXISTS (SELECT 1 FROM items WHERE id = ?2)
                 ON CONFLICT (a, b) {conflict}"
            ),
            params![a, b, manual, kind.as_str()],
        )?;
        Ok(n > 0)
    }

    /// Bağı çözer. Satır `removed` olarak kalır ki kendiliğinden yeniden kurulmasın.
    pub fn unlink_items(&self, x: i64, y: i64) -> Result<bool> {
        let (a, b) = ordered(x, y);
        Ok(self.conn.execute(
            "UPDATE item_links SET kind = 'removed', manual = 0 WHERE a = ?1 AND b = ?2 AND kind <> 'removed'",
            params![a, b],
        )? == 1)
    }

    /// Bu tür bağ ayarlarda açık mı (elle bağ her zaman açık).
    pub fn link_kind_on(&self, kind: LinkKind) -> Result<bool> {
        Ok(kind == LinkKind::Manual || !crate::settings::related_off(self)?.contains(&kind))
    }

    /// Bir öğeyle bağlı öğeler, en son kullanılan önce.
    pub fn related(&self, id: i64) -> Result<Vec<Row>> {
        Ok(self.related_with_kinds(id)?.into_iter().map(|r| r.row).collect())
    }

    /// Bağlı öğeler ve bağların türü; çözülmüş ve ayarlarda kapatılmış türler yok.
    pub fn related_with_kinds(&self, id: i64) -> Result<Vec<RelatedRow>> {
        let off = crate::settings::related_off(self)?;
        let mut stmt = self.conn.prepare(
            "SELECT CASE WHEN a = ?1 THEN b ELSE a END, kind FROM item_links
             WHERE (a = ?1 OR b = ?1) AND kind <> 'removed'",
        )?;
        let links: Vec<(i64, String)> =
            stmt.query_map([id], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<rusqlite::Result<_>>()?;
        let mut out = Vec::new();
        for (other, kind) in links {
            let Some(kind) = LinkKind::parse(&kind) else { continue };
            if off.contains(&kind) {
                continue;
            }
            let Some(row) = self.row(other)? else { continue };
            let shared = if kind == LinkKind::Shared {
                self.conn
                    .query_row(
                        "SELECT k1.kind FROM item_keys k1 JOIN item_keys k2 ON k1.hash = k2.hash
                         WHERE k1.item_id = ?1 AND k2.item_id = ?2 LIMIT 1",
                        params![id, other],
                        |r| r.get(0),
                    )
                    .optional()?
            } else {
                None
            };
            out.push(RelatedRow { row, kind, shared });
        }
        out.sort_by(|x, y| y.row.last_used_at_ms.cmp(&x.row.last_used_at_ms).then(y.row.id.cmp(&x.row.id)));
        Ok(out)
    }

    /// Yeni (ya da yeniden kopyalanan) bir öğenin kendiliğinden bağları: aynı sekme,
    /// yapıştır → kopyala (`pasted`: bu pencereye az önce yapıştırılan öğe), ortak değer,
    /// benzer ve görselden. Hassas bağ ayrıca `auto_link` ile kurulur. Yeni bağ sayısı.
    pub fn relate_new(&self, id: i64, pasted: Option<i64>) -> Result<usize> {
        let off = crate::settings::related_off(self)?;
        let on = |k: LinkKind| !off.contains(&k);
        let mut linked = 0;
        if on(LinkKind::Tab) {
            linked += self.link_tab_run(id)?;
        }
        if on(LinkKind::Paste)
            && let Some(p) = pasted
        {
            linked += usize::from(self.link(id, p, LinkKind::Paste)?);
        }
        // Metin bağları yalnızca kasada olmayan düz metinde.
        let text: Option<(String, bool)> = self
            .conn
            .query_row(
                "SELECT plain, sensitive FROM items WHERE id = ?1 AND kind = 'text' AND vault_id IS NULL AND plain IS NOT NULL",
                [id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;
        if let Some((text, sensitive)) = text {
            if on(LinkKind::Shared) {
                linked += self.link_shared(id, &text)?;
            }
            if on(LinkKind::Similar) && !sensitive {
                linked += self.link_similar(id, &text)?;
            }
            if on(LinkKind::Image) {
                linked += self.link_image_text(id, &text)?;
            }
        }
        Ok(linked)
    }

    /// Aynı sekmede art arda yapılan kopyalar: geriye doğru, araya başka pencerede bir
    /// kopya girene ya da 30 dakika dolana kadar giden öğelerle bağlanır.
    fn link_tab_run(&self, id: i64) -> Result<usize> {
        let Some((Some(context), Some(at))) = self
            .conn
            .query_row("SELECT context, context_at_ms FROM items WHERE id = ?1", [id], |r| {
                Ok((r.get::<_, Option<i64>>(0)?, r.get::<_, Option<i64>>(1)?))
            })
            .optional()?
        else {
            return Ok(0);
        };
        let mut stmt = self.conn.prepare(
            "SELECT id, context FROM items
             WHERE id <> ?1 AND context_at_ms BETWEEN ?2 AND ?3
             ORDER BY context_at_ms DESC, id DESC LIMIT 200",
        )?;
        let before: Vec<(i64, Option<i64>)> = stmt
            .query_map(params![id, at - relate::TAB_RUN_MS as i64, at], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<rusqlite::Result<_>>()?;
        let mut linked = 0;
        for (other, ctx) in before.into_iter().take(relate::TAB_RUN_MAX) {
            if ctx != Some(context) {
                break;
            }
            linked += usize::from(self.link(id, other, LinkKind::Tab)?);
        }
        Ok(linked)
    }

    /// Ortak e-posta, IBAN, telefon ya da numara: değerlerin özetleri saklanır ve aynı
    /// özeti taşıyan öğelerle bağlanır. Çok yaygın bir değer (ör. kendi e-postan) bağ kurmaz.
    fn link_shared(&self, id: i64, text: &str) -> Result<usize> {
        let mut linked = 0;
        for (kind, hash) in relate::shared_keys(text) {
            self.conn.execute(
                "INSERT OR IGNORE INTO item_keys (item_id, kind, hash) VALUES (?1, ?2, ?3)",
                params![id, kind.as_str(), hash],
            )?;
            let mut stmt = self.conn.prepare("SELECT item_id FROM item_keys WHERE hash = ?1 AND item_id <> ?2 LIMIT ?3")?;
            let others: Vec<i64> = stmt
                .query_map(params![hash, id, relate::SHARED_MAX_ITEMS as i64], |r| r.get(0))?
                .collect::<rusqlite::Result<_>>()?;
            if others.len() >= relate::SHARED_MAX_ITEMS {
                continue;
            }
            for other in others {
                linked += usize::from(self.link(id, other, LinkKind::Shared)?);
            }
        }
        Ok(linked)
    }

    /// Anlamca çok yakın (aynı metnin düzenlenmiş hali) en yeni kopyalarla bağ.
    fn link_similar(&self, id: i64, text: &str) -> Result<usize> {
        let Some(vec) = relate::similarity_vector(text) else { return Ok(0) };
        self.conn.execute("INSERT OR REPLACE INTO item_vectors (item_id, vec) VALUES (?1, ?2)", params![id, vec])?;
        let mut stmt = self.conn.prepare(
            "SELECT v.item_id, v.vec FROM item_vectors v JOIN items i ON i.id = v.item_id
             WHERE v.item_id <> ?1 AND i.sensitive = 0 AND i.vault_id IS NULL
             ORDER BY v.item_id DESC LIMIT ?2",
        )?;
        let mut best: Vec<(f32, i64)> = stmt
            .query_map(params![id, relate::SIMILAR_SCAN as i64], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, Vec<u8>>(1)?)))?
            .filter_map(|r| r.ok())
            .map(|(other, v)| (relate::cosine(&vec, &v), other))
            .filter(|(c, _)| *c >= relate::SIMILAR_MIN)
            .collect();
        best.sort_by(|x, y| y.0.total_cmp(&x.0));
        let mut linked = 0;
        for (_, other) in best.into_iter().take(relate::SIMILAR_MAX_LINKS) {
            linked += usize::from(self.link(id, other, LinkKind::Similar)?);
        }
        Ok(linked)
    }

    /// Son 24 saatteki bir görselin okunan yazısında geçen metin o görselle bağlanır.
    fn link_image_text(&self, id: i64, text: &str) -> Result<usize> {
        let needle = relate::normalize_for_match(text);
        if needle.chars().count() < relate::IMAGE_MIN_CHARS {
            return Ok(0);
        }
        let at: i64 = self.conn.query_row("SELECT created_at_ms FROM items WHERE id = ?1", [id], |r| r.get(0))?;
        let mut stmt = self.conn.prepare(
            "SELECT t.item_id, t.text FROM image_text t JOIN items i ON i.id = t.item_id
             WHERE t.item_id <> ?1 AND t.text <> '' AND i.created_at_ms BETWEEN ?2 AND ?3
             ORDER BY i.created_at_ms DESC LIMIT 50",
        )?;
        let images: Vec<(i64, String)> = stmt
            .query_map(params![id, at - relate::IMAGE_WINDOW_MS as i64, at], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<rusqlite::Result<_>>()?;
        let mut linked = 0;
        for (image, ocr) in images {
            if relate::normalize_for_match(&ocr).contains(&needle) {
                linked += usize::from(self.link(id, image, LinkKind::Image)?);
                if linked >= 3 {
                    break;
                }
            }
        }
        Ok(linked)
    }

    /// Kendiliğinden bağlar: öğe hassassa aynı uygulamada ±2 dakika içinde kopyalanan
    /// bütün öğelerle, değilse yalnızca o aralıktaki hassas öğelerle bağlanır.
    /// Yeni bağ sayısını döndürür.
    pub fn auto_link(&self, id: i64) -> Result<usize> {
        if !self.link_kind_on(LinkKind::Sensitive)? {
            return Ok(0);
        }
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
                    "INSERT OR IGNORE INTO item_links (a, b, manual, kind) VALUES (?1, ?2, 0, 'sensitive')",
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
    use super::*;
    use crate::watcher::{ClipContent, ClipItem, Origin};

    fn from_app(s: &str, app: &str, ms: u64) -> ClipItem {
        let content = ClipContent::Text { plain: s.into(), html: None, rtf: None };
        ClipItem { hash: content.content_hash(), content, source_app: Some(app.into()), captured_at: at(ms), origin: Default::default() }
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

    fn in_tab(s: &str, tab: i64, ms: u64) -> ClipItem {
        let mut item = from_app(s, "chrome.exe", ms);
        item.origin = Origin { context: Some(tab), window: 1, ..Origin::default() };
        item
    }

    fn kinds(s: &super::Store, id: i64) -> Vec<(i64, LinkKind)> {
        let mut v: Vec<_> = s.related_with_kinds(id).unwrap().into_iter().map(|r| (r.row.id, r.kind)).collect();
        v.sort_by_key(|x| x.0);
        v
    }

    #[test]
    fn copies_in_one_tab_are_chained_until_another_tab() {
        let mut s = store();
        let a = s.record(&in_tab("ilk paragraf", 1, 100_000)).unwrap().id();
        let b = s.record(&in_tab("ikinci paragraf", 1, 160_000)).unwrap().id();
        assert_eq!(s.relate_new(b, None).unwrap(), 1);
        let c = s.record(&in_tab("üçüncü", 1, 200_000)).unwrap().id();
        assert_eq!(s.relate_new(c, None).unwrap(), 2);
        assert_eq!(kinds(&s, c), vec![(a, LinkKind::Tab), (b, LinkKind::Tab)]);

        // Başka sekmede bir kopya zinciri keser.
        let other = s.record(&in_tab("başka sekme", 2, 210_000)).unwrap().id();
        assert_eq!(s.relate_new(other, None).unwrap(), 0);
        let d = s.record(&in_tab("geri döndüm", 1, 220_000)).unwrap().id();
        assert_eq!(s.relate_new(d, None).unwrap(), 0);

        // 30 dakikadan eski kopya zincire girmez; başlıksız pencere zincir kurmaz.
        let e = s.record(&in_tab("çok sonra", 1, 220_000 + relate::TAB_RUN_MS + 1)).unwrap().id();
        assert_eq!(s.relate_new(e, None).unwrap(), 0);
        let none = s.record(&from_app("başlıksız", "chrome.exe", 5_000_000)).unwrap().id();
        assert_eq!(s.relate_new(none, None).unwrap(), 0);
    }

    #[test]
    fn pasted_item_links_to_the_copy_made_after_it() {
        let mut s = store();
        let question = s.record(&from_app("Bu hatayı nasıl düzeltirim?", "code.exe", 1_000)).unwrap().id();
        let answer = s.record(&from_app("cargo clean yapıp tekrar dene", "chrome.exe", 60_000)).unwrap().id();
        assert_eq!(s.relate_new(answer, Some(question)).unwrap(), 1);
        assert_eq!(kinds(&s, question), vec![(answer, LinkKind::Paste)]);
        // Silinmiş öğe bağlanmaz.
        assert_eq!(s.relate_new(answer, Some(9999)).unwrap(), 0);
    }

    #[test]
    fn copies_sharing_a_number_are_linked_but_common_values_are_not() {
        let mut s = store();
        let mail = s.record(&from_app("Siparişiniz 7712345678 kargoya verildi", "outlook.exe", 1_000)).unwrap().id();
        s.relate_new(mail, None).unwrap();
        let note = s.record(&from_app("iade: sipariş 7712345678", "notepad.exe", 9_000_000)).unwrap().id();
        assert_eq!(s.relate_new(note, None).unwrap(), 1);
        let rows = s.related_with_kinds(note).unwrap();
        assert_eq!((rows[0].row.id, rows[0].kind, rows[0].shared.as_deref()), (mail, LinkKind::Shared, Some("number")));

        // Çok kopyada geçen değer (ör. kendi e-postan) bağ kurmaz.
        for i in 0..relate::SHARED_MAX_ITEMS as u64 {
            let id = s.record(&from_app(&format!("not {i}: ben@example.com"), "x.exe", 10_000 + i)).unwrap().id();
            s.relate_new(id, None).unwrap();
        }
        let last = s.record(&from_app("yine ben@example.com", "x.exe", 20_000)).unwrap().id();
        assert_eq!(s.relate_new(last, None).unwrap(), 0);
    }

    #[test]
    fn rewritten_text_is_linked_as_similar() {
        let mut s = store();
        let a = s.record(&from_app("Yarın sabah saat dokuzda toplantı var, sunumu hazırla", "a.exe", 1_000)).unwrap().id();
        s.relate_new(a, None).unwrap();
        let other = s.record(&from_app("Akşam yemeği için makarna ve domates sosu aldım", "b.exe", 2_000)).unwrap().id();
        assert_eq!(s.relate_new(other, None).unwrap(), 0);
        let b = s.record(&from_app("Yarın sabah dokuzda toplantımız var, sunumu hazırlar mısın", "c.exe", 3_000)).unwrap().id();
        assert_eq!(s.relate_new(b, None).unwrap(), 1);
        assert_eq!(kinds(&s, b), vec![(a, LinkKind::Similar)]);
    }

    #[test]
    fn text_read_from_a_recent_image_links_to_it() {
        let mut s = store();
        let content = ClipContent::Image { bmp: vec![3; 16] };
        let image = ClipItem { hash: content.content_hash(), content, source_app: None, captured_at: at(1_000), origin: Origin::default() };
        let image = s.record(&image).unwrap().id();
        s.set_image_text(image, "Fatura No: A-1\nToplam tutar   1.250,00 TL\nSon ödeme 20 Aralık").unwrap();
        let text = s.record(&from_app("toplam tutar 1.250,00 TL", "x.exe", 60_000)).unwrap().id();
        assert_eq!(s.relate_new(text, None).unwrap(), 1);
        assert_eq!(kinds(&s, text), vec![(image, LinkKind::Image)]);
        let short = s.record(&from_app("Fatura", "x.exe", 61_000)).unwrap().id();
        assert_eq!(s.relate_new(short, None).unwrap(), 0);
    }

    #[test]
    fn unlinked_and_turned_off_links_stay_hidden() {
        let mut s = store();
        let a = s.record(&in_tab("bir", 1, 1_000)).unwrap().id();
        let b = s.record(&in_tab("iki", 1, 2_000)).unwrap().id();
        s.relate_new(b, None).unwrap();
        assert!(s.unlink_items(a, b).unwrap());
        // Aynı kural çözülen bağı yeniden kurmaz; elle bağ ise kurar.
        assert_eq!(s.relate_new(b, None).unwrap(), 0);
        assert!(s.related(b).unwrap().is_empty());
        assert!(s.link_items(a, b, true).unwrap());
        assert_eq!(kinds(&s, b), vec![(a, LinkKind::Manual)]);

        // Ayarda kapatılan tür ne kurulur ne gösterilir.
        let c = s.record(&in_tab("üç", 1, 3_000)).unwrap().id();
        crate::settings::apply(&s, crate::settings::Change::RelatedOff(vec!["tab".into(), "manual".into()])).unwrap();
        assert_eq!(s.relate_new(c, None).unwrap(), 0);
        assert_eq!(kinds(&s, b), vec![(a, LinkKind::Manual)]);
        crate::settings::apply(&s, crate::settings::Change::RelatedOff(vec![])).unwrap();
        assert_eq!(s.relate_new(c, None).unwrap(), 2);
        crate::settings::apply(&s, crate::settings::Change::RelatedOff(vec!["tab".into()])).unwrap();
        assert_eq!(kinds(&s, c), vec![]);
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
