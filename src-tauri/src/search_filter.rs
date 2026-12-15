//! Arama filtreleri: arama yazısının içindeki `app:chrome`, `type:image`, `today`,
//! `dün`, `son 7 gün` gibi parçalar ayıklanır; kalan yazı her zamanki gibi aranır.
//! İngilizce ve Türkçe sözcükler birlikte tanınır.

use crate::category::Category;
use crate::storage::{Row, Slice};

const DAY_MS: i64 = 24 * 60 * 60 * 1000;

/// Ayıklanan filtreler. Tarihler son kullanım zamanına bakar (ms, dahil–hariç).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Filter {
    /// Kaynak uygulamanın adında geçmeli (büyük/küçük harf ayrılmaz).
    pub app: Option<String>,
    pub kind: Option<Slice>,
    pub since_ms: Option<i64>,
    pub until_ms: Option<i64>,
}

impl Filter {
    pub fn is_empty(&self) -> bool {
        *self == Filter::default()
    }

    pub fn matches(&self, row: &Row) -> bool {
        let app_ok = self.app.as_ref().is_none_or(|want| {
            row.source_app.as_deref().is_some_and(|a| a.to_lowercase().contains(want.as_str()))
        });
        let kind_ok = match self.kind {
            None => true,
            Some(Slice::Text) => row.kind == "text",
            Some(Slice::Image) => row.kind == "image",
            Some(Slice::Files) => row.kind == "files",
            Some(Slice::Category(c)) => row.category == Some(c),
            Some(_) => true,
        };
        let at = row.last_used_at_ms as i64;
        app_ok
            && kind_ok
            && self.since_ms.is_none_or(|s| at >= s)
            && self.until_ms.is_none_or(|u| at < u)
    }
}

fn kind_of(word: &str) -> Option<Slice> {
    Some(match word {
        "text" | "metin" | "yazı" | "yazi" => Slice::Text,
        "image" | "images" | "resim" | "görsel" | "gorsel" => Slice::Image,
        "file" | "files" | "dosya" => Slice::Files,
        "link" | "url" | "bağlantı" | "baglanti" => Slice::Category(Category::Link),
        "email" | "mail" | "e-posta" | "eposta" => Slice::Category(Category::Email),
        "phone" | "telefon" => Slice::Category(Category::Phone),
        "iban" => Slice::Category(Category::Iban),
        "color" | "colour" | "renk" => Slice::Category(Category::Color),
        "json" => Slice::Category(Category::Json),
        "path" | "yol" => Slice::Category(Category::Path),
        "number" | "sayı" | "sayi" => Slice::Category(Category::Number),
        "date" | "tarih" => Slice::Category(Category::Date),
        "ip" => Slice::Category(Category::Ip),
        "screenshot" | "ekran" => Slice::Category(Category::Screenshot),
        "photo" | "foto" | "fotoğraf" | "fotograf" => Slice::Category(Category::Photo),
        _ => return None,
    })
}

/// Bir süre birimi gün olarak: gün, hafta, ay (30 gün).
fn unit_days(word: &str) -> Option<i64> {
    match word {
        "d" | "g" | "day" | "days" | "gün" | "gun" => Some(1),
        "w" | "week" | "weeks" | "hafta" => Some(7),
        "m" | "month" | "months" | "ay" => Some(30),
        _ => None,
    }
}

/// "3d", "2w", "7g" gibi tek parça süre.
fn compact_span(word: &str) -> Option<i64> {
    let split = word.find(|c: char| !c.is_ascii_digit())?;
    let (n, unit) = word.split_at(split);
    Some(n.parse::<i64>().ok()?.max(1) * unit_days(unit)?)
}

