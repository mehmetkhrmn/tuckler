//! Kendiliğinden "related" bağlarının saf parçaları (13 Ara 2026 kararı).
//!
//! Bağ türleri: hassas (eski kural), elle, aynı sekme, yapıştır → kopyala, ortak
//! değer (numara, e-posta, IBAN, telefon), anlamca benzer, görselden. Burada yalnızca
//! hesaplar var: pencere anahtarı, ortak değerlerin özetleri, anlam vektörünün
//! sıkıştırılması ve yapıştırma olayının hatırlanması. Bağları storage/links.rs kurar.
//!
//! Gizlilik: pencere başlığı ve ortak değerler hiçbir yerde açık saklanmaz; yalnızca
//! 64 bitlik özetleri (şifreli veritabanında) tutulur.

use std::sync::Mutex;
use std::sync::atomic::{AtomicI64, Ordering};
use std::time::{Duration, Instant};

/// Bir bağın türü. Veritabanında `as_str` biçiminde durur.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum LinkKind {
    Manual,
    Sensitive,
    Tab,
    Paste,
    Shared,
    Similar,
    Image,
    /// Kullanıcının çözdüğü kendiliğinden bağ: satır kalır ki bağ yeniden kurulmasın.
    Removed,
}

impl LinkKind {
    /// Ayarlarda kapatılabilen, kendiliğinden kurulan türler.
    pub const AUTO: [LinkKind; 6] =
        [LinkKind::Sensitive, LinkKind::Tab, LinkKind::Paste, LinkKind::Shared, LinkKind::Similar, LinkKind::Image];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Manual => "manual",
            Self::Sensitive => "sensitive",
            Self::Tab => "tab",
            Self::Paste => "paste",
            Self::Shared => "shared",
            Self::Similar => "similar",
            Self::Image => "image",
            Self::Removed => "removed",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        [
            Self::Manual,
            Self::Sensitive,
            Self::Tab,
            Self::Paste,
            Self::Shared,
            Self::Similar,
            Self::Image,
            Self::Removed,
        ]
        .into_iter()
        .find(|k| k.as_str() == s)
    }
}

/// Aynı sekme zincirinin en uzun süresi.
pub const TAB_RUN_MS: u64 = 30 * 60 * 1000;
/// Zincirde bir kopyanın bağlandığı en çok önceki kopya.
pub const TAB_RUN_MAX: usize = 20;
/// Yapıştırmadan sonra aynı pencerede yapılan kopyanın bağlanabileceği en uzun süre.
pub const PASTE_WINDOW: Duration = Duration::from_secs(10 * 60);
/// Bu kadar çok kopyada geçen bir değer (ör. kendi e-postan) bağ kurmaz.
pub const SHARED_MAX_ITEMS: usize = 20;
/// Anlamca benzer sayılmak için en düşük kosinüs benzerliği. Ölçüm (13 Ara 2026,
/// elle yazılmış 649 cümle): aynı metnin yeniden yazılışı 0,94–0,99; aynı konudaki
/// farklı cümleler 0,75'i neredeyse hiç geçmez; 0,85'te 210 bin çiftte yanlış bağ yok.
/// Yani bu bağ "aynı şeyin düzenlenmiş hali"ni bulur, konu benzerliğini değil.
pub const SIMILAR_MIN: f32 = 0.85;
/// Benzerlik için en az sözcük sayısı; kısa metinlerin vektörü güvenilmez.
pub const SIMILAR_MIN_WORDS: usize = 5;
/// Bir kopyanın kurabileceği en çok benzerlik bağı.
pub const SIMILAR_MAX_LINKS: usize = 3;
/// Benzerlik için karşılaştırılan en yeni kopya sayısı.
pub const SIMILAR_SCAN: usize = 3000;
/// Görselden bağ: metin en az bu kadar karakter olmalı (kısa metin her görselde geçer).
pub const IMAGE_MIN_CHARS: usize = 12;
/// Görselden bağ: metinden önceki en çok bu süre içinde kaydedilen görsellere bakılır.
pub const IMAGE_WINDOW_MS: u64 = 24 * 60 * 60 * 1000;

