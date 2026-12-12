//! Snippetler (OQ-99 – OQ-102): sık kullanılan metin, kısa bir adla saklanır
//! ve menüden yapıştırılır. Menüdeki aramada adı yazılınca uygulama
//! kısayolları gibi çıkar. Projelere bağlı değildir.
//!
//! Metindeki değişkenler yapıştırılırken doldurulur: `{date}`, `{time}`, `{iso}`,
//! `{weekday}`, `{year}`, `{month}`, `{date+7}`, `{user}`, `{computer}`, `{uuid}`,
//! `{random}`, `{clipboard}` (ve `{clipboard:upper|lower|trim}`), `{cursor}`,
//! `{counter}` (her yapıştırmada bir artar) ve `{input:Ad}` (yapıştırırken sorulur).
//! Türkçe karşılıkları da olur (`{tarih}`, `{saat}`, `{gün}`, `{pano}`, `{imleç}` …).
//! Bilinmeyen süslü parantezler olduğu gibi kalır.

use std::collections::HashMap;
use std::sync::Arc;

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
#[derive(Clone, Default)]
pub struct Vars {
    /// Kısa tarih (bölge ayarı), saniyesiz saat, `yyyy-MM-dd`.
    pub date: String,
    pub time: String,
    pub iso: String,
    pub weekday: String,
    pub year: String,
    pub month: String,
    /// Windows kullanıcı adı ve bilgisayar adı.
    pub user: String,
    pub computer: String,
    /// Panodaki metin; metin değilse boş.
    pub clipboard: String,
    /// Bugünden N gün sonraki tarih, kısa tarih biçiminde (`{date+7}`).
    pub date_in: Option<Arc<dyn Fn(i64) -> String + Send + Sync>>,
    /// 128 rastgele bit; her `{uuid}` ve `{random}` için yeniden çağrılır.
    pub random: Option<Arc<dyn Fn() -> u128 + Send + Sync>>,
    /// Bu yapıştırmayla birlikte kaç kez kullanıldı (ilk yapıştırmada 1).
    pub counter: Option<u64>,
    /// `{input:Ad}` için menüde girilen değerler; anahtar küçük harfli ad.
    pub inputs: HashMap<String, String>,
}

/// `{input:Ad}` / `{girdi:Ad}` içindeki ad (büyük-küçük harf korunur).
fn input_name(token: &str) -> Option<&str> {
    let (kind, name) = token.split_once(':')?;
    let kind = kind.to_lowercase();
    let name = name.trim();
    ((kind == "input" || kind == "girdi") && !name.is_empty()).then_some(name)
}

/// Yapıştırmadan önce sorulacak adlar: ilk görülen yazımıyla, her ad bir kez.
pub fn input_names(body: &str) -> Vec<String> {
    let mut names: Vec<String> = Vec::new();
    for (open, _) in body.match_indices('{') {
        let after = &body[open + 1..];
        let Some(close) = after.find('}') else { break };
        if let Some(name) = input_name(&after[..close])
            && !names.iter().any(|n| n.to_lowercase() == name.to_lowercase())
        {
            names.push(name.to_string());
        }
    }
    names
}

/// Doldurulmuş metin ve imlecin yapıştırmadan sonra geri gideceği karakter sayısı.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Expanded {
    pub text: String,
    /// `{cursor}` varsa: metnin sonundan oraya kaç kez sola gidilir.
    pub cursor_back: Option<usize>,
}

/// `{date+N}` en çok on yıl ileri ya da geri.
const MAX_DAY_OFFSET: i64 = 3650;

/// Metin `{clipboard}` istiyor mu? İstemiyorsa pano okunmaz.
pub fn wants_clipboard(body: &str) -> bool {
    let lower = body.to_lowercase();
    lower.contains("{clipboard") || lower.contains("{pano")
}

/// `{date+7}`, `{tarih-1}` gibi gün kaydırması.
fn day_offset(token: &str) -> Option<i64> {
    let rest = token.strip_prefix("date").or_else(|| token.strip_prefix("tarih"))?;
    let (sign, digits) = match rest.as_bytes().first()? {
        b'+' => (1, &rest[1..]),
        b'-' => (-1, &rest[1..]),
        _ => return None,
    };
    if digits.is_empty() || digits.len() > 4 || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let n: i64 = digits.parse().ok()?;
    (n <= MAX_DAY_OFFSET).then_some(sign * n)
}

