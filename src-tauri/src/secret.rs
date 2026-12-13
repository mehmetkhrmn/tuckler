//! Gizlilik Katman 2: elle kopyalanan parola ve anahtarların algılanması.
//!
//! Kurallar tasarım dokümanındaki "Layer 2: Secret detector" tablosundan gelir:
//! bilinen anahtar biçimleri hemen gizli sayılır; diğerleri puanlanır.
//! Kart ve kimlik numaraları ayara bağlıdır. Hepsi yereldir; içerik hiçbir
//! yere yazılmaz ve günlüğe düşmez.

use serde::{Deserialize, Serialize};

use crate::category::{self, Category};

/// Algılayıcının duyarlılığı (ayarlardan).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Sensitivity {
    Off,
    Low,
    #[default]
    Normal,
    High,
}

impl Sensitivity {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::Low => "low",
            Self::Normal => "normal",
            Self::High => "high",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        [Self::Off, Self::Low, Self::Normal, Self::High].into_iter().find(|v| v.as_str() == s)
    }

    /// Parola puanının eşiği; `None` puanlamayı kapatır.
    fn threshold(self) -> Option<u32> {
        match self {
            Self::Off => None,
            Self::Low => Some(3),
            Self::Normal => Some(2),
            Self::High => Some(1),
        }
    }
}

/// Neden gizli sayıldı; bildirimde gösterilir.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SecretKind {
    /// Bilinen bir servis anahtarı ya da JWT.
    Key,
    PrivateKey,
    /// Puanı eşiği geçen parola benzeri metin.
    Password,
    CardNumber,
    /// Ulusal kimlik numarası (TC kimlik, SSN, UK NINO).
    IdNumber,
}

impl SecretKind {
    pub fn label(self) -> &'static str {
        match self {
            Self::Key => "Key",
            Self::PrivateKey => "Private key",
            Self::Password => "Password",
            Self::CardNumber => "Card number",
            Self::IdNumber => "ID number",
        }
    }
}

/// Metin gizli mi? `personal`: kart ve kimlik numaraları da sayılsın mı.
pub fn detect(text: &str, sensitivity: Sensitivity, personal: bool) -> Option<SecretKind> {
    if sensitivity == Sensitivity::Off {
        return None;
    }
    if text.contains("-----BEGIN") && text.contains("PRIVATE KEY-----") {
        return Some(SecretKind::PrivateKey);
    }
    let t = text.trim();
    if t.is_empty() {
        return None;
    }
    if !t.contains(['\n', '\r']) {
        if is_known_key(t) {
            return Some(SecretKind::Key);
        }
        if personal {
            if is_card_number(t) {
                return Some(SecretKind::CardNumber);
            }
            if is_tc_kimlik(t) || is_ssn(t) || is_uk_nino(t) {
                return Some(SecretKind::IdNumber);
            }
        }
    }
    // "şifre: …", "password=…", "api key: …" gibi etiketli değerler, metnin her yerinde.
    if let Some(kind) = labeled_secret(t) {
        return Some(kind);
    }
    let threshold = sensitivity.threshold()?;
    if password_score(t) >= threshold {
        return Some(SecretKind::Password);
    }
    // Kısa, birkaç parçalı metin: ör. "mehmet Xk9#mP2$vL7q" ya da iki satır
    // (kullanıcı adı + şifre). Parçalardan biri anahtar ya da şifre gibiyse gizlidir.
    let parts: Vec<&str> = t.split_whitespace().collect();
    if (2..=MAX_PARTS).contains(&parts.len()) && t.chars().count() <= MAX_SHORT_LEN {
        if parts.iter().any(|p| is_known_key(p)) {
            return Some(SecretKind::Key);
        }
        if parts.iter().any(|p| password_score(p) >= threshold) {
            return Some(SecretKind::Password);
        }
    }
    None
}

