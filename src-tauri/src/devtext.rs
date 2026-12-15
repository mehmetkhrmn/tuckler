//! Geliştirici dönüşümleri (Copy as): Base64, URL kodlama, camelCase / snake_case /
//! kebab-case, SHA-256, basit hesap ve HTML'den Markdown'a.
//!
//! Hepsi saf işlev ve çevrimdışı; dış kütüphane kullanmaz (SHA-256 dışında: sha2).

const B64: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

pub fn base64_encode(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let n = (chunk[0] as u32) << 16 | (*chunk.get(1).unwrap_or(&0) as u32) << 8 | *chunk.get(2).unwrap_or(&0) as u32;
        for k in 0..4 {
            if k <= chunk.len() {
                out.push(B64[(n >> (18 - 6 * k) & 63) as usize] as char);
            } else {
                out.push('=');
            }
        }
    }
    out
}

/// Standart ya da URL-güvenli (-_) Base64; boşluklar ve satır sonları atlanır, `=`
/// dolgusu isteğe bağlı. Sonuç UTF-8 metin değilse `None`.
pub fn base64_decode(text: &str) -> Option<String> {
    let mut bits = 0u32;
    let mut count = 0;
    let mut out = Vec::new();
    let body = text.trim().trim_end_matches('=');
    if body.is_empty() {
        return None;
    }
    for c in body.chars().filter(|c| !c.is_whitespace()) {
        let v = match c {
            'A'..='Z' => c as u32 - 'A' as u32,
            'a'..='z' => c as u32 - 'a' as u32 + 26,
            '0'..='9' => c as u32 - '0' as u32 + 52,
            '+' | '-' => 62,
            '/' | '_' => 63,
            _ => return None,
        };
        bits = bits << 6 | v;
        count += 6;
        if count >= 8 {
            count -= 8;
            out.push((bits >> count & 0xff) as u8);
        }
    }
    // Tek kalan 6 bitlik parça geçersiz uzunluk demektir.
    if count >= 6 {
        return None;
    }
    String::from_utf8(out).ok()
}

/// Yüzde kodlama: harf, rakam ve `-_.~` dışındaki her bayt %XX olur.
pub fn url_encode(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for b in text.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

/// %XX dizileri ve `+` (boşluk) çözülür. Hiç kodlama yoksa ya da sonuç UTF-8 değilse `None`.
pub fn url_decode(text: &str) -> Option<String> {
    if !text.contains('%') && !text.contains('+') {
        return None;
    }
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'%' => {
                let hex = text.get(i + 1..i + 3)?;
                out.push(u8::from_str_radix(hex, 16).ok()?);
                i += 3;
            }
            b'+' => {
                out.push(b' ');
                i += 1;
            }
            b => {
                out.push(b);
                i += 1;
            }
        }
    }
    String::from_utf8(out).ok()
}