/// 64 bitlik FNV-1a; SQLite tamsayısına sığsın diye `i64`.
fn fnv(parts: &[&str]) -> i64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for (i, part) in parts.iter().enumerate() {
        if i > 0 {
            h ^= 0xff;
            h = h.wrapping_mul(0x0000_0100_0000_01b3);
        }
        for b in part.bytes() {
            h ^= u64::from(b);
            h = h.wrapping_mul(0x0000_0100_0000_01b3);
        }
    }
    h as i64
}

/// Pencere başlığından değişken işaretleri atar: okunmamış sayısı "(3) ",
/// kaydedilmemiş işaretleri "●", "*". Böylece sekme aynı kaldıkça anahtar da aynı kalır.
pub fn normalize_title(title: &str) -> String {
    let mut t = title.trim();
    loop {
        let before = t;
        t = t.trim_start_matches(['●', '•', '*', '○']).trim_start();
        if let Some(rest) = t.strip_prefix('(')
            && let Some(end) = rest.find(')')
            && end > 0
            && rest[..end].chars().all(|c| c.is_ascii_digit() || c == '+')
        {
            t = rest[end + 1..].trim_start();
        }
        t = t.trim_end_matches(['●', '•', '*']).trim_end();
        if t == before {
            break;
        }
    }
    t.split_whitespace().collect::<Vec<_>>().join(" ").to_lowercase()
}

/// Kopyanın yapıldığı sekme ya da pencerenin anahtarı: uygulama + başlık.
/// Başlıksız pencerede anahtar yok (zincir kurulmaz).
pub fn context_key(app: &str, title: &str) -> Option<i64> {
    let title = normalize_title(title);
    if title.is_empty() {
        return None;
    }
    Some(fnv(&[&crate::user_category::app_key(app), &title]))
}

/// Ortak değerin türü (çipte "ortak IBAN" gibi gösterilir).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum KeyKind {
    Email,
    Iban,
    Phone,
    Number,
}

impl KeyKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Email => "email",
            Self::Iban => "iban",
            Self::Phone => "phone",
            Self::Number => "number",
        }
    }
}

/// Metnin içindeki e-posta, IBAN, telefon ve sipariş/kargo/fatura numarası gibi
/// değerlerin özetleri. Aynı değer bir kez döner.
pub fn shared_keys(text: &str) -> Vec<(KeyKind, i64)> {
    let text: String = text.chars().take(20_000).collect();
    let mut found: Vec<(KeyKind, String)> = Vec::new();
    let mut push = |kind: KeyKind, value: String| {
        if !found.iter().any(|(k, v)| *k == kind && *v == value) {
            found.push((kind, value));
        }
    };

    // IBAN'lar önce bulunur ve metinden silinir; içindeki rakam grupları telefon
    // ya da numara sayılmasın.
    let (rest, ibans) = take_ibans(&text);
    for iban in ibans {
        push(KeyKind::Iban, iban);
    }
    let (rest, phones) = take_phones(&rest);
    for phone in phones {
        push(KeyKind::Phone, phone);
    }

    for word in rest.split(|c: char| c.is_whitespace() || matches!(c, '/' | '=' | '?' | '&' | '#' | '|')) {
        let word = word.trim_matches(|c: char| !c.is_alphanumeric() && c != '@');
        if word.contains('@') {
            if let Some(email) = email(word) {
                push(KeyKind::Email, email);
            }
        } else if let Some(n) = number(word) {
            push(KeyKind::Number, n);
        }
    }
    found.into_iter().map(|(k, v)| (k, fnv(&[k.as_str(), &v]))).collect()
}

fn email(word: &str) -> Option<String> {
    let (local, domain) = word.split_once('@')?;
    let ok_local = !local.is_empty() && local.chars().all(|c| c.is_alphanumeric() || "._%+-".contains(c));
    let ok_domain = domain.contains('.')
        && !domain.starts_with('.')
        && !domain.ends_with('.')
        && domain.chars().all(|c| c.is_alphanumeric() || c == '.' || c == '-');
    (ok_local && ok_domain).then(|| word.to_lowercase())
}

