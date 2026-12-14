//! "Copy as": bir metin kopyasını dönüştürüp kopyalamak (büyük harf, tek satır, JSON…).
//!
//! Hepsi saf işlev; sonuç yalnızca panoya gider, geçmişteki kopya değişmez.

/// Uygulanabilecek dönüşümler. Arayüz adları camelCase gönderir.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Deserialize, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Transform {
    Upper,
    Lower,
    /// Her sözcüğün ilk harfi büyük, kalanı küçük.
    Title,
    /// Satır başı/sonu boşluklar silinir, aradaki boşluk dizileri teke iner,
    /// baştaki ve sondaki boş satırlar gider.
    Trim,
    /// Bütün satırlar tek satırda, aralarında bir boşlukla.
    OneLine,
    /// Satırlar alfabetik (büyük/küçük harf ayırmadan, eşitlerde ilk sıra korunur).
    SortLines,
    /// Tekrar eden satırların ilki kalır, sıra korunur.
    UniqueLines,
    /// Geçerli JSON girintili yazılır; anahtarların sırası değişmez.
    JsonPretty,
    /// Geçerli JSON boşluksuz yazılır; anahtarların sırası değişmez.
    JsonCompact,
}

/// Dönüşüm yapılamadı: metin geçerli JSON değil.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NotJson;

impl std::fmt::Display for NotJson {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("not valid JSON")
    }
}

/// `turkish`: arayüz dili Türkçe ya da Azerice; i/İ ve ı/I çiftleri o dilin kuralıyla
/// çevrilir ("istanbul" → "İSTANBUL", "IRMAK" → "ırmak").
pub fn apply(t: Transform, text: &str, turkish: bool) -> Result<String, NotJson> {
    Ok(match t {
        Transform::Upper => text.chars().map(|c| upper(c, turkish)).collect(),
        Transform::Lower => text.chars().map(|c| lower(c, turkish)).collect(),
        Transform::Title => title(text, turkish),
        Transform::Trim => trim(text),
        Transform::OneLine => text.lines().map(str::trim).filter(|l| !l.is_empty()).collect::<Vec<_>>().join(" "),
        Transform::SortLines => {
            let mut lines: Vec<&str> = text.lines().collect();
            lines.sort_by_cached_key(|l| l.to_lowercase());
            lines.join("\n")
        }
        Transform::UniqueLines => {
            let mut seen = std::collections::HashSet::new();
            text.lines().filter(|l| seen.insert(*l)).collect::<Vec<_>>().join("\n")
        }
        Transform::JsonPretty => json(text, true)?,
        Transform::JsonCompact => json(text, false)?,
    })
}

/// İki kopyanın birleşimi: ilki, alt satırda ikincisi. İlkin sonundaki boş satırlar
/// atılır ki arada tek satır sonu kalsın.
pub fn join(first: &str, second: &str) -> String {
    let first = first.trim_end_matches(['\r', '\n']);
    if first.is_empty() {
        return second.to_string();
    }
    format!("{first}\n{second}")
}

fn upper(c: char, turkish: bool) -> String {
    match c {
        'i' if turkish => "İ".into(),
        'ı' => "I".into(),
        c => c.to_uppercase().collect(),
    }
}

fn lower(c: char, turkish: bool) -> String {
    match c {
        'I' if turkish => "ı".into(),
        // Standart küçültme "İ"yi "i̇" (i + nokta) yapar; tek "i" yeterli.
        'İ' => "i".into(),
        c => c.to_lowercase().collect(),
    }
}

fn title(text: &str, turkish: bool) -> String {
    let mut out = String::with_capacity(text.len());
    let mut start = true;
    for c in text.chars() {
        if c.is_alphanumeric() {
            out.push_str(&if start { upper(c, turkish) } else { lower(c, turkish) });
            start = false;
        } else {
            out.push(c);
            // Kesme işareti sözcüğü bölmez: "don't" → "Don't".
            start = !matches!(c, '\'' | '’');
        }
    }
    out
}

fn trim(text: &str) -> String {
    let lines: Vec<String> = text
        .lines()
        .map(|l| l.split([' ', '\t']).filter(|w| !w.is_empty()).collect::<Vec<_>>().join(" "))
        .collect();
    let first = lines.iter().position(|l| !l.is_empty());
    let last = lines.iter().rposition(|l| !l.is_empty());
    match (first, last) {
        (Some(a), Some(b)) => lines[a..=b].join("\n"),
        _ => String::new(),
    }
}

/// İç içe en fazla bu kadar nesne/dizi (serde_json'un `Value` sınırıyla aynı).
/// `IgnoredAny` derinliğe bakmaz; girinti derinlikle büyüdüğü için sınırsız
/// derinlik karesel bellek isterdi (200 000 `[` gigabaytlar tutar).
const MAX_DEPTH: usize = 128;

