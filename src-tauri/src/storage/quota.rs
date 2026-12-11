//! Toplam disk kotası: kayıtlı kopyaların boyutu sınırı aşınca en eski
//! (son kullanımı en eski) sabitlenmemiş öğeler silinir. En yeni öğe kalır.

use super::{Result, Store};

impl Store {
    /// Kayıtlı içeriğin toplam boyutu (bayt).
    pub fn total_size(&self) -> Result<u64> {
        let n: i64 = self
            .conn
            .query_row("SELECT COALESCE(SUM(size_bytes), 0) FROM items", [], |r| r.get(0))?;
        Ok(n.max(0) as u64)
    }

    /// Toplam boyut `max_bytes` altına inene kadar en eski sabitlenmemiş öğeleri siler.
    /// Silinen öğe sayısını döndürür.
    pub fn enforce_quota(&self, max_bytes: u64) -> Result<usize> {
        let mut total = self.total_size()?;
        if total <= max_bytes {
            return Ok(0);
        }
        let newest: Option<i64> = self
            .conn
            .query_row("SELECT id FROM items ORDER BY last_used_at_ms DESC, id DESC LIMIT 1", [], |r| r.get(0))
            .ok();
        let mut stmt = self.conn.prepare(
            "SELECT id, size_bytes FROM items WHERE pinned = 0 AND vault_id IS NULL ORDER BY last_used_at_ms ASC, id ASC",
        )?;
        let rows: Vec<(i64, i64)> = stmt
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<rusqlite::Result<_>>()?;
        let mut victims = Vec::new();
        for (id, size) in rows {
            if total <= max_bytes {
                break;
            }
            if Some(id) == newest {
                continue;
            }
            victims.push(id);
            total = total.saturating_sub(size.max(0) as u64);
        }
        for id in &victims {
            self.delete(*id)?;
        }
        Ok(victims.len())
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{at, store, text_item};

    #[test]
    fn oldest_unpinned_go_first_and_newest_stays() {
        let mut s = store();
        let a = s.record(&text_item("aaaaaaaaaa", at(1_000))).unwrap().id();
        let b = s.record(&text_item("bbbbbbbbbb", at(2_000))).unwrap().id();
        let c = s.record(&text_item("cccccccccc", at(3_000))).unwrap().id();
        let d = s.record(&text_item("dddddddddd", at(4_000))).unwrap().id();
        s.set_pinned(a, true).unwrap();
        let total = s.total_size().unwrap();
        assert!(total > 0);
        let per = total / 4;

        assert_eq!(s.enforce_quota(total).unwrap(), 0);
        // İki öğelik yer: sabitli a ve en yeni d kalır; b ve c gider.
        assert_eq!(s.enforce_quota(per * 2).unwrap(), 2);
        assert!(s.row(a).unwrap().is_some());
        assert!(s.row(b).unwrap().is_none());
        assert!(s.row(c).unwrap().is_none());
        assert!(s.row(d).unwrap().is_some());
        // Sınır sıfır olsa bile en yeni öğe ve sabitliler silinmez.
        assert_eq!(s.enforce_quota(0).unwrap(), 0);
    }
}
