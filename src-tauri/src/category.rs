//! Kopyalar için akıllı kategori tespiti: metinler ve resimler.
//!
//! Kurallar tasarım dokümanındaki "Smart categories" tablosundan gelir.
//! Hepsi yerel ve deterministiktir; ağ ya da model kullanılmaz.

/// Bir metnin kategorisi. Hiçbirine uymayan metin düz metindir (`None`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Category {
    Link,
    Email,
    Phone,
    Iban,
    Color,
    Json,
    Path,
    Number,
    Date,
    /// IPv4 ya da IPv6 adresi; port (`:8080`) ve ağ öneki (`/24`) olabilir.
    Ip,
    /// Ekran görüntüsü: boyutu bir ekran çözünürlüğüne uyar ya da ekran alıntı aracından gelir.
    Screenshot,
    /// Ekran görüntüsü olmayan resim.
    Photo,
}

impl Category {
    pub const ALL: [Category; 12] = [
        Category::Link,
        Category::Email,
        Category::Phone,
        Category::Iban,
        Category::Color,
        Category::Json,
        Category::Path,
        Category::Number,
        Category::Date,
        Category::Ip,
        Category::Screenshot,
        Category::Photo,
    ];

    pub fn id(self) -> &'static str {
        match self {
            Category::Link => "link",
            Category::Email => "email",
            Category::Phone => "phone",
            Category::Iban => "iban",
            Category::Color => "color",
            Category::Json => "json",
            Category::Path => "path",
            Category::Number => "number",
            Category::Date => "date",
            Category::Ip => "ip",
            Category::Screenshot => "screenshot",
            Category::Photo => "photo",
        }
    }

    pub fn from_id(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|c| c.id() == id)
    }
}

/// Metni sınıflandırır. `path_exists` dosya yolu kuralındaki "dosya var mı"
/// denetimidir; testlerde diske dokunmamak için dışarıdan verilir.
pub fn classify(text: &str, path_exists: impl Fn(&str) -> bool) -> Option<Category> {
    let t = text.trim();
    if t.is_empty() {
        return None;
    }
    // JSON çok satırlı olabilir; diğer kurallar tek satır ister.
    if is_json(t) {
        return Some(Category::Json);
    }
    if t.contains(['\n', '\r']) {
        return None;
    }
    let checks: [(Category, fn(&str) -> bool); 8] = [
        (Category::Iban, is_iban),
        (Category::Link, is_link),
        (Category::Email, is_email),
        (Category::Color, is_color),
        // Tarih ve sayıdan önce: 192.168.1.1 bir sayı gibi de okunabilir.
        (Category::Ip, is_ip),
        (Category::Date, is_date),
        (Category::Phone, is_phone),
        (Category::Number, is_number),
    ];
    for (category, check) in checks {
        if check(t) {
            return Some(category);
        }
    }
    if looks_like_path(t) && path_exists(t) {
        return Some(Category::Path);
    }
    None
}

/// Gerçek dosya sistemiyle sınıflandırma (`~` kullanıcı klasörüne açılır).
pub fn classify_on_disk(text: &str) -> Option<Category> {
    classify(text, |p| {
        let expanded = match p.strip_prefix("~/").or_else(|| p.strip_prefix("~\\")) {
            Some(rest) => match std::env::var_os("USERPROFILE") {
                Some(home) => std::path::Path::new(&home).join(rest),
                None => return false,
            },
            None => std::path::PathBuf::from(p),
        };
        expanded.exists()
    })
}

/// Ekran görüntüsü alan uygulamalar (exe adı, küçük harf, uzantısız).
const SCREENSHOT_APPS: &[&str] = &[
    "snippingtool",
    // Tuckler'ın kendi ekran görüntüsü aracı (snip.rs).
    "tuckler",
    "screenclippinghost",
    "screensketch",
    "sharex",
    "greenshot",
    "lightshot",
];