/// Birlikte kopyalanan kullanıcı adı + şifre gibi kısa metinlerde en çok bu kadar parça.
const MAX_PARTS: usize = 4;
const MAX_SHORT_LEN: usize = 160;

/// Etiketin hemen ardından ":" ya da "=" ile gelen değer (en az 4 karakter).
fn labeled_secret(t: &str) -> Option<SecretKind> {
    use std::sync::OnceLock;
    static RE: OnceLock<regex::Regex> = OnceLock::new();
    let re = RE.get_or_init(|| {
        regex::Regex::new(
            r#"(?im)(?:^|[\s,;{("'])(password|passwd|pwd|pass|passcode|parola|şifre|sifre|pin|secret|token|api[ _-]?key|access[ _-]?key)["']?\s*[:=]\s*["']?(\S{4,})"#,
        )
        .expect("valid regex")
    });
    let caps = re.captures(t)?;
    let label = caps.get(1)?.as_str().to_lowercase();
    let key = label.contains("key") || label == "token" || label == "secret";
    Some(if key { SecretKind::Key } else { SecretKind::Password })
}

/// `sk-…`, `ghp_…`, `AKIA…`, `xox…`, JWT.
fn is_known_key(t: &str) -> bool {
    let body_ok = |rest: &str, min: usize| {
        rest.len() >= min && rest.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
    };
    if let Some(rest) = t.strip_prefix("sk-") {
        return body_ok(rest, 20);
    }
    for prefix in ["ghp_", "gho_", "ghu_", "ghs_", "ghr_", "github_pat_"] {
        if let Some(rest) = t.strip_prefix(prefix) {
            return body_ok(rest, 20);
        }
    }
    if let Some(rest) = t.strip_prefix("AKIA") {
        return rest.len() == 16 && rest.chars().all(|c| c.is_ascii_uppercase() || c.is_ascii_digit());
    }
    for prefix in ["xoxb-", "xoxa-", "xoxp-", "xoxr-", "xoxs-"] {
        if let Some(rest) = t.strip_prefix(prefix) {
            return body_ok(rest, 10);
        }
    }
    is_jwt(t)
}

