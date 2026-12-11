//! Şifre kasası (OQ-90 – OQ-93).
//!
//! Kasadaki değerler SQLCipher veritabanının içinde, ayrıca Windows DPAPI ile
//! (yalnızca bu Windows kullanıcısının açabileceği biçimde) şifreli durur.
//! Değeri kullanmadan önce Windows Hello sorulur; Hello kurulu değilse
//! kullanıcının belirlediği Tucklet PIN'i. Bir doğrulama ayardaki süre boyunca geçerlidir.

use std::time::{Duration, Instant};

use sha2::{Digest, Sha256};

/// PIN özeti için tekrar sayısı; kaba kuvvet denemesini yavaşlatır.
const PIN_ROUNDS: u32 = 100_000;
/// Art arda bu kadar yanlış PIN'den sonra kısa bir bekleme.
pub const PIN_MAX_TRIES: u32 = 5;
pub const PIN_LOCKOUT: Duration = Duration::from_secs(30);

/// PIN 4–12 rakam olmalı.
pub fn valid_pin(pin: &str) -> bool {
    (4..=12).contains(&pin.len()) && pin.bytes().all(|b| b.is_ascii_digit())
}

fn pin_digest(pin: &str, salt: &[u8]) -> [u8; 32] {
    let mut h: [u8; 32] = Sha256::new().chain_update(salt).chain_update(pin.as_bytes()).finalize().into();
    for _ in 0..PIN_ROUNDS {
        h = Sha256::new().chain_update(salt).chain_update(h).finalize().into();
    }
    h
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn unhex(s: &str) -> Option<Vec<u8>> {
    if !s.len().is_multiple_of(2) {
        return None;
    }
    (0..s.len()).step_by(2).map(|i| u8::from_str_radix(s.get(i..i + 2)?, 16).ok()).collect()
}

/// Saklanacak PIN kaydı: "tuz:özet" (onaltılık).
pub fn hash_pin(pin: &str) -> std::io::Result<String> {
    let mut salt = [0u8; 16];
    getrandom::fill(&mut salt).map_err(|e| std::io::Error::other(e.to_string()))?;
    Ok(format!("{}:{}", hex(&salt), hex(&pin_digest(pin, &salt))))
}

pub fn check_pin(pin: &str, stored: &str) -> bool {
    let Some((salt, digest)) = stored.split_once(':') else { return false };
    let (Some(salt), Some(digest)) = (unhex(salt), unhex(digest)) else { return false };
    // Sabit süreli karşılaştırma.
    let got = pin_digest(pin, &salt);
    digest.len() == got.len() && digest.iter().zip(got).fold(0u8, |acc, (a, b)| acc | (a ^ b)) == 0
}

/// Token biçiminde geçmişte görünen yazı (OQ-92): verilen ad, yoksa kaynak uygulama.
pub fn token_label(name: &str, source_app: Option<&str>) -> String {
    let name = name.trim();
    let base = if !name.is_empty() {
        name.to_string()
    } else {
        source_app
            .map(crate::user_category::app_key)
            .map(|app| {
                let mut c = app.chars();
                c.next().map(|f| f.to_uppercase().chain(c).collect()).unwrap_or_default()
            })
            .filter(|s: &String| !s.is_empty())
            .unwrap_or_else(|| "Password".into())
    };
    format!("{base} ••••••")
}

/// Bir doğrulamanın geçerli kalacağı süre (OQ-91).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum UnlockFor {
    #[default]
    EveryTime,
    OneMinute,
    FiveMinutes,
    FifteenMinutes,
}

impl UnlockFor {
    pub fn duration(self) -> Duration {
        Duration::from_secs(match self {
            Self::EveryTime => 0,
            Self::OneMinute => 60,
            Self::FiveMinutes => 5 * 60,
            Self::FifteenMinutes => 15 * 60,
        })
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::EveryTime => "everyTime",
            Self::OneMinute => "oneMinute",
            Self::FiveMinutes => "fiveMinutes",
            Self::FifteenMinutes => "fifteenMinutes",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        [Self::EveryTime, Self::OneMinute, Self::FiveMinutes, Self::FifteenMinutes]
            .into_iter()
            .find(|u| u.as_str() == s)
    }
}

/// Kasada değerin geçmişte nasıl göründüğü.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum VaultForm {
    /// Değer geçmişten çıkar, yalnızca kasada durur.
    #[default]
    Encrypted,
    /// Geçmişte maskeli bir etiket kalır; seçilince doğrulamadan sonra gerçek değer yapıştırılır.
    Token,
}

impl VaultForm {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Encrypted => "encrypted",
            Self::Token => "token",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "encrypted" => Some(Self::Encrypted),
            "token" => Some(Self::Token),
            _ => None,
        }
    }
}

/// Son başarılı doğrulama ve yanlış PIN sayacı.
#[derive(Debug, Default)]
pub struct Unlock {
    verified_at: Option<Instant>,
    wrong_pins: u32,
    locked_until: Option<Instant>,
}

impl Unlock {
    /// Önceki doğrulama hâlâ geçerli mi.
    pub fn is_open(&self, unlock_for: UnlockFor, now: Instant) -> bool {
        let window = unlock_for.duration();
        !window.is_zero() && self.verified_at.is_some_and(|t| now.duration_since(t) < window)
    }

    pub fn verified(&mut self, now: Instant) {
        self.verified_at = Some(now);
        self.wrong_pins = 0;
        self.locked_until = None;
    }

    /// Yanlış PIN sayılır; sınır aşılınca bir süre PIN kabul edilmez.
    pub fn wrong_pin(&mut self, now: Instant) {
        self.wrong_pins += 1;
        if self.wrong_pins >= PIN_MAX_TRIES {
            self.wrong_pins = 0;
            self.locked_until = Some(now + PIN_LOCKOUT);
        }
    }

