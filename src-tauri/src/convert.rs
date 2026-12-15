//! Kategoriye göre biçim çevirileri (sağ tık › Copy as): renk (HEX/RGB/HSL), tarih,
//! sayı ve izleme parametrelerinden temizlenmiş link. Hepsi saf işlev.

/// Bir renk: 0–255 kanallar ve 0–1 saydamlık.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Color {
    pub r: u8,
    pub g: u8,
    pub b: u8,
    pub a: f64,
}

/// `#rgb`, `#rgba`, `#rrggbb`, `#rrggbbaa`, `rgb(…)`/`rgba(…)` ve `hsl(…)`/`hsla(…)`.
pub fn parse_color(text: &str) -> Option<Color> {
    let t = text.trim().to_ascii_lowercase();
    if let Some(hex) = t.strip_prefix('#') {
        if !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
            return None;
        }
        let digit = |i: usize| u8::from_str_radix(&hex[i..=i], 16).ok().map(|v| v * 17);
        let pair = |i: usize| u8::from_str_radix(&hex[i..i + 2], 16).ok();
        return match hex.len() {
            3 | 4 => Some(Color {
                r: digit(0)?,
                g: digit(1)?,
                b: digit(2)?,
                a: if hex.len() == 4 { f64::from(digit(3)?) / 255.0 } else { 1.0 },
            }),
            6 | 8 => Some(Color {
                r: pair(0)?,
                g: pair(2)?,
                b: pair(4)?,
                a: if hex.len() == 8 { f64::from(pair(6)?) / 255.0 } else { 1.0 },
            }),
            _ => None,
        };
    }
    let (name, body) = t.split_once('(')?;
    let body = body.strip_suffix(')')?;
    let parts: Vec<&str> = body.split([',', ' ', '/']).map(str::trim).filter(|p| !p.is_empty()).collect();
    if !(parts.len() == 3 || parts.len() == 4) {
        return None;
    }
    let alpha = match parts.get(3) {
        Some(p) => fraction(p)?,
        None => 1.0,
    };
    match name.trim() {
        "rgb" | "rgba" => {
            let channel = |p: &str| -> Option<u8> {
                let v = match p.strip_suffix('%') {
                    Some(pct) => pct.parse::<f64>().ok()? * 2.55,
                    None => p.parse::<f64>().ok()?,
                };
                Some(v.round().clamp(0.0, 255.0) as u8)
            };
            Some(Color { r: channel(parts[0])?, g: channel(parts[1])?, b: channel(parts[2])?, a: alpha })
        }
        "hsl" | "hsla" => {
            let h = parts[0].trim_end_matches("deg").parse::<f64>().ok()?;
            let s = parts[1].trim_end_matches('%').parse::<f64>().ok()? / 100.0;
            let l = parts[2].trim_end_matches('%').parse::<f64>().ok()? / 100.0;
            let (r, g, b) = hsl_to_rgb(h, s.clamp(0.0, 1.0), l.clamp(0.0, 1.0));
            Some(Color { r, g, b, a: alpha })
        }
        _ => None,
    }
}

/// Saydamlık: 0.5 ya da %50.
fn fraction(p: &str) -> Option<f64> {
    let v = match p.strip_suffix('%') {
        Some(pct) => pct.parse::<f64>().ok()? / 100.0,
        None => p.parse::<f64>().ok()?,
    };
    Some(v.clamp(0.0, 1.0))
}