/// Metni sözcüklere ayırır: boşluk, `-`, `_`, `.` ve küçükten büyüğe harf geçişi
/// ("parseHTMLText" → parse, HTML, Text).
fn words(text: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut cur = String::new();
    let chars: Vec<char> = text.chars().collect();
    for (i, &c) in chars.iter().enumerate() {
        if !c.is_alphanumeric() {
            if !cur.is_empty() {
                out.push(std::mem::take(&mut cur));
            }
            continue;
        }
        if c.is_uppercase() && !cur.is_empty() {
            let prev = chars[i - 1];
            let next_lower = chars.get(i + 1).is_some_and(|n| n.is_lowercase());
            if prev.is_lowercase() || prev.is_numeric() || (prev.is_uppercase() && next_lower) {
                out.push(std::mem::take(&mut cur));
            }
        }
        cur.push(c);
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

/// Satır satır çevrilir; boş satırlar korunur.
fn per_line(text: &str, f: impl Fn(&[String]) -> String) -> String {
    text.lines().map(|l| f(&words(l))).collect::<Vec<_>>().join("\n")
}

pub fn camel_case(text: &str) -> String {
    per_line(text, |ws| {
        ws.iter()
            .enumerate()
            .map(|(i, w)| {
                let low = w.to_lowercase();
                if i == 0 {
                    return low;
                }
                let mut cs = low.chars();
                cs.next().map(|f| f.to_uppercase().chain(cs).collect()).unwrap_or_default()
            })
            .collect()
    })
}

pub fn snake_case(text: &str) -> String {
    per_line(text, |ws| ws.iter().map(|w| w.to_lowercase()).collect::<Vec<_>>().join("_"))
}

pub fn kebab_case(text: &str) -> String {
    per_line(text, |ws| ws.iter().map(|w| w.to_lowercase()).collect::<Vec<_>>().join("-"))
}

pub fn sha256_hex(text: &str) -> String {
    use sha2::Digest;
    sha2::Sha256::digest(text.as_bytes()).iter().map(|b| format!("{b:02x}")).collect()
}

/// Dört işlem, üs (^), parantez, yüzde (%) ve tekli eksi. Ondalık ayırıcı nokta ya da
/// virgül; binlik ayırıcı yok. `=` ile bitebilir. Sonuç sayı değilse (sıfıra bölme) `None`.
pub fn calculate(text: &str) -> Option<String> {
    let expr: Vec<char> = text.trim().trim_end_matches('=').chars().filter(|c| !c.is_whitespace()).collect();
    // Yalnızca bir sayı: hesaplanacak bir şey yok.
    if expr.is_empty() || !expr.iter().any(|c| matches!(c, '+' | '-' | '*' | '/' | '^' | 'x' | '×' | '÷' | '%')) {
        return None;
    }
    let mut p = Calc { s: &expr, i: 0 };
    let v = p.sum()?;
    if p.i != expr.len() || !v.is_finite() {
        return None;
    }
    Some(format_number(v))
}

fn format_number(v: f64) -> String {
    let r = (v * 1e10).round() / 1e10;
    if r == r.trunc() && r.abs() < 1e15 {
        format!("{}", r as i64)
    } else {
        let s = format!("{r:.10}");
        s.trim_end_matches('0').trim_end_matches('.').to_string()
    }
}

struct Calc<'a> {
    s: &'a [char],
    i: usize,
}

impl Calc<'_> {
    fn peek(&self) -> Option<char> {
        self.s.get(self.i).copied()
    }
    fn sum(&mut self) -> Option<f64> {
        let mut v = self.product()?;
        while let Some(c @ ('+' | '-')) = self.peek() {
            self.i += 1;
            let r = self.product()?;
            v = if c == '+' { v + r } else { v - r };
        }
        Some(v)
    }
    fn product(&mut self) -> Option<f64> {
        let mut v = self.power()?;
        while let Some(c @ ('*' | '/' | 'x' | '×' | '÷')) = self.peek() {
            self.i += 1;
            let r = self.power()?;
            v = if matches!(c, '/' | '÷') {
                if r == 0.0 {
                    return None;
                }
                v / r
            } else {
                v * r
            };
        }
        Some(v)
    }
    fn power(&mut self) -> Option<f64> {
        let base = self.unary()?;
        if self.peek() == Some('^') {
            self.i += 1;
            // Sağdan birleşir: 2^3^2 = 2^9.
            return Some(base.powf(self.power()?));
        }
        Some(base)
    }
    fn unary(&mut self) -> Option<f64> {
        match self.peek()? {
            '-' => {
                self.i += 1;
                Some(-self.unary()?)
            }
            '+' => {
                self.i += 1;
                self.unary()
            }
            _ => self.atom(),
        }
    }
    fn atom(&mut self) -> Option<f64> {
        let v = if self.peek()? == '(' {
            self.i += 1;
            let v = self.sum()?;
            if self.peek()? != ')' {
                return None;
            }
            self.i += 1;
            v
        } else {
            let start = self.i;
            while self.peek().is_some_and(|c| c.is_ascii_digit() || c == '.' || c == ',') {
                self.i += 1;
            }
            let num: String = self.s[start..self.i].iter().map(|&c| if c == ',' { '.' } else { c }).collect();
            num.parse().ok()?
        };
        if self.peek() == Some('%') {
            self.i += 1;
            return Some(v / 100.0);
        }
        Some(v)
    }
}