/// BMP dosyasının (BITMAPFILEHEADER + BITMAPINFOHEADER) genişlik ve yüksekliği.
pub fn bmp_size(bmp: &[u8]) -> Option<(u32, u32)> {
    if bmp.len() < 26 || &bmp[..2] != b"BM" {
        return None;
    }
    let w = i32::from_le_bytes(bmp[18..22].try_into().ok()?);
    // Yükseklik eksiyse satırlar yukarıdan aşağıya dizilidir.
    let h = i32::from_le_bytes(bmp[22..26].try_into().ok()?);
    (w > 0 && h != 0).then(|| (w as u32, h.unsigned_abs()))
}

/// Resmi ekran görüntüsü ya da fotoğraf diye ayırır. Okunamayan resim kategorisiz kalır.
///
/// Panodaki resimde (DIB) EXIF bulunmaz; bu yüzden "fotoğraf", ekran görüntüsü
/// koşullarına uymayan resim demektir. `screens`: ekranların (ve tüm masaüstünün)
/// piksel boyutları.
pub fn classify_image(bmp: &[u8], source_app: Option<&str>, screens: &[(u32, u32)]) -> Option<Category> {
    let size = bmp_size(bmp)?;
    let app = source_app.map(|a| {
        let name = a.rsplit(['\\', '/']).next().unwrap_or(a).to_ascii_lowercase();
        name.strip_suffix(".exe").map(str::to_string).unwrap_or(name)
    });
    let from_tool = app.is_some_and(|a| SCREENSHOT_APPS.contains(&a.as_str()));
    if from_tool || screens.contains(&size) {
        Some(Category::Screenshot)
    } else {
        Some(Category::Photo)
    }
}

/// Şu anki ekranlarla sınıflandırma.
pub fn classify_image_now(bmp: &[u8], source_app: Option<&str>) -> Option<Category> {
    classify_image(bmp, source_app, &screen_sizes())
}

/// Her ekranın ve tüm masaüstünün piksel boyutu.
#[cfg(windows)]
pub fn screen_sizes() -> Vec<(u32, u32)> {
    use windows::Win32::Foundation::{LPARAM, RECT};
    use windows::Win32::Graphics::Gdi::{EnumDisplayMonitors, HDC, HMONITOR};
    use windows::Win32::UI::WindowsAndMessaging::{GetSystemMetrics, SM_CXVIRTUALSCREEN, SM_CYVIRTUALSCREEN};
    use windows::core::BOOL;

    unsafe extern "system" fn add(_: HMONITOR, _: HDC, rect: *mut RECT, data: LPARAM) -> BOOL {
        // SAFETY: Windows geçerli bir dikdörtgen verir; `data` aşağıdaki Vec'i gösterir.
        let (r, out) = unsafe { (&*rect, &mut *(data.0 as *mut Vec<(u32, u32)>)) };
        out.push(((r.right - r.left) as u32, (r.bottom - r.top) as u32));
        BOOL(1)
    }

    let mut out: Vec<(u32, u32)> = Vec::new();
    // SAFETY: geri çağırma yalnızca bu çağrı sürerken `out`'a yazar.
    unsafe {
        let _ = EnumDisplayMonitors(None, None, Some(add), LPARAM(&mut out as *mut _ as isize));
        let w = GetSystemMetrics(SM_CXVIRTUALSCREEN);
        let h = GetSystemMetrics(SM_CYVIRTUALSCREEN);
        if w > 0 && h > 0 {
            out.push((w as u32, h as u32));
        }
    }
    out
}

#[cfg(not(windows))]
pub fn screen_sizes() -> Vec<(u32, u32)> {
    Vec::new()
}

/// Bağlantı kuralına uyan metni tarayıcıda açılacak adrese çevirir.
/// `www.` ile başlayanlara `https://` eklenir; uymayan metin `None` döner.
pub fn link_url(text: &str) -> Option<String> {
    let t = text.trim();
    if !is_link(t) {
        return None;
    }
    if t.to_ascii_lowercase().starts_with("www.") {
        Some(format!("https://{t}"))
    } else {
        Some(t.to_string())
    }
}