/// Sipariş, kargo, fatura numarası gibi kodlar: en az 7 rakam, ya da harf ve
/// en az 4 rakam içeren 6 karakterden uzun kelime. Tarih, saat, tutar ve renk kodu değil.
fn number(word: &str) -> Option<String> {
    let len = word.chars().count();
    if !(6..=40).contains(&len) || !word.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_') {
        return None;
    }
    let digits = word.chars().filter(char::is_ascii_digit).count();
    let letters = word.chars().filter(char::is_ascii_alphabetic).count();
    let hex_color = (len == 6 || len == 8) && word.chars().all(|c| c.is_ascii_hexdigit());
    let ok = if letters == 0 { digits >= 7 } else { digits >= 4 && !hex_color };
    ok.then(|| word.replace(['-', '_'], "").to_uppercase())
}

/// IBAN'ları bulur (boşluklu yazılmış olsa da), mod-97 ile doğrular ve metinden çıkarır.
fn take_ibans(text: &str) -> (String, Vec<String>) {
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::with_capacity(text.len());
    let mut found = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        let starts_word = i == 0 || !chars[i - 1].is_alphanumeric();
        if starts_word
            && i + 4 <= chars.len()
            && chars[i].is_ascii_alphabetic()
            && chars[i + 1].is_ascii_alphabetic()
            && chars[i + 2].is_ascii_digit()
            && chars[i + 3].is_ascii_digit()
        {
            // Boşlukları atlayarak en çok 34 karakter toplanır; en uzun geçerli önek alınır.
            let mut compact = String::new();
            let mut ends = Vec::new();
            let mut j = i;
            while j < chars.len() && compact.len() < 34 {
                let c = chars[j];
                if c.is_ascii_alphanumeric() {
                    compact.push(c.to_ascii_uppercase());
                    ends.push(j + 1);
                } else if c != ' ' {
                    break;
                }
                j += 1;
            }
            let best = (15..=compact.len()).rev().find(|&n| {
                let end = ends[n - 1];
                let next_ok = end >= chars.len() || !chars[end].is_alphanumeric();
                next_ok && iban_valid(&compact[..n])
            });
            if let Some(n) = best {
                found.push(compact[..n].to_string());
                out.push(' ');
                i = ends[n - 1];
                continue;
            }
        }
        out.push(chars[i]);
        i += 1;
    }
    (out, found)
}

fn iban_valid(iban: &str) -> bool {
    let rearranged = iban[4..].chars().chain(iban[..4].chars());
    let mut rem: u32 = 0;
    for c in rearranged {
        let v = match c {
            '0'..='9' => c as u32 - '0' as u32,
            'A'..='Z' => c as u32 - 'A' as u32 + 10,
            _ => return false,
        };
        for d in if v >= 10 { vec![v / 10, v % 10] } else { vec![v] } {
            rem = (rem * 10 + d) % 97;
        }
    }
    rem == 1
}

/// Telefon numaralarını bulur ve metinden çıkarır. Telefon: 10–13 rakam; "+" ile
/// başlar, ya da 0 ile başlar, ya da rakam grupları boşluk, tire, parantezle ayrılmıştır.
/// Nokta ayırıcı sayılmaz (tarihler). Son 10 rakam saklanır: +90 532… ile 0532… aynıdır.
fn take_phones(text: &str) -> (String, Vec<String>) {
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::with_capacity(text.len());
    let mut found = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        let starts_word = i == 0 || !chars[i - 1].is_alphanumeric();
        if starts_word && (c == '+' || c == '(' || c.is_ascii_digit()) {
            let mut j = i;
            let mut digits = String::new();
            let mut separated = false;
            let is_sep = |d: char| matches!(d, ' ' | '-' | '(' | ')');
            while j < chars.len() {
                let d = chars[j];
                if d.is_ascii_digit() {
                    digits.push(d);
                    j += 1;
                } else if j == i && (d == '+' || d == '(') {
                    j += 1;
                } else if is_sep(d) && !digits.is_empty() {
                    // En çok 3 ayırıcı ve ardından rakam gelirse numara sürer: "(0532) 123-45".
                    let mut k = j;
                    while k < chars.len() && is_sep(chars[k]) {
                        k += 1;
                    }
                    if k - j > 3 || k >= chars.len() || !chars[k].is_ascii_digit() {
                        break;
                    }
                    separated = true;
                    j = k;
                } else {
                    break;
                }
            }
            let ends_word = j >= chars.len() || !chars[j].is_alphanumeric();
            let plus = c == '+';
            let lead_zero = digits.starts_with('0');
            if ends_word && (10..=13).contains(&digits.len()) && (plus || lead_zero || separated) {
                found.push(digits[digits.len() - 10..].to_string());
                out.push(' ');
                i = j;
                continue;
            }
        }
        out.push(c);
        i += 1;
    }
    (out, found)
}