fn hsl_to_rgb(h: f64, s: f64, l: f64) -> (u8, u8, u8) {
    let c = (1.0 - (2.0 * l - 1.0).abs()) * s;
    let h = h.rem_euclid(360.0) / 60.0;
    let x = c * (1.0 - (h % 2.0 - 1.0).abs());
    let (r, g, b) = match h as u32 {
        0 => (c, x, 0.0),
        1 => (x, c, 0.0),
        2 => (0.0, c, x),
        3 => (0.0, x, c),
        4 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    let m = l - c / 2.0;
    let to = |v: f64| ((v + m) * 255.0).round().clamp(0.0, 255.0) as u8;
    (to(r), to(g), to(b))
}

fn rgb_to_hsl(c: Color) -> (f64, f64, f64) {
    let (r, g, b) = (f64::from(c.r) / 255.0, f64::from(c.g) / 255.0, f64::from(c.b) / 255.0);
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let l = (max + min) / 2.0;
    let d = max - min;
    if d == 0.0 {
        return (0.0, 0.0, l * 100.0);
    }
    let s = d / (1.0 - (2.0 * l - 1.0).abs());
    let h = if max == r {
        60.0 * ((g - b) / d).rem_euclid(6.0)
    } else if max == g {
        60.0 * ((b - r) / d + 2.0)
    } else {
        60.0 * ((r - g) / d + 4.0)
    };
    (h, s * 100.0, l * 100.0)
}

/// Saydamlığı en fazla iki ondalıkla yazar (0.5, 0.25, 1).
fn alpha_text(a: f64) -> String {
    let s = format!("{:.2}", a);
    s.trim_end_matches('0').trim_end_matches('.').to_string()
}

pub fn color_hex(c: Color) -> String {
    if c.a < 1.0 {
        format!("#{:02x}{:02x}{:02x}{:02x}", c.r, c.g, c.b, (c.a * 255.0).round() as u8)
    } else {
        format!("#{:02x}{:02x}{:02x}", c.r, c.g, c.b)
    }
}

pub fn color_rgb(c: Color) -> String {
    if c.a < 1.0 {
        format!("rgba({}, {}, {}, {})", c.r, c.g, c.b, alpha_text(c.a))
    } else {
        format!("rgb({}, {}, {})", c.r, c.g, c.b)
    }
}

pub fn color_hsl(c: Color) -> String {
    let (h, s, l) = rgb_to_hsl(c);
    let (h, s, l) = (h.round() as i64 % 360, s.round() as i64, l.round() as i64);
    if c.a < 1.0 {
        format!("hsla({h}, {s}%, {l}%, {})", alpha_text(c.a))
    } else {
        format!("hsl({h}, {s}%, {l}%)")
    }
}

const TR_MONTHS: [&str; 12] = [
    "ocak", "şubat", "mart", "nisan", "mayıs", "haziran", "temmuz", "ağustos", "eylül", "ekim", "kasım", "aralık",
];

/// Bir tarih ve (varsa) arkasındaki saat kısmı, olduğu gibi.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Date {
    pub year: u32,
    pub month: u32,
    pub day: u32,
    /// Tarihten sonraki ayırıcı ve saat ("T14:30", " 09:00"); yoksa boş.
    pub rest: String,
}

fn valid(y: u32, m: u32, d: u32) -> bool {
    let days = match m {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if (y.is_multiple_of(4) && !y.is_multiple_of(100)) || y.is_multiple_of(400) => 29,
        2 => 28,
        _ => return false,
    };
    (1..=days).contains(&d) && y >= 1
}

/// `2026-12-14`, `14.12.2026`, `14/12/2026` (gün önce) ve `14 Aralık 2026`; arkasında saat olabilir.
pub fn parse_date(text: &str) -> Option<Date> {
    let t = text.trim();
    let words: Vec<&str> = t.split_whitespace().collect();
    if let [d, month, y, rest @ ..] = &words[..]
        && let Some(m) = TR_MONTHS.iter().position(|n| *n == month.to_lowercase())
    {
        let (d, y) = (d.parse::<u32>().ok()?, y.parse::<u32>().ok()?);
        let m = m as u32 + 1;
        let rest = if rest.is_empty() { String::new() } else { format!(" {}", rest.join(" ")) };
        return valid(y, m, d).then_some(Date { year: y, month: m, day: d, rest });
    }
    let split = t.find(['T', ' ']).unwrap_or(t.len());
    let (date, rest) = t.split_at(split);
    let num = |s: &str, len: std::ops::RangeInclusive<usize>| {
        (len.contains(&s.len()) && s.bytes().all(|b| b.is_ascii_digit())).then(|| s.parse::<u32>().ok()).flatten()
    };
    let (y, m, d) = if let [y, m, d] = date.split('-').collect::<Vec<_>>()[..] {
        (num(y, 4..=4)?, num(m, 1..=2)?, num(d, 1..=2)?)
    } else {
        let sep = if date.contains('.') { '.' } else { '/' };
        let [d, m, y] = date.split(sep).collect::<Vec<_>>()[..] else { return None };
        (num(y, 4..=4)?, num(m, 1..=2)?, num(d, 1..=2)?)
    };
    valid(y, m, d).then(|| Date { year: y, month: m, day: d, rest: rest.to_string() })
}

pub fn date_iso(d: &Date) -> String {
    format!("{:04}-{:02}-{:02}{}", d.year, d.month, d.day, d.rest)
}

pub fn date_dots(d: &Date) -> String {
    // ISO'daki "T" ayırıcısı noktalı tarihte boşluk olur.
    let rest = d.rest.strip_prefix('T').map(|r| format!(" {r}")).unwrap_or_else(|| d.rest.clone());
    format!("{:02}.{:02}.{:04}{}", d.day, d.month, d.year, rest)
}

/// Bir sayı: işaret, tam kısım rakamları ve (varsa) ondalık rakamları.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Number {
    pub negative: bool,
    pub int: String,
    pub frac: String,
}