fn is_json(t: &str) -> bool {
    let starts = t.starts_with('{') || t.starts_with('[');
    let ends = t.ends_with('}') || t.ends_with(']');
    starts && ends && serde_json::from_str::<serde_json::Value>(t).is_ok()
}

fn is_link(t: &str) -> bool {
    if t.chars().any(char::is_whitespace) {
        return false;
    }
    let lower = t.to_ascii_lowercase();
    let rest = if let Some(r) = lower.strip_prefix("https://").or_else(|| lower.strip_prefix("http://")) {
        r
    } else if lower.starts_with("www.") {
        &lower[..]
    } else {
        return false;
    };
    let host = rest.split(['/', '?', '#']).next().unwrap_or("");
    let host = host.rsplit('@').next().unwrap_or(host);
    let host = host.split(':').next().unwrap_or(host);
    host == "localhost" || is_domain(host) || host.parse::<std::net::Ipv4Addr>().is_ok()
}

/// En az iki etiketli, harf ile biten bir alan adı (ör. tuckler.app).
fn is_domain(host: &str) -> bool {
    let labels: Vec<&str> = host.split('.').collect();
    if labels.len() < 2 {
        return false;
    }
    let label_ok = |l: &str| {
        !l.is_empty()
            && !l.starts_with('-')
            && !l.ends_with('-')
            && l.chars().all(|c| c.is_alphanumeric() || c == '-')
    };
    let tld = labels[labels.len() - 1];
    labels.iter().all(|l| label_ok(l)) && tld.chars().count() >= 2 && tld.chars().all(char::is_alphabetic)
}

fn is_email(t: &str) -> bool {
    let mut parts = t.split('@');
    let (Some(local), Some(domain), None) = (parts.next(), parts.next(), parts.next()) else {
        return false;
    };
    !local.is_empty()
        && !local.starts_with('.')
        && !local.ends_with('.')
        && !local.contains("..")
        && local.chars().all(|c| c.is_alphanumeric() || "._%+-'".contains(c))
        && is_domain(&domain.to_lowercase())
}

fn is_iban(t: &str) -> bool {
    let s: String = t.chars().filter(|c| *c != ' ').collect::<String>().to_ascii_uppercase();
    if s.len() != 26 || !s.starts_with("TR") || !s[2..].bytes().all(|b| b.is_ascii_digit()) {
        return false;
    }
    // ISO 13616: ilk 4 karakter sona alınır, harfler sayıya çevrilir, mod 97 == 1.
    let rearranged = format!("{}{}", &s[4..], &s[..4]);
    let mut rem: u32 = 0;
    for c in rearranged.chars() {
        let v = if c.is_ascii_digit() { c as u32 - '0' as u32 } else { c as u32 - 'A' as u32 + 10 };
        let digits = if v >= 10 { 100 } else { 10 };
        rem = (rem * digits + v) % 97;
    }
    rem == 1
}

fn is_color(t: &str) -> bool {
    let lower = t.to_ascii_lowercase();
    if let Some(hex) = lower.strip_prefix('#') {
        return matches!(hex.len(), 3 | 4 | 6 | 8) && hex.bytes().all(|b| b.is_ascii_hexdigit());
    }
    for name in ["rgba(", "rgb(", "hsla(", "hsl("] {
        if let Some(body) = lower.strip_prefix(name).and_then(|r| r.strip_suffix(')')) {
            let parts: Vec<&str> = body
                .split([',', ' ', '/'])
                .map(str::trim)
                .filter(|p| !p.is_empty())
                .collect();
            let numeric = |p: &str| {
                let p = p.trim_end_matches(['%']).trim_end_matches("deg");
                !p.is_empty() && p.parse::<f64>().is_ok()
            };
            return (parts.len() == 3 || parts.len() == 4) && parts.iter().all(|p| numeric(p));
        }
    }
    false
}