/// Anlam vektörünü saklamak için 64 baytlık işaretli sayılara çevirir.
pub fn quantize(v: &[f32; crate::embed::DIM]) -> Vec<u8> {
    let max = v.iter().fold(0f32, |m, x| m.max(x.abs())).max(1e-9);
    v.iter().map(|x| ((x / max * 127.0).round() as i8) as u8).collect()
}

/// İki saklanmış vektörün kosinüs benzerliği; boyu uymayan vektörde 0.
pub fn cosine(a: &[u8], b: &[u8]) -> f32 {
    if a.len() != b.len() || a.is_empty() {
        return 0.0;
    }
    let (mut dot, mut na, mut nb) = (0i64, 0i64, 0i64);
    for (x, y) in a.iter().zip(b) {
        let (x, y) = (i64::from(*x as i8), i64::from(*y as i8));
        dot += x * y;
        na += x * x;
        nb += y * y;
    }
    if na == 0 || nb == 0 {
        return 0.0;
    }
    dot as f32 / ((na as f32).sqrt() * (nb as f32).sqrt())
}

/// Benzerlik bağına girebilecek metnin vektörü (kısa metinde yok).
pub fn similarity_vector(text: &str) -> Option<Vec<u8>> {
    if text.split_whitespace().count() < SIMILAR_MIN_WORDS {
        return None;
    }
    let lower: String = text.chars().take(2000).flat_map(char::to_lowercase).collect();
    crate::embed::embed(&lower).map(|v| quantize(&v))
}

/// Görselin okunan metniyle karşılaştırma için: küçük harf, tek boşluk.
pub fn normalize_for_match(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ").to_lowercase()
}

/// Panodaki son kaydedilen öğe (yapıştırılan şeyin ne olduğunu bilmek için).
/// Kaydedilmeyen bir kopya (ör. şifre) bunu sıfırlar.
static CLIPBOARD_ITEM: AtomicI64 = AtomicI64::new(0);

/// Panoda artık bu öğe var (kaydedildi ya da Tuckler yazdı).
pub fn set_clipboard_item(id: Option<i64>) {
    CLIPBOARD_ITEM.store(id.unwrap_or(0), Ordering::Relaxed);
}

/// Son yapıştırma: hangi pencereye, ne zaman, hangi öğe.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PasteEvent {
    pub window: isize,
    pub at: Instant,
    pub item: i64,
}

static LAST_PASTE: Mutex<Option<PasteEvent>> = Mutex::new(None);

/// Bir pencereye yapıştırıldı (Ctrl+V, Shift+Insert ya da Tuckler). Klavye kancasından
/// çağrılır, kısa tutulur. Panoda kayıtlı bir öğe yoksa bir şey hatırlanmaz.
pub fn note_paste(window: isize, item: Option<i64>) {
    let item = item.unwrap_or_else(|| CLIPBOARD_ITEM.load(Ordering::Relaxed));
    if item == 0 || window == 0 {
        return;
    }
    if let Ok(mut last) = LAST_PASTE.lock() {
        *last = Some(PasteEvent { window, at: Instant::now(), item });
    }
}