fn is_jwt(t: &str) -> bool {
    let parts: Vec<&str> = t.split('.').collect();
    parts.len() == 3
        && parts[0].starts_with("eyJ")
        && parts[..2].iter().all(|p| p.len() >= 10)
        && parts
            .iter()
            .all(|p| p.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-'))
}

fn digits_of(t: &str, separators: &[char]) -> Option<Vec<u32>> {
    let mut out = Vec::new();
    for c in t.chars() {
        if let Some(d) = c.to_digit(10) {
            out.push(d);
        } else if !separators.contains(&c) {
            return None;
        }
    }
    Some(out)
}

/// 13–19 haneli, Luhn denetimini geçen numara (boşluk ve tire serbest).
fn is_card_number(t: &str) -> bool {
    let Some(d) = digits_of(t, &[' ', '-']) else { return false };
    if !(13..=19).contains(&d.len()) || d.iter().all(|&x| x == d[0]) {
        return false;
    }
    let sum: u32 = d
        .iter()
        .rev()
        .enumerate()
        .map(|(i, &x)| if i % 2 == 1 { if x * 2 > 9 { x * 2 - 9 } else { x * 2 } } else { x })
        .sum();
    sum.is_multiple_of(10)
}

/// TC kimlik: 11 hane, ilki 0 değil, 10. ve 11. haneler denetim hanesi.
fn is_tc_kimlik(t: &str) -> bool {
    if t.len() != 11 || !t.bytes().all(|b| b.is_ascii_digit()) {
        return false;
    }
    let d: Vec<u32> = t.bytes().map(|b| (b - b'0') as u32).collect();
    if d[0] == 0 {
        return false;
    }
    let odd = d[0] + d[2] + d[4] + d[6] + d[8];
    let even = d[1] + d[3] + d[5] + d[7];
    let tenth = (odd * 7 + 10 * 10 - even) % 10;
    let eleventh = d[..10].iter().sum::<u32>() % 10;
    d[9] == tenth && d[10] == eleventh
}

/// ABD SSN, tireli biçimde: AAA-GG-SSSS (000, 666 ve 9xx alanları geçersiz).
fn is_ssn(t: &str) -> bool {
    let parts: Vec<&str> = t.split('-').collect();
    if parts.len() != 3
        || [3, 2, 4] != [parts[0].len(), parts[1].len(), parts[2].len()]
        || !parts.iter().all(|p| p.bytes().all(|b| b.is_ascii_digit()))
    {
        return false;
    }
    let area: u32 = parts[0].parse().unwrap_or(0);
    area != 0 && area != 666 && area < 900 && parts[1] != "00" && parts[2] != "0000"
}

/// Birleşik Krallık National Insurance numarası: AB 12 34 56 C.
fn is_uk_nino(t: &str) -> bool {
    let s: String = t.chars().filter(|c| *c != ' ').collect::<String>().to_ascii_uppercase();
    let b = s.as_bytes();
    b.len() == 9
        && b[..2].iter().all(|c| c.is_ascii_uppercase() && !b"DFIQUV".contains(c))
        && b[1] != b'O'
        && b[2..8].iter().all(u8::is_ascii_digit)
        && (b'A'..=b'D').contains(&b[8])
}

fn entropy(t: &str) -> f64 {
    let mut counts = std::collections::HashMap::new();
    let n = t.chars().count() as f64;
    for c in t.chars() {
        *counts.entry(c).or_insert(0usize) += 1;
    }
    counts.values().map(|&k| -(k as f64 / n) * (k as f64 / n).log2()).sum()
}

/// Parola benzerliği puanı. Ön koşul: 8–64 karakter, boşluksuz. İstisnalar:
/// adres, e-posta, yol, renk, sayı ve benzeri tanınan biçimler, yalnız harf.
fn password_score(t: &str) -> u32 {
    let n = t.chars().count();
    if !(8..=64).contains(&n) || t.chars().any(char::is_whitespace) {
        return 0;
    }
    if category::classify(t, |_| true).is_some_and(|c| c != Category::Json) || t.chars().all(char::is_alphabetic) {
        return 0;
    }
    let classes = [
        t.chars().any(|c| c.is_lowercase()),
        t.chars().any(|c| c.is_uppercase()),
        t.chars().any(|c| c.is_ascii_digit()),
        t.chars().any(|c| !c.is_alphanumeric()),
    ]
    .iter()
    .filter(|&&x| x)
    .count();
    let mut score = 0;
    if classes >= 3 {
        score += 1;
    }
    if classes == 4 {
        score += 1;
    }
    if entropy(t) > 3.5 {
        score += 1;
    }
    score
}

#[cfg(test)]
mod tests {
    use super::*;

    const N: Sensitivity = Sensitivity::Normal;

    #[test]
    fn known_keys_are_secret_right_away() {
        assert_eq!(detect("sk-abcdefghijklmnopqrstuvwxyz123456", N, false), Some(SecretKind::Key));
        assert_eq!(detect("ghp_16C7e42F292c6912E7710c838347Ae178B4a", N, false), Some(SecretKind::Key));
        assert_eq!(detect("AKIAIOSFODNN7EXAMPLE", N, false), Some(SecretKind::Key));
        assert_eq!(detect("xoxb-123456789012-abcdefghij", N, false), Some(SecretKind::Key));
        assert_eq!(
            detect("eyJhbGciOiJIUzI1NiJ9.eyJzdWIiOiIxMjM0In0.dozjgNryP4J3jVmNHl0w5N_XgL0n3I9PlFUP0THsR8U", N, false),
            Some(SecretKind::Key)
        );
        assert_eq!(
            detect("-----BEGIN OPENSSH PRIVATE KEY-----\nabc\n-----END OPENSSH PRIVATE KEY-----", N, false),
            Some(SecretKind::PrivateKey)
        );
        assert_eq!(detect("sk-short", N, false), None);
    }

    #[test]
    fn passwords_score_by_variety_and_randomness() {
        assert_eq!(detect("Xk9#mP2$vL7q", N, false), Some(SecretKind::Password));
        assert_eq!(detect("hunter2hunter2", N, false), None, "two classes, low entropy");
        assert_eq!(detect("correcthorse", N, false), None, "letters only");
        assert_eq!(detect("Hello123", Sensitivity::High, false), Some(SecretKind::Password));
        assert_eq!(detect("Hello123", N, false), None);
        assert_eq!(detect("Xk9#mP2$vL7q", Sensitivity::Off, true), None);
        assert_eq!(detect("Xk9#mP2$", Sensitivity::Low, false), None, "8 chars cannot pass 3.5 bits");
    }

    #[test]
    fn exemptions_are_not_secret() {
        for s in [
            "https://example.com/a?b=C1#x",
            "info@tuckler.app",
            "#a1B2c3",
            "1.234,56",
            "2026-12-11",
            "hello world Xk9#",
            "short1!",
            // Uzun metnin içindeki şifreye benzer kelime: metin gizli sayılmaz.
            "line one of a note\nline two of it\nXk9#mP2$vL7q",
        ] {
            assert_eq!(detect(s, Sensitivity::High, false), None, "{s}");
        }
    }

    #[test]
    fn card_and_id_numbers_follow_the_setting() {
        assert_eq!(detect("4111 1111 1111 1111", N, true), Some(SecretKind::CardNumber));
        assert_eq!(detect("5500-0000-0000-0004", N, true), Some(SecretKind::CardNumber));
        assert_eq!(detect("4111 1111 1111 1112", N, true), None, "fails Luhn");
        assert_eq!(detect("4111 1111 1111 1111", N, false), None, "setting off");
        assert_eq!(detect("10000000146", N, true), Some(SecretKind::IdNumber), "valid TC kimlik");
        assert_eq!(detect("10000000147", N, true), None);
        assert_eq!(detect("123-45-6789", N, true), Some(SecretKind::IdNumber));
        assert_eq!(detect("666-45-6789", N, true), None);
        assert_eq!(detect("AB 12 34 56 C", N, true), Some(SecretKind::IdNumber));
        assert_eq!(detect("QQ123456C", N, true), None);
    }

    #[test]
    fn user_name_and_password_copied_together() {
        assert_eq!(detect("mehmet Xk9#mP2$vL7q", N, false), Some(SecretKind::Password));
        assert_eq!(detect("mehmet\nXk9#mP2$vL7q", N, false), Some(SecretKind::Password));
        assert_eq!(detect("user: mehmet\nşifre: Xk9#mP2$vL7q", N, false), Some(SecretKind::Password));
        assert_eq!(detect("Kullanıcı adı: mehmet Şifre: kedi1234", N, false), Some(SecretKind::Password));
        assert_eq!(detect("password=hunter22", N, false), Some(SecretKind::Password));
        assert_eq!(detect("API_KEY: abcd1234efgh", N, false), Some(SecretKind::Key));
        assert_eq!(detect("login ghp_16C7e42F292c6912E7710c838347Ae178B4a", N, false), Some(SecretKind::Key));
    }

    #[test]
    fn ordinary_short_text_and_prose_are_not_secret() {
        assert_eq!(detect("merhaba dünya", N, false), None);
        assert_eq!(detect("toplantı yarın saat 10:30", N, false), None);
        assert_eq!(detect("the password is too weak, pick another one", N, false), None);
        assert_eq!(detect("https://tuckler.app info@tuckler.app", N, false), None);
        assert_eq!(detect("şifremi unuttum", N, false), None);
    }
}