const TR_MONTHS: [&str; 12] = [
    "ocak", "şubat", "mart", "nisan", "mayıs", "haziran", "temmuz", "ağustos", "eylül", "ekim", "kasım", "aralık",
];

/// IPv4 (192.168.1.1, isteğe bağlı :port ya da /önek) veya IPv6 (2001:db8::1,
/// isteğe bağlı /önek; port ancak köşeli parantezle: [2001:db8::1]:443).
/// Ayrıştırmayı standart kitaplık yapar: baştaki sıfırlı (192.168.01.1) ve 255'i
/// aşan parçalar reddedilir. Tek başına "::" adres sayılmaz.
pub fn is_ip(t: &str) -> bool {
    use std::net::{Ipv4Addr, Ipv6Addr};
    let port_ok = |p: &str| p.parse::<u16>().is_ok_and(|n| n > 0);
    let prefix_ok = |p: &str, max: u8| !p.is_empty() && p.len() <= 3 && p.parse::<u8>().is_ok_and(|n| n <= max);
    let v6 = |a: &str| a != "::" && a.parse::<Ipv6Addr>().is_ok();

    if let Some(rest) = t.strip_prefix('[') {
        let Some((addr, after)) = rest.split_once(']') else { return false };
        return v6(addr) && (after.is_empty() || after.strip_prefix(':').is_some_and(port_ok));
    }
    let (addr, prefix) = match t.split_once('/') {
        Some((a, p)) => (a, Some(p)),
        None => (t, None),
    };
    if addr.matches(':').count() >= 2 {
        return v6(addr) && prefix.is_none_or(|p| prefix_ok(p, 128));
    }
    let (host, port) = match addr.split_once(':') {
        Some((h, p)) => (h, Some(p)),
        None => (addr, None),
    };
    if prefix.is_some() && port.is_some() {
        return false;
    }
    host.parse::<Ipv4Addr>().is_ok() && port.is_none_or(port_ok) && prefix.is_none_or(|p| prefix_ok(p, 32))
}

fn is_date(t: &str) -> bool {
    let (date, time) = match t.split_once(['T', ' ']) {
        // "12 Mart 2024" boşluk içerir; önce onu dene.
        _ if is_tr_month_date(t) => return true,
        Some((d, rest)) => (d, Some(rest)),
        None => (t, None),
    };
    let date_ok = is_iso_date(date) || is_tr_numeric_date(date);
    if !date_ok {
        // Yalnızca saat: 14:30 veya 14:30:05
        return time.is_none() && is_time(t);
    }
    match time {
        None => true,
        Some(time) => {
            // ISO saat dilimi ekleri: Z, +03:00, -0500
            let time = time.trim_end_matches('Z');
            let time = match time.rfind(['+', '-']) {
                Some(i) if i > 0 => &time[..i],
                _ => time,
            };
            is_time(time.split('.').next().unwrap_or(time))
        }
    }
}

fn digits(s: &str, n: usize) -> Option<u32> {
    (s.len() == n && s.bytes().all(|b| b.is_ascii_digit())).then(|| s.parse().unwrap())
}

fn valid_ymd(y: u32, m: u32, d: u32) -> bool {
    let days = match m {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if (y % 4 == 0 && y % 100 != 0) || y % 400 == 0 => 29,
        2 => 28,
        _ => return false,
    };
    (1000..=9999).contains(&y) && (1..=days).contains(&d)
}

fn is_iso_date(s: &str) -> bool {
    let p: Vec<&str> = s.split('-').collect();
    matches!(p[..], [y, m, d] if matches!((digits(y, 4), digits(m, 2), digits(d, 2)),
        (Some(y), Some(m), Some(d)) if valid_ymd(y, m, d)))
}

fn is_tr_numeric_date(s: &str) -> bool {
    for sep in ['.', '/'] {
        let p: Vec<&str> = s.split(sep).collect();
        if let [d, m, y] = p[..] {
            let day = (1..=2).contains(&d.len()).then(|| d.parse::<u32>().ok()).flatten();
            let month = (1..=2).contains(&m.len()).then(|| m.parse::<u32>().ok()).flatten();
            if let (Some(d), Some(m), Some(y)) = (day, month, digits(y, 4)) {
                return valid_ymd(y, m, d);
            }
        }
    }
    false
}