/// Bu pencerede yakın zamanda yapıştırılan öğe (kendisi değilse).
pub fn pasted_into(window: isize, now: Instant, item: i64) -> Option<i64> {
    let last = (*LAST_PASTE.lock().ok()?)?;
    (last.window == window && now.saturating_duration_since(last.at) <= PASTE_WINDOW && last.item != item)
        .then_some(last.item)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kinds(text: &str) -> Vec<KeyKind> {
        shared_keys(text).into_iter().map(|(k, _)| k).collect()
    }

    #[test]
    fn titles_ignore_unread_counts_and_unsaved_marks() {
        assert_eq!(normalize_title("(3) WhatsApp - Google Chrome"), normalize_title("WhatsApp - Google Chrome"));
        assert_eq!(normalize_title("● main.rs - tuckler - Visual Studio Code"), "main.rs - tuckler - visual studio code");
        assert_eq!(normalize_title("Belge1 *"), "belge1");
        assert_eq!(context_key("C:\\x\\Chrome.exe", "Gmail"), context_key("chrome.exe", "gmail"));
        assert_ne!(context_key("chrome.exe", "Gmail"), context_key("msedge.exe", "Gmail"));
        assert_eq!(context_key("chrome.exe", "   "), None);
    }

    #[test]
    fn finds_shared_values_in_any_form() {
        let a = shared_keys("Siparişiniz 1234567890 kargoya verildi, iletişim: Ali@Example.com");
        let b = shared_keys("order #1234567890 — mail ali@example.com");
        assert_eq!(a.len(), 2);
        assert_eq!(a.iter().filter(|x| b.contains(x)).count(), 2);

        let spaced = shared_keys("IBAN: TR33 0006 1005 1978 6457 8413 26 alıcı Ali");
        let compact = shared_keys("TR330006100519786457841326");
        assert_eq!(kinds("IBAN: TR33 0006 1005 1978 6457 8413 26 alıcı Ali"), vec![KeyKind::Iban]);
        assert_eq!(spaced, compact);

        let p1 = shared_keys("Ara: +90 532 123 45 67");
        let p2 = shared_keys("0532 123 45 67");
        let p3 = shared_keys("tel (0532) 123-45-67");
        assert_eq!(kinds("Ara: +90 532 123 45 67"), vec![KeyKind::Phone]);
        assert_eq!(p1, p2);
        assert_eq!(p2, p3);

        assert_eq!(kinds("kargo takip: TK-88412 AB"), vec![KeyKind::Number]);
        assert_eq!(kinds("model TK-884 AB"), Vec::<KeyKind>::new());
        assert_eq!(kinds("kargo takip: 1Z999AA10123456784"), vec![KeyKind::Number]);
        assert_eq!(kinds("https://shop.example.com/orders/48151623?ref=mail"), vec![KeyKind::Number]);
    }

    #[test]
    fn ordinary_numbers_are_not_shared_values() {
        for text in [
            "Toplantı 13.12.2026 14:30'da",
            "2026 yılında 1.250,00 TL ödendi",
            "renk #ff0000 ve #00ff00aa",
            "posta kodu 34710, daire 12",
            "a1b2c3",
        ] {
            assert!(shared_keys(text).is_empty(), "{text}");
        }
    }

    #[test]
    fn similar_texts_score_high() {
        let a = similarity_vector("Yarın sabah saat dokuzda toplantı var, sunumu hazırla").unwrap();
        let b = similarity_vector("Yarın sabah dokuzda toplantımız var, sunumu hazırlar mısın").unwrap();
        let c = similarity_vector("Akşam yemeği için makarna ve domates sosu aldım").unwrap();
        assert!(cosine(&a, &b) >= SIMILAR_MIN);
        assert!(cosine(&a, &c) < SIMILAR_MIN);
        assert!((cosine(&a, &a) - 1.0).abs() < 1e-4);
        assert!(similarity_vector("çok kısa").is_none());
    }

    #[test]
    fn link_kinds_round_trip() {
        for k in LinkKind::AUTO.into_iter().chain([LinkKind::Manual, LinkKind::Removed]) {
            assert_eq!(LinkKind::parse(k.as_str()), Some(k));
        }
        assert_eq!(LinkKind::parse("x"), None);
    }

    #[test]
    fn paste_is_remembered_for_its_window_only() {
        set_clipboard_item(Some(41));
        note_paste(7, None);
        let now = Instant::now();
        assert_eq!(pasted_into(7, now, 42), Some(41));
        assert_eq!(pasted_into(8, now, 42), None);
        assert_eq!(pasted_into(7, now, 41), None);
        assert_eq!(pasted_into(7, now + PASTE_WINDOW + Duration::from_secs(1), 42), None);
    }
}