/// JSON'u doğrular, sonra karakter karakter yeniden yazar: `serde_json` nesne
/// anahtarlarını sıralardı, burada sıra olduğu gibi kalır.
fn json(text: &str, pretty: bool) -> Result<String, NotJson> {
    serde_json::from_str::<serde::de::IgnoredAny>(text).map_err(|_| NotJson)?;
    let mut out = String::with_capacity(text.len() + text.len() / 4);
    let mut depth = 0usize;
    let mut in_string = false;
    let mut escaped = false;
    let mut chars = text.trim().chars().peekable();
    let newline = |out: &mut String, depth: usize| {
        out.push('\n');
        out.push_str(&"  ".repeat(depth));
    };
    while let Some(c) = chars.next() {
        if in_string {
            out.push(c);
            if escaped {
                escaped = false;
            } else if c == '\\' {
                escaped = true;
            } else if c == '"' {
                in_string = false;
            }
            continue;
        }
        match c {
            '"' => {
                in_string = true;
                out.push(c);
            }
            c if c.is_whitespace() => {}
            '{' | '[' => {
                out.push(c);
                // Boş nesne ve dizi tek parça kalır: {} ve [].
                while chars.peek().is_some_and(|n| n.is_whitespace()) {
                    chars.next();
                }
                if matches!(chars.peek(), Some('}' | ']')) {
                    out.push(chars.next().unwrap_or_default());
                } else {
                    depth += 1;
                    if depth > MAX_DEPTH {
                        return Err(NotJson);
                    }
                    if pretty {
                        newline(&mut out, depth);
                    }
                }
            }
            '}' | ']' => {
                depth = depth.saturating_sub(1);
                if pretty {
                    newline(&mut out, depth);
                }
                out.push(c);
            }
            ',' => {
                out.push(c);
                if pretty {
                    newline(&mut out, depth);
                }
            }
            ':' => out.push_str(if pretty { ": " } else { ":" }),
            c => out.push(c),
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(t: Transform, s: &str) -> String {
        apply(t, s, false).unwrap()
    }

    #[test]
    fn case_changes() {
        assert_eq!(run(Transform::Upper, "Merhaba dünya"), "MERHABA DÜNYA");
        assert_eq!(run(Transform::Lower, "ÇAĞ Rust"), "çağ rust");
        assert_eq!(run(Transform::Title, "hELLO wORLD, don't-stop 2nd"), "Hello World, Don't-Stop 2nd");
    }

    #[test]
    fn turkish_dotted_and_dotless_i() {
        let tr = |t, s| apply(t, s, true).unwrap();
        assert_eq!(tr(Transform::Upper, "istanbul ılık"), "İSTANBUL ILIK");
        assert_eq!(tr(Transform::Lower, "IRMAK İZMİR"), "ırmak izmir");
        assert_eq!(tr(Transform::Title, "iSTANBUL ıSPARTA"), "İstanbul Isparta");
        // Başka dillerde "i" "I" olur; "İ" yine tek "i"ye iner.
        assert_eq!(run(Transform::Upper, "itinerary"), "ITINERARY");
        assert_eq!(run(Transform::Lower, "İSTANBUL"), "istanbul");
    }

    #[test]
    fn trim_collapses_spaces_and_outer_blank_lines() {
        assert_eq!(run(Transform::Trim, "\n\n  a   b\t\tc  \n\n  d \n\n"), "a b c\n\nd");
        assert_eq!(run(Transform::Trim, " \n \t "), "");
    }

    #[test]
    fn one_line_joins_non_empty_lines() {
        assert_eq!(run(Transform::OneLine, "  first\r\n\nsecond  \n third"), "first second third");
    }

    #[test]
    fn sort_and_unique_lines() {
        assert_eq!(run(Transform::SortLines, "banana\nApple\ncherry\napple"), "Apple\napple\nbanana\ncherry");
        assert_eq!(run(Transform::UniqueLines, "a\nb\na\nc\nb"), "a\nb\nc");
    }

    #[test]
    fn json_keeps_key_order_and_strings() {
        let src = r#"{"z":1,"a":[1, 2,{}],"s":"x, {y}: \"q\"","e":[]}"#;
        assert_eq!(
            run(Transform::JsonPretty, src),
            "{\n  \"z\": 1,\n  \"a\": [\n    1,\n    2,\n    {}\n  ],\n  \"s\": \"x, {y}: \\\"q\\\"\",\n  \"e\": []\n}"
        );
        let pretty = run(Transform::JsonPretty, src);
        assert_eq!(run(Transform::JsonCompact, &pretty), r#"{"z":1,"a":[1,2,{}],"s":"x, {y}: \"q\"","e":[]}"#);
        // Biçimlendirilmiş JSON yine geçerli ve aynı değer.
        let a: serde_json::Value = serde_json::from_str(src).unwrap();
        let b: serde_json::Value = serde_json::from_str(&pretty).unwrap();
        assert_eq!(a, b);
    }

    #[test]
    fn very_deep_json_is_refused_without_crashing() {
        let nest = |n: usize| format!("{}{}", "[1,".repeat(n), "]".repeat(n)).replace(",]", "]");
        assert_eq!(apply(Transform::JsonPretty, &nest(200_000), false), Err(NotJson));
        assert_eq!(apply(Transform::JsonCompact, &nest(129), false), Err(NotJson));
        assert!(apply(Transform::JsonPretty, &nest(128), false).is_ok());
    }

    #[test]
    fn invalid_json_is_refused() {
        assert_eq!(apply(Transform::JsonPretty, "{a: 1}", false), Err(NotJson));
        assert_eq!(apply(Transform::JsonCompact, "", false), Err(NotJson));
    }

    #[test]
    fn join_puts_one_line_break_between() {
        assert_eq!(join("a\r\n\n", "b"), "a\nb");
        assert_eq!(join("a", "b\n"), "a\nb\n");
        assert_eq!(join("", "b"), "b");
    }

    #[test]
    fn names_from_the_interface() {
        let t: Transform = serde_json::from_str("\"jsonPretty\"").unwrap();
        assert_eq!(t, Transform::JsonPretty);
        let t: Transform = serde_json::from_str("\"oneLine\"").unwrap();
        assert_eq!(t, Transform::OneLine);
    }
}