fn is_tr_month_date(t: &str) -> bool {
    let p: Vec<&str> = t.split_whitespace().collect();
    let [d, month, y, rest @ ..] = &p[..] else { return false };
    let Some(m) = TR_MONTHS.iter().position(|name| *name == month.to_lowercase()) else {
        return false;
    };
    let day = (1..=2).contains(&d.len()).then(|| d.parse::<u32>().ok()).flatten();
    let ok = matches!((day, digits(y, 4)), (Some(d), Some(y)) if valid_ymd(y, m as u32 + 1, d));
    ok && match rest {
        [] => true,
        [time] => is_time(time),
        _ => false,
    }
}

fn is_time(s: &str) -> bool {
    let p: Vec<&str> = s.split(':').collect();
    let hm = |h: &str, m: &str| {
        let h = (1..=2).contains(&h.len()).then(|| h.parse::<u32>().ok()).flatten();
        matches!((h, digits(m, 2)), (Some(h), Some(m)) if h < 24 && m < 60)
    };
    match p[..] {
        [h, m] => hm(h, m),
        [h, m, s] => hm(h, m) && matches!(digits(s, 2), Some(s) if s < 60),
        _ => false,
    }
}

fn is_phone(t: &str) -> bool {
    if !t.chars().all(|c| c.is_ascii_digit() || " -().+".contains(c)) {
        return false;
    }
    let plus = t.starts_with('+');
    if t[1..].contains('+') {
        return false;
    }
    let d: String = t.chars().filter(char::is_ascii_digit).collect();
    let separated = t.chars().any(|c| " -()".contains(c));
    if plus {
        return (8..=15).contains(&d.len());
    }
    // TR: 0 5xx xxx xx xx (11 hane) veya 5xx xxx xx xx (10 hane, mobil).
    let tr = (d.len() == 11 && d.starts_with('0')) || (d.len() == 10 && d.starts_with('5'));
    // Ayraçsız uzun rakam dizileri sayıdır; ayraçlı ise TR biçimi aranır.
    tr && (separated || d.len() == t.len())
}

const CURRENCIES: [&str; 11] = ["₺", "$", "€", "£", "tl", "try", "usd", "eur", "gbp", "%", "₸"];

fn is_number(t: &str) -> bool {
    let mut s = t.to_lowercase();
    for c in CURRENCIES {
        if let Some(r) = s.strip_prefix(c) {
            s = r.trim_start().to_string();
            break;
        }
        if let Some(r) = s.strip_suffix(c) {
            s = r.trim_end().to_string();
            break;
        }
    }
    let s = s.strip_prefix(['-', '+']).unwrap_or(&s);
    let first_digit = s.chars().next().is_some_and(|c| c.is_ascii_digit());
    let last_digit = s.chars().last().is_some_and(|c| c.is_ascii_digit());
    first_digit
        && last_digit
        && s.chars().all(|c| c.is_ascii_digit() || c == '.' || c == ',' || c == ' ')
        && !s.contains("..")
        && !s.contains(",,")
}

fn looks_like_path(t: &str) -> bool {
    let b = t.as_bytes();
    let drive = b.len() >= 3 && b[0].is_ascii_alphabetic() && b[1] == b':' && (b[2] == b'\\' || b[2] == b'/');
    let unc = t.starts_with("\\\\") && t.len() > 2;
    let home = t.starts_with("~/") || t.starts_with("~\\");
    (drive || unc || home) && !t.contains(['<', '>', '|', '"', '?', '*'])
}

#[cfg(test)]
mod image_tests {
    use super::*;

    fn bmp(w: i32, h: i32) -> Vec<u8> {
        let mut b = vec![0u8; 54];
        b[..2].copy_from_slice(b"BM");
        b[18..22].copy_from_slice(&w.to_le_bytes());
        b[22..26].copy_from_slice(&h.to_le_bytes());
        b
    }