/// `{clipboard:upper}` gibi panoya uygulanan dönüşüm.
fn clipboard_with(token: &str, clipboard: &str) -> Option<String> {
    let (name, modifier) = token.split_once(':')?;
    if name != "clipboard" && name != "pano" {
        return None;
    }
    match modifier {
        "upper" | "büyük" | "buyuk" => Some(clipboard.to_uppercase()),
        "lower" | "küçük" | "kucuk" => Some(clipboard.to_lowercase()),
        "trim" | "kırp" | "kirp" => Some(clipboard.trim().to_string()),
        _ => None,
    }
}

/// 128 bitten sürüm 4 UUID (küçük harf, tireli).
fn uuid_v4(bits: u128) -> String {
    let b = (bits & !(0xF << 76) | (0x4 << 76)) & !(0x3 << 62) | (0x2 << 62);
    let h = format!("{b:032x}");
    format!("{}-{}-{}-{}-{}", &h[..8], &h[8..12], &h[12..16], &h[16..20], &h[20..])
}

/// İmleçten metnin sonuna kadar sol ok sayısı: her karakter bir, `\r\n` tek.
fn left_presses(tail: &str) -> usize {
    tail.chars().count() - tail.matches("\r\n").count()
}

/// Değişkenleri doldurur. Tek geçişte yapılır: panodaki metinde `{date}`
/// yazsa bile o yeniden doldurulmaz.
pub fn expand(body: &str, vars: &Vars) -> Expanded {
    let mut out = String::with_capacity(body.len());
    let mut cursor: Option<usize> = None;
    let mut rest = body;
    while let Some(open) = rest.find('{') {
        out.push_str(&rest[..open]);
        let after = &rest[open..];
        let Some(close) = after.find('}') else {
            out.push_str(after);
            rest = "";
            break;
        };
        let raw = &after[1..close];
        let token = raw.to_lowercase();
        let value: Option<String> = match token.as_str() {
            "date" | "tarih" => Some(vars.date.clone()),
            "time" | "saat" => Some(vars.time.clone()),
            "iso" => Some(vars.iso.clone()),
            "weekday" | "gün" | "gun" => Some(vars.weekday.clone()),
            "year" | "yıl" | "yil" => Some(vars.year.clone()),
            "month" | "ay" => Some(vars.month.clone()),
            "user" | "kullanıcı" | "kullanici" => Some(vars.user.clone()),
            "computer" | "bilgisayar" => Some(vars.computer.clone()),
            "clipboard" | "pano" => Some(vars.clipboard.clone()),
            "uuid" => vars.random.as_ref().map(|r| uuid_v4(r())),
            "random" | "rastgele" => vars.random.as_ref().map(|r| (r() % 10_000).to_string()),
            "counter" | "sayaç" | "sayac" => vars.counter.map(|n| n.to_string()),
            "cursor" | "imleç" | "imlec" => {
                // Yalnızca ilki sayılır; diğerleri sessizce silinir.
                cursor.get_or_insert(out.len());
                Some(String::new())
            }
            t => match (day_offset(t), input_name(raw)) {
                (Some(n), _) => vars.date_in.as_ref().map(|f| f(n)),
                // Girilmeyen değer boş kalır.
                (None, Some(name)) => Some(vars.inputs.get(&name.to_lowercase()).cloned().unwrap_or_default()),
                (None, None) => clipboard_with(t, &vars.clipboard),
            },
        };
        match value {
            Some(v) => {
                out.push_str(&v);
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
    let cursor_back = cursor.map(|at| left_presses(&out[at..])).filter(|&n| n > 0);
    Expanded { text: out, cursor_back }
}

/// Gün sayısından takvim tarihi (1970-01-01 = 0); Howard Hinnant'ın algoritması.
pub fn civil_from_days(z: i64) -> (i64, u32, u32) {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (yoe + era * 400 + i64::from(m <= 2), m, d)
}

/// Takvim tarihinden gün sayısı (1970-01-01 = 0).
pub fn days_from_civil(y: i64, m: u32, d: u32) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y.rem_euclid(400);
    let m = i64::from(m);
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + i64::from(d) - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// Kullanıcının bölge ayarıyla doldurulmuş değerler (pano hariç).
#[cfg(windows)]
pub fn local_vars() -> Vars {
    use windows::core::{HSTRING, PCWSTR};
    use windows::Win32::Foundation::SYSTEMTIME;
    use windows::Win32::Globalization::{GetDateFormatEx, GetTimeFormatEx, DATE_SHORTDATE, ENUM_DATE_FORMATS_FLAGS, TIME_NOSECONDS};

    // SAFETY: tampon ve boş (kullanıcı varsayılanı) yerel ad geçerli; tarih verilmezse bugün kullanılır.
    fn date(flags: ENUM_DATE_FORMATS_FLAGS, picture: Option<&str>, at: Option<&SYSTEMTIME>) -> String {
        let mut buf = [0u16; 128];
        let pic = picture.map(HSTRING::from);
        let pic_ptr = pic.as_ref().map_or(PCWSTR::null(), |h| PCWSTR(h.as_ptr()));
        let n = unsafe {
            GetDateFormatEx(PCWSTR::null(), flags, at.map(|t| t as *const _), pic_ptr, Some(&mut buf), PCWSTR::null())
        };
        String::from_utf16_lossy(&buf[..(n.max(1) as usize - 1)])
    }
    let none = ENUM_DATE_FORMATS_FLAGS(0);
    let mut buf = [0u16; 128];
    // SAFETY: tampon geçerli; saat verilmezse şimdiki zaman kullanılır.
    let time = unsafe {
        let n = GetTimeFormatEx(PCWSTR::null(), TIME_NOSECONDS, None, PCWSTR::null(), Some(&mut buf));
        String::from_utf16_lossy(&buf[..(n.max(1) as usize - 1)])
    };
    let iso = date(none, Some("yyyy'-'MM'-'dd"), None);
    let today = {
        let p: Vec<i64> = iso.split('-').filter_map(|x| x.parse().ok()).collect();
        (p.len() == 3).then(|| days_from_civil(p[0], p[1] as u32, p[2] as u32))
    };
    let date_in: Option<Arc<dyn Fn(i64) -> String + Send + Sync>> = today.map(|today| {
        Arc::new(move |n: i64| {
            let (y, m, d) = civil_from_days(today + n);
            let at = SYSTEMTIME { wYear: y as u16, wMonth: m as u16, wDay: d as u16, ..Default::default() };
            date(DATE_SHORTDATE, None, Some(&at))
        }) as Arc<dyn Fn(i64) -> String + Send + Sync>
    });
    let random: Arc<dyn Fn() -> u128 + Send + Sync> = Arc::new(|| {
        let mut b = [0u8; 16];
        let _ = getrandom::fill(&mut b);
        u128::from_le_bytes(b)
    });
    Vars {
        date: date(DATE_SHORTDATE, None, None),
        time,
        iso,
        weekday: date(none, Some("dddd"), None),
        year: date(none, Some("yyyy"), None),
        month: date(none, Some("MMMM"), None),
        user: std::env::var("USERNAME").unwrap_or_default(),
        computer: std::env::var("COMPUTERNAME").unwrap_or_default(),
        clipboard: String::new(),
        date_in,
        random: Some(random),
        counter: None,
        inputs: HashMap::new(),
    }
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

    fn vars() -> Vars {
        Vars {
            date: "12.12.2026".into(),
            time: "14:05".into(),
            iso: "2026-12-12".into(),
            weekday: "Cumartesi".into(),
            year: "2026".into(),
            month: "Aralık".into(),
            user: "mehmet".into(),
            computer: "MASAUSTU".into(),
            clipboard: "  {date} Merhaba  ".into(),
            date_in: Some(Arc::new(|n| format!("gün{n:+}"))),
            random: Some(Arc::new(|| 0x0123_4567_89ab_cdef_0123_4567_89ab_cdef)),
            counter: Some(3),
            inputs: HashMap::from([("müşteri".to_string(), "Ayşe".to_string())]),
        }
    }

    fn text(body: &str) -> String {
        expand(body, &vars()).text
    }

    #[test]
    fn variables_are_filled_once() {
        assert_eq!(text("Tarih: {date} {TIME}"), "Tarih: 12.12.2026 14:05");
        assert_eq!(text("{tarih} {saat}"), "12.12.2026 14:05");
        // Panodaki "{date}" yeniden doldurulmaz.
        assert_eq!(text("[{clipboard}]"), "[  {date} Merhaba  ]");
        assert_eq!(text("{bilinmeyen} {date"), "{bilinmeyen} {date");
        assert_eq!(text("{{date}}"), "{12.12.2026}");
        assert!(wants_clipboard("x {Pano}"));
        assert!(wants_clipboard("x {clipboard:upper}"));
        assert!(!wants_clipboard("{date}"));
    }

    #[test]
    fn calendar_and_computer_variables() {
        assert_eq!(text("{iso} {weekday} {gün} {month} {ay} {year} {yıl}"), "2026-12-12 Cumartesi Cumartesi Aralık Aralık 2026 2026");
        assert_eq!(text("{user}@{computer} {kullanıcı} {bilgisayar}"), "mehmet@MASAUSTU mehmet MASAUSTU");
    }

    #[test]
    fn date_offsets_take_days_forward_or_back() {
        assert_eq!(text("{date+7} {tarih-1} {date+0}"), "gün+7 gün-1 gün+0");
        // Geçersizler olduğu gibi kalır.
        assert_eq!(text("{date+} {date+x} {date+99999} {date7}"), "{date+} {date+x} {date+99999} {date7}");
    }

    #[test]
    fn clipboard_can_be_changed() {
        assert_eq!(text("[{clipboard:upper}]"), "[  {DATE} MERHABA  ]");
        assert_eq!(text("[{pano:küçük}]"), "[  {date} merhaba  ]");
        assert_eq!(text("[{clipboard:trim}]"), "[{date} Merhaba]");
        assert_eq!(text("{clipboard:bold}"), "{clipboard:bold}");
    }

    #[test]
    fn generated_values() {
        let id = text("{uuid}");
        assert_eq!(id.len(), 36);
        assert_eq!(&id[14..15], "4", "version 4: {id}");
        assert!(matches!(&id[19..20], "8" | "9" | "a" | "b"), "variant: {id}");
        let n: u32 = text("{random}").parse().unwrap();
        assert!(n < 10_000);
        assert_eq!(text("{rastgele}"), text("{random}"));
        // Rastgelelik yoksa değişken olduğu gibi kalır.
        assert_eq!(expand("{uuid}", &Vars::default()).text, "{uuid}");
    }

    #[test]
    fn cursor_marks_where_the_caret_goes() {
        let e = expand("Merhaba {cursor},\r\nSaygılarımla", &vars());
        assert_eq!(e.text, "Merhaba ,\r\nSaygılarımla");
        // "," + satır sonu (tek tuş) + 12 harf
        assert_eq!(e.cursor_back, Some(14));
        // Yalnızca ilki; diğerleri silinir. Sondaysa gidilecek yer yok.
        let e = expand("a{imleç}b{cursor}c", &vars());
        assert_eq!((e.text.as_str(), e.cursor_back), ("abc", Some(2)));
        assert_eq!(expand("abc{cursor}", &vars()).cursor_back, None);
        assert_eq!(expand("abc", &vars()).cursor_back, None);
    }

    #[test]
    fn counter_and_inputs() {
        assert_eq!(text("No {counter} / {sayaç}"), "No 3 / 3");
        assert_eq!(expand("{counter}", &Vars::default()).text, "{counter}");
        // Ad büyük-küçük harfe bakmaz; girilmeyen boş kalır; adsız olduğu gibi kalır.
        assert_eq!(text("Sayın {input:Müşteri}, {girdi:müşteri} [{input:Konu}] {input:}"), "Sayın Ayşe, Ayşe [] {input:}");
        // Girilen değerdeki süslü parantez yeniden doldurulmaz.
        let mut v = vars();
        v.inputs.insert("konu".into(), "{date}".into());
        assert_eq!(expand("{input:Konu}", &v).text, "{date}");
    }

    #[test]
    fn input_names_are_asked_once_in_order() {
        assert_eq!(
            input_names("{input:Müşteri} {date} {girdi: Konu } {INPUT:müşteri} {input:} {input:Tarih"),
            ["Müşteri", "Konu"]
        );
        assert!(input_names("Saygılarımla").is_empty());
    }

    #[test]
    fn calendar_arithmetic_round_trips() {
        assert_eq!(days_from_civil(1970, 1, 1), 0);
        assert_eq!(civil_from_days(days_from_civil(2026, 12, 12) + 20), (2027, 1, 1));
        assert_eq!(civil_from_days(days_from_civil(2028, 3, 1) - 1), (2028, 2, 29));
        for z in [-1000, 0, 20_000, 21_000] {
            let (y, m, d) = civil_from_days(z);
            assert_eq!(days_from_civil(y, m, d), z);
        }
    }
}