/// Binlik ayırıcılı ya da ayırıcısız sayı. Hem nokta hem virgül varsa sondaki ondalıktır.
/// Tek bir ayırıcı ve ardında tam üç rakam belirsizdir ("1.234"): `turkish` ise nokta
/// binliktir, değilse virgül binliktir.
pub fn parse_number(text: &str, turkish: bool) -> Option<Number> {
    let t: String = text.trim().chars().filter(|c| !matches!(c, ' ' | '\u{a0}' | '\u{202f}' | '\'')).collect();
    let (negative, body) = match t.strip_prefix('-') {
        Some(r) => (true, r),
        None => (false, t.strip_prefix('+').unwrap_or(&t)),
    };
    if body.is_empty()
        || !body.bytes().all(|b| b.is_ascii_digit() || b == b'.' || b == b',')
        || !body.as_bytes()[0].is_ascii_digit()
        || !body.as_bytes()[body.len() - 1].is_ascii_digit()
    {
        return None;
    }
    let dots = body.matches('.').count();
    let commas = body.matches(',').count();
    let decimal = match (dots, commas) {
        (0, 0) => None,
        (_, 0) | (0, _) => {
            let sep = if dots > 0 { '.' } else { ',' };
            let count = dots + commas;
            let after = body.len() - body.rfind(sep)? - 1;
            let group = if turkish { '.' } else { ',' };
            if count > 1 || (after == 3 && sep == group) { None } else { Some(sep) }
        }
        _ => body.rfind(['.', ',']).map(|i| body.as_bytes()[i] as char),
    };
    let (int, frac) = match decimal {
        Some(sep) => {
            let i = body.rfind(sep)?;
            (&body[..i], &body[i + 1..])
        }
        None => (body, ""),
    };
    if frac.contains(['.', ',']) {
        return None;
    }
    // Binlik gruplar: tek tür ayırıcı, ilk grup 1–3, sonrakiler tam 3 rakam.
    if int.contains(['.', ',']) {
        let sep = if int.contains('.') { '.' } else { ',' };
        let groups: Vec<&str> = int.split(sep).collect();
        let ok = groups.iter().all(|g| g.bytes().all(|b| b.is_ascii_digit()))
            && (1..=3).contains(&groups[0].len())
            && groups[1..].iter().all(|g| g.len() == 3);
        if !ok {
            return None;
        }
    }
    let int: String = int.chars().filter(char::is_ascii_digit).collect();
    let int = int.trim_start_matches('0');
    Some(Number { negative, int: if int.is_empty() { "0".into() } else { int.into() }, frac: frac.into() })
}

fn grouped(int: &str, sep: char) -> String {
    let mut out = String::new();
    for (i, c) in int.chars().enumerate() {
        if i > 0 && (int.len() - i).is_multiple_of(3) {
            out.push(sep);
        }
        out.push(c);
    }
    out
}

fn number_with(n: &Number, group: Option<char>, decimal: char) -> String {
    let int = match group {
        Some(g) => grouped(&n.int, g),
        None => n.int.clone(),
    };
    let sign = if n.negative { "-" } else { "" };
    if n.frac.is_empty() { format!("{sign}{int}") } else { format!("{sign}{int}{decimal}{}", n.frac) }
}

/// Ayırıcısız, ondalık noktalı: hesap tablosu ve kod için.
pub fn number_plain(n: &Number) -> String {
    number_with(n, None, '.')
}

/// 1.234,5
pub fn number_dots(n: &Number) -> String {
    number_with(n, Some('.'), ',')
}

/// 1,234.5
pub fn number_commas(n: &Number) -> String {
    number_with(n, Some(','), '.')
}

/// İzleme parametreleri: reklam ve e-posta kampanyalarının ziyaretçiyi tanıması için
/// eklenir, sayfanın kendisi için gerekmez.
const TRACKING: [&str; 19] = [
    "fbclid", "gclid", "dclid", "gbraid", "wbraid", "msclkid", "mc_cid", "mc_eid", "igshid", "igsh", "yclid",
    "_hsenc", "_hsmi", "mkt_tok", "ttclid", "twclid", "li_fat_id", "_gl", "srsltid",
];
/// `si` yalnızca bu sitelerde paylaşım izidir; başka yerde anlamlı olabilir.
const SI_HOSTS: [&str; 4] = ["youtube.com", "youtu.be", "spotify.com", "music.youtube.com"];

