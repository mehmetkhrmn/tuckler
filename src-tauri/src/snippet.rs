//! Snippetler (OQ-99 – OQ-102): sık kullanılan metin, kısa bir adla saklanır
//! ve menüden yapıştırılır. Menüdeki aramada adı yazılınca uygulama
//! kısayolları gibi çıkar. Projelere bağlı değildir.
//!
//! Metindeki `{date}`, `{time}` ve `{clipboard}` yapıştırılırken doldurulur
//! (Türkçe karşılıkları `{tarih}`, `{saat}`, `{pano}` de olur). Bilinmeyen
//! süslü parantezler olduğu gibi kalır.

use serde::Serialize;

/// Adın en çok karakter sayısı.
pub const MAX_NAME_CHARS: usize = 20;
/// Metnin en çok karakter sayısı.
pub const MAX_BODY_CHARS: usize = 100_000;

/// Arayüze giden snippet.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Snippet {
    pub id: i64,
    pub name: String,
    pub body: String,
    pub last_used_at_ms: i64,
}

/// Ad: 1-20 harf, rakam, `-` ya da `_`; boşluk ve `>` yok (kısayollardaki kural).
pub fn valid_name(name: &str) -> bool {
    let n = name.chars().count();
    (1..=MAX_NAME_CHARS).contains(&n) && name.chars().all(|c| c.is_alphanumeric() || c == '-' || c == '_')
}

/// Kaydetmeden önce denetim; hata metni İngilizce anahtardır (arayüz çevirir).
pub fn check(name: &str, body: &str) -> Result<(), &'static str> {
    if !valid_name(name) {
        return Err("A name is 1-20 letters or digits, without spaces");
    }
    if body.trim().is_empty() {
        return Err("Write the snippet's text");
    }
    if body.chars().count() > MAX_BODY_CHARS {
        return Err("The text is too long");
    }
    Ok(())
}

/// Menü aramasına uyan snippetler. Kısayollarla aynı kural: ad tam yazılınca
/// çıkar; `>` ile başlayan yazıda adın başı yeter.
pub fn matching(all: &[Snippet], query: &str) -> Vec<Snippet> {
    let q = query.trim();
    if let Some(rest) = q.strip_prefix(crate::shortcuts::PREFIX) {
        let rest = rest.trim().to_lowercase();
        return all.iter().filter(|s| s.name.to_lowercase().starts_with(&rest)).cloned().collect();
    }
    let q = q.to_lowercase();
    if q.is_empty() {
        return Vec::new();
    }
    all.iter().filter(|s| s.name.to_lowercase() == q).cloned().collect()
}

/// Yapıştırma anındaki değerler.
#[derive(Debug, Clone, Default)]
pub struct Vars {
    pub date: String,
    pub time: String,
    /// Panodaki metin; metin değilse boş.
    pub clipboard: String,
}

/// Metin `{clipboard}` istiyor mu? İstemiyorsa pano okunmaz.
pub fn wants_clipboard(body: &str) -> bool {
    let lower = body.to_lowercase();
    lower.contains("{clipboard}") || lower.contains("{pano}")
}

/// Değişkenleri doldurur. Tek geçişte yapılır: panodaki metinde `{date}`
/// yazsa bile o yeniden doldurulmaz.
pub fn expand(body: &str, vars: &Vars) -> String {
    let mut out = String::with_capacity(body.len());
    let mut rest = body;
    while let Some(open) = rest.find('{') {
        out.push_str(&rest[..open]);
        let after = &rest[open..];
        let Some(close) = after.find('}') else {
            out.push_str(after);
            return out;
        };
        let token = &after[1..close];
        let value = match token.to_lowercase().as_str() {
            "date" | "tarih" => Some(vars.date.as_str()),
            "time" | "saat" => Some(vars.time.as_str()),
            "clipboard" | "pano" => Some(vars.clipboard.as_str()),
            _ => None,
        };
        match value {
            Some(v) => {
                out.push_str(v);
                rest = &after[close + 1..];
            }
            None => {
                // Bilinmeyen: `{` olduğu gibi yazılır, aramaya ondan sonra devam edilir.
                out.push('{');
                rest = &after[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

/// Kullanıcının bölge ayarındaki kısa tarih ve saat (saniyesiz).
#[cfg(windows)]
pub fn local_date_time() -> (String, String) {
    use windows::core::PCWSTR;
    use windows::Win32::Globalization::{GetDateFormatEx, GetTimeFormatEx, DATE_SHORTDATE, TIME_NOSECONDS};

    let mut buf = [0u16; 128];
    // SAFETY: tampon ve boş (kullanıcı varsayılanı) yerel ad geçerli; saat verilmezse şimdiki zaman kullanılır.
    let date = unsafe {
        let n = GetDateFormatEx(PCWSTR::null(), DATE_SHORTDATE, None, PCWSTR::null(), Some(&mut buf), PCWSTR::null());
        String::from_utf16_lossy(&buf[..(n.max(1) as usize - 1)])
    };
    let time = unsafe {
        let n = GetTimeFormatEx(PCWSTR::null(), TIME_NOSECONDS, None, PCWSTR::null(), Some(&mut buf));
        String::from_utf16_lossy(&buf[..(n.max(1) as usize - 1)])
    };
    (date, time)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn snip(id: i64, name: &str) -> Snippet {
        Snippet { id, name: name.into(), body: "x".into(), last_used_at_ms: 0 }
    }

    #[test]
    fn names_follow_the_shortcut_rule() {
        assert!(valid_name("imza"));
        assert!(valid_name("adres-2"));
        assert!(!valid_name(""));
        assert!(!valid_name("iki kelime"));
        assert!(!valid_name(">imza"));
        assert!(!valid_name(&"a".repeat(21)));
        assert!(check("imza", "  ").is_err());
        assert!(check("imza", "Saygılarımla").is_ok());
    }

    #[test]
    fn search_needs_the_whole_name_or_the_prefix_sign() {
        let all = vec![snip(1, "imza"), snip(2, "imzaEN"), snip(3, "adres")];
        let ids = |v: Vec<Snippet>| v.into_iter().map(|s| s.id).collect::<Vec<_>>();
        assert_eq!(ids(matching(&all, "IMZA")), vec![1]);
        assert_eq!(ids(matching(&all, "imz")), Vec::<i64>::new());
        assert_eq!(ids(matching(&all, ">imz")), vec![1, 2]);
        assert_eq!(ids(matching(&all, "")), Vec::<i64>::new());
    }

    #[test]
    fn variables_are_filled_once() {
        let vars = Vars { date: "12.12.2026".into(), time: "14:05".into(), clipboard: "{date}".into() };
        assert_eq!(expand("Tarih: {date} {TIME}", &vars), "Tarih: 12.12.2026 14:05");
        assert_eq!(expand("{tarih} {saat}", &vars), "12.12.2026 14:05");
        // Panodaki "{date}" yeniden doldurulmaz.
        assert_eq!(expand("[{clipboard}]", &vars), "[{date}]");
        assert_eq!(expand("{bilinmeyen} {date", &vars), "{bilinmeyen} {date");
        assert_eq!(expand("{{date}}", &vars), "{12.12.2026}");
        assert!(wants_clipboard("x {Pano}"));
        assert!(!wants_clipboard("{date}"));
    }
}