/// Panodaki HTML (CF_HTML başlığıyla ya da düz) Markdown'a çevrilir: başlıklar,
/// kalın/italik, kod, linkler, listeler, alıntı, paragraf ve satır sonları. Diğer
/// etiketler atılır, yazıları kalır.
pub fn html_to_markdown(html: &str) -> String {
    let body = match (html.find("<!--StartFragment-->"), html.find("<!--EndFragment-->")) {
        (Some(a), Some(b)) if a < b => &html[a + "<!--StartFragment-->".len()..b],
        _ => html.find('<').map_or(html, |i| &html[i..]),
    };
    let mut out = String::new();
    let mut lists: Vec<(bool, usize)> = Vec::new(); // (sıralı mı, sayaç)
    let mut links: Vec<String> = Vec::new();
    let mut pre = false;
    let mut skip = 0usize; // <style>, <script>, <head> içindeyken
    let mut rest = body;
    while !rest.is_empty() {
        if let Some(tail) = rest.strip_prefix("<!--") {
            rest = tail.find("-->").map_or("", |e| &tail[e + 3..]);
            continue;
        }
        if rest.starts_with('<') {
            let Some(end) = rest.find('>') else { break };
            let tag = &rest[1..end];
            rest = &rest[end + 1..];
            let closing = tag.starts_with('/');
            let name: String = tag
                .trim_start_matches('/')
                .chars()
                .take_while(|c| c.is_ascii_alphanumeric())
                .collect::<String>()
                .to_ascii_lowercase();
            if matches!(name.as_str(), "style" | "script" | "head" | "title") {
                if closing {
                    skip = skip.saturating_sub(1);
                } else if !tag.ends_with('/') {
                    skip += 1;
                }
                continue;
            }
            if skip > 0 {
                continue;
            }
            match (name.as_str(), closing) {
                ("h1" | "h2" | "h3" | "h4" | "h5" | "h6", false) => {
                    block(&mut out);
                    out.push_str(&"#".repeat((name.as_bytes()[1] - b'0') as usize));
                    out.push(' ');
                }
                ("h1" | "h2" | "h3" | "h4" | "h5" | "h6" | "p" | "div" | "table", true) => block(&mut out),
                ("p" | "div" | "table", false) => block(&mut out),
                ("tr", true) => line(&mut out),
                ("td" | "th", true) => out.push_str(" | "),
                ("br", _) => out.push_str("  \n"),
                ("hr", _) => {
                    block(&mut out);
                    out.push_str("---\n\n");
                }
                ("b" | "strong", _) => out.push_str("**"),
                ("i" | "em", _) => out.push('*'),
                ("s" | "del" | "strike", _) => out.push_str("~~"),
                ("code", _) if !pre => out.push('`'),
                ("pre", false) => {
                    block(&mut out);
                    out.push_str("```\n");
                    pre = true;
                }
                ("pre", true) => {
                    line(&mut out);
                    out.push_str("```\n\n");
                    pre = false;
                }
                ("blockquote", false) => {
                    block(&mut out);
                    out.push_str("> ");
                }
                ("blockquote", true) => block(&mut out),
                ("ul" | "ol", false) => {
                    if lists.is_empty() {
                        block(&mut out);
                    } else {
                        line(&mut out);
                    }
                    lists.push((name == "ol", 0));
                }
                ("ul" | "ol", true) => {
                    lists.pop();
                    if lists.is_empty() {
                        block(&mut out);
                    }
                }
                ("li", false) => {
                    line(&mut out);
                    let depth = lists.len().saturating_sub(1);
                    out.push_str(&"  ".repeat(depth));
                    match lists.last_mut() {
                        Some((true, n)) => {
                            *n += 1;
                            out.push_str(&format!("{n}. "));
                        }
                        _ => out.push_str("- "),
                    }
                }
                ("li", true) => line(&mut out),
                ("a", false) => {
                    links.push(attr(tag, "href").unwrap_or_default());
                    out.push('[');
                }
                ("a", true) => {
                    let href = links.pop().unwrap_or_default();
                    out.push_str(&format!("]({href})"));
                }
                ("img", _) => {
                    let alt = attr(tag, "alt").unwrap_or_default();
                    if let Some(src) = attr(tag, "src").filter(|s| !s.starts_with("data:")) {
                        out.push_str(&format!("![{alt}]({src})"));
                    }
                }
                _ => {}
            }
            continue;
        }
        let next = rest.find('<').unwrap_or(rest.len());
        let text = unescape(&rest[..next]);
        rest = &rest[next..];
        if skip > 0 {
            continue;
        }
        if pre {
            out.push_str(&text);
        } else {
            // HTML'de satır sonu ve boşluk dizileri tek boşluktur.
            let mut last_space = out.ends_with([' ', '\n']) || out.is_empty();
            for c in text.chars() {
                if c.is_whitespace() {
                    if !last_space {
                        out.push(' ');
                    }
                    last_space = true;
                } else {
                    out.push(c);
                    last_space = false;
                }
            }
        }
    }
    let cleaned: Vec<&str> = out.lines().map(str::trim_end).collect();
    let mut result = String::new();
    let mut blank = 0;
    for l in cleaned {
        let l = l.strip_suffix(" |").unwrap_or(l);
        if l.trim().is_empty() {
            blank += 1;
            continue;
        }
        if !result.is_empty() {
            result.push_str(if blank > 0 { "\n\n" } else { "\n" });
        }
        blank = 0;
        result.push_str(l);
    }
    result
}

/// Paragraf sonu: bir boş satır.
fn block(out: &mut String) {
    let t = out.trim_end_matches([' ']).len();
    out.truncate(t);
    if out.is_empty() {
        return;
    }
    while !out.ends_with("\n\n") {
        out.push('\n');
    }
}