    #[test]
    fn reads_bmp_size_including_top_down() {
        assert_eq!(bmp_size(&bmp(1920, 1080)), Some((1920, 1080)));
        assert_eq!(bmp_size(&bmp(800, -600)), Some((800, 600)));
        assert_eq!(bmp_size(&[1, 2, 3]), None);
        assert_eq!(bmp_size(&bmp(0, 10)), None);
    }

    #[test]
    fn screen_sized_or_tool_images_are_screenshots() {
        let screens = [(1920, 1080), (2560, 1440), (4480, 1440)];
        assert_eq!(classify_image(&bmp(1920, 1080), None, &screens), Some(Category::Screenshot));
        assert_eq!(classify_image(&bmp(4480, -1440), None, &screens), Some(Category::Screenshot));
        assert_eq!(
            classify_image(&bmp(412, 233), Some(r"C:\Windows\SystemApps\ScreenClippingHost.exe"), &screens),
            Some(Category::Screenshot)
        );
        assert_eq!(classify_image(&bmp(412, 233), Some("SnippingTool.exe"), &screens), Some(Category::Screenshot));
        assert_eq!(classify_image(&bmp(4032, 3024), Some("chrome.exe"), &screens), Some(Category::Photo));
        // Tuckler'ın kendi ekran görüntüsü aracı.
        assert_eq!(classify_image(&bmp(10, 10), Some(r"C:\x\tuckler.exe"), &screens), Some(Category::Screenshot));
        assert_eq!(classify_image(&[0; 4], None, &screens), None);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use Category::*;

    fn c(t: &str) -> Option<Category> {
        classify(t, |_| false)
    }

    #[test]
    fn ip_addresses() {
        for t in [
            "192.168.1.1",
            " 10.0.0.254 ",
            "8.8.8.8",
            "0.0.0.0",
            "255.255.255.255",
            "192.168.1.10:8080",
            "10.0.0.0/8",
            "172.16.0.0/12",
            "::1",
            "2001:db8::1",
            "fe80::1ff:fe23:4567:890a",
            "2001:0db8:85a3:0000:0000:8a2e:0370:7334",
            "2001:db8::/32",
            "[2001:db8::1]:443",
            "::ffff:192.0.2.128",
        ] {
            assert_eq!(c(t), Some(Ip), "{t}");
        }
        for t in [
            "256.1.1.1",
            "192.168.1",
            "192.168.01.1",
            "1.2.3.4.5",
            "192.168.1.1:99999",
            "10.0.0.0/33",
            "2001:db8::/129",
            "::",
            "12:30",
            "12:30:45",
            "3.14",
            "1.234.567",
            "abc::def::1",
        ] {
            assert_ne!(c(t), Some(Ip), "{t}");
        }
        // Bir adresi içeren bağlantı hâlâ bağlantıdır.
        assert_eq!(c("http://192.168.1.1/admin"), Some(Link));
        assert_eq!(Category::from_id("ip"), Some(Ip));
    }

    #[test]
    fn links() {
        for t in ["https://example.com", "http://localhost:1420/menu", "  www.tuckler.app/a?b=1 ", "HTTPS://Ünlü.com.tr"] {
            assert_eq!(c(t), Some(Link), "{t}");
        }
        for t in ["https://", "https://nodot", "www.", "bkz https://x.com", "ftp://x.com"] {
            assert_ne!(c(t), Some(Link), "{t}");
        }
    }

    #[test]
    fn emails() {
        assert_eq!(c("ali.veli+tuckler@ornek.com.tr"), Some(Email));
        for t in ["a@b", "@x.com", "a@@x.com", "a b@x.com", "a..b@x.com"] {
            assert_ne!(c(t), Some(Email), "{t}");
        }
    }

    #[test]
    fn ibans_need_a_valid_checksum() {
        assert_eq!(c("TR33 0006 1005 1978 6457 8413 26"), Some(Iban));
        assert_eq!(c("tr330006100519786457841326"), Some(Iban));
        assert_ne!(c("TR34 0006 1005 1978 6457 8413 26"), Some(Iban));
        assert_ne!(c("DE89 3704 0044 0532 0130 00"), Some(Iban));
    }

    #[test]
    fn colors() {
        for t in ["#fff", "#1E90FF", "#1e90ff80", "rgb(30, 144, 255)", "rgba(0 0 0 / 50%)", "hsl(210deg 100% 56%)"] {
            assert_eq!(c(t), Some(Color), "{t}");
        }
        for t in ["#ggg", "#12345", "rgb(1,2)", "rgb(a,b,c)"] {
            assert_ne!(c(t), Some(Color), "{t}");
        }
    }

    #[test]
    fn json_objects_and_arrays_only() {
        assert_eq!(c("{\"a\": 1}"), Some(Json));
        assert_eq!(c("[\n  1,\n  2\n]"), Some(Json));
        assert_ne!(c("{not json}"), Some(Json));
        assert_ne!(c("\"just a string\""), Some(Json));
    }

    #[test]
    fn dates_and_times() {
        for t in [
            "2026-12-11",
            "2026-12-11T09:30:00Z",
            "2026-12-11 09:30",
            "2026-12-11T09:30:00.123+03:00",
            "11.12.2026",
            "1/2/2026",
            "29.02.2024",
            "11 Aralık 2026",
            "3 mart 2025 14:05",
            "23:59",
            "07:05:09",
        ] {
            assert_eq!(c(t), Some(Date), "{t}");
        }
        for t in ["2026-13-01", "31.04.2026", "29.02.2025", "24:00", "12 Smarch 2025"] {
            assert_ne!(c(t), Some(Date), "{t}");
        }
    }

    #[test]
    fn phones() {
        for t in ["0532 123 45 67", "+90 532 123 45 67", "(0212) 555-12-12", "5321234567", "+44 20 7946 0958"] {
            assert_eq!(c(t), Some(Phone), "{t}");
        }
        for t in ["1234567890", "053", "+12"] {
            assert_ne!(c(t), Some(Phone), "{t}");
        }
    }

    #[test]
    fn numbers_and_amounts() {
        for t in ["42", "-3,5", "1.250,00 ₺", "$19.99", "1 250 TL", "%18", "1234567890"] {
            assert_eq!(c(t), Some(Number), "{t}");
        }
        for t in ["1.2.3a", "12..3", "₺", "abc"] {
            assert_ne!(c(t), Some(Number), "{t}");
        }
    }

    #[test]
    fn paths_must_exist() {
        let exists = |p: &str| p == r"C:\Windows\notepad.exe" || p == r"\\nas\paylasim";
        assert_eq!(classify(r"C:\Windows\notepad.exe", exists), Some(Path));
        assert_eq!(classify(r"\\nas\paylasim", exists), Some(Path));
        assert_eq!(classify(r"C:\yok\dosya.txt", exists), None);
        assert_eq!(classify("relative/path.txt", |_| true), None);
    }

    #[test]
    fn plain_text_and_multiline_have_no_category() {
        assert_eq!(c("merhaba dünya"), None);
        assert_eq!(c("https://a.com\nhttps://b.com"), None);
        assert_eq!(c("   "), None);
    }

    #[test]
    fn link_urls_open_only_web_addresses() {
        assert_eq!(link_url(" www.tuckler.app/a ").as_deref(), Some("https://www.tuckler.app/a"));
        assert_eq!(link_url("http://localhost:1420").as_deref(), Some("http://localhost:1420"));
        assert_eq!(link_url("file:///C:/Windows/notepad.exe"), None);
        assert_eq!(link_url("javascript:alert(1)"), None);
        assert_eq!(link_url("not a link"), None);
    }

    #[test]
    fn ids_round_trip() {
        for cat in Category::ALL {
            assert_eq!(Category::from_id(cat.id()), Some(cat));
        }
    }
}