/// Linkten izleme parametrelerini atar; bir şey atılmadıysa `None`.
pub fn clean_link(url: &str) -> Option<String> {
    let url = url.trim();
    let (main, fragment) = match url.split_once('#') {
        Some((m, f)) => (m, Some(f)),
        None => (url, None),
    };
    let (base, query) = main.split_once('?')?;
    let host = base.split("://").nth(1).unwrap_or(base).split('/').next().unwrap_or("").to_ascii_lowercase();
    let si_tracks = SI_HOSTS.iter().any(|h| host == *h || host.ends_with(&format!(".{h}")));
    let kept: Vec<&str> = query
        .split('&')
        .filter(|p| {
            let key = p.split('=').next().unwrap_or("").to_ascii_lowercase();
            !(key.starts_with("utm_") || TRACKING.contains(&key.as_str()) || (si_tracks && key == "si"))
        })
        .collect();
    if kept.len() == query.split('&').count() {
        return None;
    }
    let mut out = base.to_string();
    let kept: Vec<&str> = kept.into_iter().filter(|p| !p.is_empty()).collect();
    if !kept.is_empty() {
        out.push('?');
        out.push_str(&kept.join("&"));
    }
    if let Some(f) = fragment {
        out.push('#');
        out.push_str(f);
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colors_convert_between_formats() {
        let c = parse_color("#FF8000").unwrap();
        assert_eq!(color_rgb(c), "rgb(255, 128, 0)");
        assert_eq!(color_hsl(c), "hsl(30, 100%, 50%)");
        assert_eq!(color_hex(parse_color("rgb(255, 128, 0)").unwrap()), "#ff8000");
        assert_eq!(color_hex(parse_color("hsl(30, 100%, 50%)").unwrap()), "#ff8000");
        assert_eq!(color_hex(parse_color("#f80").unwrap()), "#ff8800");
        let half = parse_color("rgba(0 0 255 / 50%)").unwrap();
        assert_eq!(color_rgb(half), "rgba(0, 0, 255, 0.5)");
        assert_eq!(color_hex(half), "#0000ff80");
        assert_eq!(color_hsl(half), "hsla(240, 100%, 50%, 0.5)");
        assert_eq!(color_hsl(parse_color("#808080").unwrap()), "hsl(0, 0%, 50%)");
        assert_eq!(parse_color("#12345"), None);
        assert_eq!(parse_color("cmyk(1, 2, 3)"), None);
    }

    #[test]
    fn dates_switch_between_iso_and_dots() {
        let d = parse_date("14.12.2026").unwrap();
        assert_eq!(date_iso(&d), "2026-12-14");
        assert_eq!(date_dots(&parse_date("2026-12-14").unwrap()), "14.12.2026");
        assert_eq!(date_dots(&parse_date("2026-12-14T09:30").unwrap()), "14.12.2026 09:30");
        assert_eq!(date_iso(&parse_date("4/1/2026").unwrap()), "2026-01-04");
        assert_eq!(date_iso(&parse_date("14 Aralık 2026 10:00").unwrap()), "2026-12-14 10:00");
        assert_eq!(parse_date("31.02.2026"), None);
        assert_eq!(parse_date("hello"), None);
    }

    #[test]
    fn numbers_regroup() {
        let tr = |s| parse_number(s, true).unwrap();
        let en = |s| parse_number(s, false).unwrap();
        assert_eq!(number_commas(&tr("1.234.567,89")), "1,234,567.89");
        assert_eq!(number_dots(&en("1,234,567.89")), "1.234.567,89");
        assert_eq!(number_plain(&tr("-1.234,5")), "-1234.5");
        // Belirsiz "1.234": Türkçede binlik, İngilizcede ondalık.
        assert_eq!(number_plain(&tr("1.234")), "1234");
        assert_eq!(number_plain(&en("1.234")), "1.234");
        assert_eq!(number_plain(&en("1,234")), "1234");
        assert_eq!(number_dots(&en("1234567")), "1.234.567");
        assert_eq!(number_commas(&tr("1 234,5")), "1,234.5");
        assert_eq!(number_plain(&tr("0,5")), "0.5");
        assert_eq!(parse_number("12a", true), None);
        assert_eq!(parse_number("1,2,3.4.5", true), None);
    }

    #[test]
    fn links_lose_tracking_only() {
        assert_eq!(
            clean_link("https://shop.example.com/p?id=7&utm_source=x&utm_medium=y&fbclid=abc#top").as_deref(),
            Some("https://shop.example.com/p?id=7#top")
        );
        assert_eq!(clean_link("https://example.com/?gclid=1").as_deref(), Some("https://example.com/"));
        assert_eq!(
            clean_link("https://youtu.be/abc?si=XYZ&t=10").as_deref(),
            Some("https://youtu.be/abc?t=10")
        );
        // Başka sitelerde "si" dokunulmaz; değişen bir şey yoksa None.
        assert_eq!(clean_link("https://example.com/search?si=1&q=a"), None);
        assert_eq!(clean_link("https://example.com/a"), None);
    }
}