/// Yazıyı filtrelere ve kalan arama yazısına ayırır. `day_start_ms`: bugünün yerel
/// gece yarısı (saat dilimini arayüz bilir); `now_ms`: şimdiki an.
pub fn parse(query: &str, day_start_ms: i64, now_ms: i64) -> (String, Filter) {
    let mut filter = Filter::default();
    let mut rest: Vec<&str> = Vec::new();
    let words: Vec<&str> = query.split_whitespace().collect();
    let mut i = 0;
    while i < words.len() {
        let word = words[i];
        let lower = word.to_lowercase();
        let days_since = |days: i64| Some(now_ms - days * DAY_MS);
        if let Some((key, value)) = lower.split_once(':')
            && !value.is_empty()
        {
            match key {
                "app" | "uygulama" => {
                    filter.app = Some(value.to_string());
                    i += 1;
                    continue;
                }
                "type" | "kind" | "tür" | "tur" if kind_of(value).is_some() => {
                    filter.kind = kind_of(value);
                    i += 1;
                    continue;
                }
                _ => {}
            }
        }
        match lower.as_str() {
            "today" | "bugün" | "bugun" => {
                filter.since_ms = Some(day_start_ms);
                i += 1;
                continue;
            }
            "yesterday" | "dün" | "dun" => {
                filter.since_ms = Some(day_start_ms - DAY_MS);
                filter.until_ms = Some(day_start_ms);
                i += 1;
                continue;
            }
            // "son 7 gün", "last 2 weeks", "son hafta"
            "son" | "last" | "past" => {
                let n = words.get(i + 1).and_then(|w| w.parse::<i64>().ok());
                let unit_at = if n.is_some() { i + 2 } else { i + 1 };
                if let Some(days) = words.get(unit_at).and_then(|w| unit_days(&w.to_lowercase())) {
                    filter.since_ms = days_since(n.unwrap_or(1).max(1) * days);
                    i = unit_at + 1;
                    continue;
                }
            }
            _ => {
                if let Some(days) = compact_span(&lower) {
                    filter.since_ms = days_since(days);
                    i += 1;
                    continue;
                }
            }
        }
        rest.push(word);
        i += 1;
    }
    (rest.join(" "), filter)
}

#[cfg(test)]
mod tests {
    use super::*;

    const DAY0: i64 = 1_000 * DAY_MS;
    const NOW: i64 = DAY0 + 10 * 60 * 60 * 1000;

    fn p(q: &str) -> (String, Filter) {
        parse(q, DAY0, NOW)
    }

    #[test]
    fn plain_text_has_no_filters() {
        let (rest, f) = p("fatura 2026");
        assert_eq!(rest, "fatura 2026");
        assert!(f.is_empty());
    }

    #[test]
    fn app_and_type_are_pulled_out() {
        let (rest, f) = p("app:Chrome toplantı type:link");
        assert_eq!(rest, "toplantı");
        assert_eq!(f.app.as_deref(), Some("chrome"));
        assert_eq!(f.kind, Some(Slice::Category(Category::Link)));
        let (_, f) = p("tür:resim");
        assert_eq!(f.kind, Some(Slice::Image));
        // Bilinmeyen tür arama yazısında kalır.
        let (rest, f) = p("type:banana");
        assert_eq!(rest, "type:banana");
        assert!(f.is_empty());
    }

    #[test]
    fn ip_type_word() {
        let (rest, f) = p("type:ip 192.168");
        assert_eq!(rest, "192.168");
        assert_eq!(f.kind, Some(Slice::Category(Category::Ip)));
        let (_, f) = p("tür:ip");
        assert_eq!(f.kind, Some(Slice::Category(Category::Ip)));
    }

    #[test]
    fn dates_in_english_and_turkish() {
        assert_eq!(p("today").1.since_ms, Some(DAY0));
        let (rest, f) = p("dün notlar");
        assert_eq!(rest, "notlar");
        assert_eq!((f.since_ms, f.until_ms), (Some(DAY0 - DAY_MS), Some(DAY0)));
        assert_eq!(p("son 7 gün").1.since_ms, Some(NOW - 7 * DAY_MS));
        assert_eq!(p("last week").1.since_ms, Some(NOW - 7 * DAY_MS));
        assert_eq!(p("son 2 hafta").1.since_ms, Some(NOW - 14 * DAY_MS));
        assert_eq!(p("3d").1.since_ms, Some(NOW - 3 * DAY_MS));
        // "son" tek başına ya da birimsiz sayıyla sıradan sözcüktür.
        assert_eq!(p("son ders").0, "son ders");
    }
}