    pub fn pin_locked(&self, now: Instant) -> bool {
        self.locked_until.is_some_and(|t| now < t)
    }

    pub fn lock(&mut self) {
        self.verified_at = None;
    }
}

#[cfg(windows)]
pub use win::{hello_available, protect, unprotect, verify_hello};

#[cfg(windows)]
mod win {
    use std::io;

    use windows::core::{factory, HSTRING};
    use windows::Foundation::IAsyncOperation;
    use windows::Security::Credentials::UI::{
        UserConsentVerificationResult, UserConsentVerifier, UserConsentVerifierAvailability,
    };
    use windows::Win32::Foundation::{LocalFree, HLOCAL, HWND};
    use windows::Win32::Security::Cryptography::{
        CryptProtectData, CryptUnprotectData, CRYPTPROTECT_UI_FORBIDDEN, CRYPT_INTEGER_BLOB,
    };
    use windows::Win32::System::WinRT::{IUserConsentVerifierInterop, RoInitialize, RO_INIT_MULTITHREADED};

    fn init() {
        // Zaten başlatılmışsa hata döner; önemli değil.
        let _ = unsafe { RoInitialize(RO_INIT_MULTITHREADED) };
    }

    /// Windows Hello (yüz, parmak izi ya da Hello PIN'i) bu cihazda kullanılabilir mi.
    pub fn hello_available() -> bool {
        init();
        UserConsentVerifier::CheckAvailabilityAsync()
            .and_then(|op| op.join())
            .is_ok_and(|a| a == UserConsentVerifierAvailability::Available)
    }

    /// Windows Hello penceresini `owner` üstünde açar; doğrulanırsa `true`.
    pub fn verify_hello(owner: isize, message: &str) -> io::Result<bool> {
        init();
        let interop = factory::<UserConsentVerifier, IUserConsentVerifierInterop>().map_err(io::Error::other)?;
        let op: IAsyncOperation<UserConsentVerificationResult> = unsafe {
            interop.RequestVerificationForWindowAsync(HWND(owner as *mut _), &HSTRING::from(message))
        }
        .map_err(io::Error::other)?;
        let result = op.join().map_err(io::Error::other)?;
        Ok(result == UserConsentVerificationResult::Verified)
    }

    fn blob(data: &[u8]) -> CRYPT_INTEGER_BLOB {
        CRYPT_INTEGER_BLOB { cbData: data.len() as u32, pbData: data.as_ptr() as *mut u8 }
    }

    fn take(out: CRYPT_INTEGER_BLOB) -> Vec<u8> {
        let bytes = unsafe { std::slice::from_raw_parts(out.pbData, out.cbData as usize) }.to_vec();
        unsafe { LocalFree(Some(HLOCAL(out.pbData as *mut _))) };
        bytes
    }

    /// DPAPI ile şifreler: yalnızca bu Windows kullanıcısı açabilir.
    pub fn protect(data: &[u8]) -> io::Result<Vec<u8>> {
        let mut out = CRYPT_INTEGER_BLOB::default();
        unsafe { CryptProtectData(&blob(data), None, None, None, None, CRYPTPROTECT_UI_FORBIDDEN, &mut out) }
            .map_err(io::Error::other)?;
        Ok(take(out))
    }

    pub fn unprotect(data: &[u8]) -> io::Result<Vec<u8>> {
        let mut out = CRYPT_INTEGER_BLOB::default();
        unsafe { CryptUnprotectData(&blob(data), None, None, None, None, CRYPTPROTECT_UI_FORBIDDEN, &mut out) }
            .map_err(io::Error::other)?;
        Ok(take(out))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pins_are_digits_of_sane_length() {
        assert!(valid_pin("1234"));
        assert!(valid_pin("123456789012"));
        assert!(!valid_pin("123"));
        assert!(!valid_pin("12a4"));
        assert!(!valid_pin("1234567890123"));
    }

    #[test]
    fn pin_hash_checks_and_is_salted() {
        let a = hash_pin("2468").unwrap();
        let b = hash_pin("2468").unwrap();
        assert_ne!(a, b);
        assert!(check_pin("2468", &a));
        assert!(!check_pin("2469", &a));
        assert!(!check_pin("2468", "garbage"));
    }

    #[test]
    fn token_labels_use_name_then_app() {
        assert_eq!(token_label("GitHub password", None), "GitHub password ••••••");
        assert_eq!(token_label("  ", Some("C:\\Apps\\chrome.exe")), "Chrome ••••••");
        assert_eq!(token_label("", None), "Password ••••••");
    }

    #[test]
    fn unlock_window_and_pin_lockout() {
        let t = Instant::now();
        let mut u = Unlock::default();
        assert!(!u.is_open(UnlockFor::FiveMinutes, t));
        u.verified(t);
        assert!(u.is_open(UnlockFor::FiveMinutes, t + Duration::from_secs(60)));
        assert!(!u.is_open(UnlockFor::FiveMinutes, t + Duration::from_secs(301)));
        assert!(!u.is_open(UnlockFor::EveryTime, t));
        for _ in 0..PIN_MAX_TRIES {
            u.wrong_pin(t);
        }
        assert!(u.pin_locked(t + Duration::from_secs(1)));
        assert!(!u.pin_locked(t + PIN_LOCKOUT));
    }

    #[cfg(windows)]
    #[test]
    fn dpapi_round_trip() {
        let sealed = protect(b"hunter2").unwrap();
        assert_ne!(sealed, b"hunter2");
        assert_eq!(unprotect(&sealed).unwrap(), b"hunter2");
    }
}