fn line(out: &mut String) {
    let t = out.trim_end_matches([' ']).len();
    out.truncate(t);
    if !out.is_empty() && !out.ends_with('\n') {
        out.push('\n');
    }
}

fn attr(tag: &str, name: &str) -> Option<String> {
    let lower = tag.to_ascii_lowercase();
    let at = lower.find(&format!("{name}="))? + name.len() + 1;
    let rest = &tag[at..];
    let value = match rest.chars().next()? {
        q @ ('"' | '\'') => rest[1..].split(q).next()?,
        _ => rest.split([' ', '>']).next()?,
    };
    Some(unescape(value))
}

fn unescape(text: &str) -> String {
    if !text.contains('&') {
        return text.to_string();
    }
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(i) = rest.find('&') {
        out.push_str(&rest[..i]);
        rest = &rest[i..];
        let end = rest.find(';').filter(|&e| e <= 10);
        let decoded = end.and_then(|e| {
            let name = &rest[1..e];
            let c = match name {
                "amp" => '&',
                "lt" => '<',
                "gt" => '>',
                "quot" => '"',
                "apos" => '\'',
                "nbsp" => ' ',
                _ if name.starts_with("#x") || name.starts_with("#X") => char::from_u32(u32::from_str_radix(&name[2..], 16).ok()?)?,
                _ if name.starts_with('#') => char::from_u32(name[1..].parse().ok()?)?,
                _ => return None,
            };
            Some((c, e))
        });
        match decoded {
            Some((c, e)) => {
                out.push(c);
                rest = &rest[e + 1..];
            }
            None => {
                out.push('&');
                rest = &rest[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_round_trip() {
        for s in ["", "a", "ab", "abc", "Merhaba dünya!", "çğış"] {
            let e = base64_encode(s.as_bytes());
            if !s.is_empty() {
                assert_eq!(base64_decode(&e).as_deref(), Some(s), "{s}");
            }
        }
        assert_eq!(base64_encode(b"Man"), "TWFu");
        assert_eq!(base64_encode(b"Ma"), "TWE=");
        assert_eq!(base64_decode("aGVsbG8gd29ybGQ").as_deref(), Some("hello world"));
        assert_eq!(base64_decode("not base64!"), None);
        assert_eq!(base64_decode("/w=="), None, "not UTF-8");
    }

    #[test]
    fn url_coding() {
        assert_eq!(url_encode("a b&c=ç"), "a%20b%26c%3D%C3%A7");
        assert_eq!(url_decode("a%20b+c%C3%A7").as_deref(), Some("a b cç"));
        assert_eq!(url_decode("plain"), None);
        assert_eq!(url_decode("bad%zz"), None);
    }

    #[test]
    fn cases() {
        assert_eq!(camel_case("Hello world-foo_bar"), "helloWorldFooBar");
        assert_eq!(snake_case("parseHTMLText v2"), "parse_html_text_v2");
        assert_eq!(kebab_case("userId\nMyClass"), "user-id\nmy-class");
    }

    #[test]
    fn sha256_of_abc() {
        assert_eq!(sha256_hex("abc"), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
    }

    #[test]
    fn calculations() {
        assert_eq!(calculate("12*3+4").as_deref(), Some("40"));
        assert_eq!(calculate("(1+2)*3 =").as_deref(), Some("9"));
        assert_eq!(calculate("2^3^2").as_deref(), Some("512"));
        assert_eq!(calculate("10 / 4").as_deref(), Some("2.5"));
        assert_eq!(calculate("1,5 x 2").as_deref(), Some("3"));
        assert_eq!(calculate("200*15%").as_deref(), Some("30"));
        assert_eq!(calculate("-3+1").as_deref(), Some("-2"));
        assert_eq!(calculate("0.1+0.2").as_deref(), Some("0.3"));
        assert_eq!(calculate("1/0"), None);
        assert_eq!(calculate("42"), None);
        assert_eq!(calculate("hello - world"), None);
    }

    #[test]
    fn html_becomes_markdown() {
        let html = "Version:0.9\r\nStartHTML:1\r\n<html><body><!--StartFragment--><h2>Title</h2><p>Some <b>bold</b> and <a href=\"https://x.org/?a=1&amp;b=2\">a link</a>.</p><ul><li>one</li><li>two<ol><li>sub</li></ol></li></ul><p>a&nbsp;b &lt;c&gt;</p><!--EndFragment--></body></html>";
        assert_eq!(
            html_to_markdown(html),
            "## Title\n\nSome **bold** and [a link](https://x.org/?a=1&b=2).\n\n- one\n- two\n  1. sub\n\na b <c>"
        );
        assert_eq!(html_to_markdown("<pre>let x = 1;\n  y</pre>"), "```\nlet x = 1;\n  y\n```");
    }
}
