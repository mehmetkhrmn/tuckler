//! Veritabanı anahtarının Windows Credential Manager'da saklanması.
//!
//! Anahtar ilk açılışta işletim sisteminin rastgele sayı üretecinden üretilir
//! ve kullanıcı hesabına bağlı (CRED_PERSIST_LOCAL_MACHINE) genel bir kimlik
//! bilgisi olarak yazılır. Windows yeniden kurulursa bu kayıt kaybolur; geçmiş
//! o zaman kurtarma anahtarıyla açılır. Kurtarma anahtarı veritabanı anahtarının
//! kendisidir, okunması ve yazılması kolay biçimde (Crockford Base32, 4'lü gruplar).

use std::io;

use crate::storage::Key;

/// Credential Manager'daki kaydın adı.
pub const DEFAULT_TARGET: &str = "Tuckler/database-key";

/// Yeni, rastgele bir anahtar üretir.
pub fn generate_key() -> io::Result<Key> {
    let mut key = [0u8; 32];
    getrandom::fill(&mut key).map_err(|e| io::Error::other(e.to_string()))?;
    Ok(key)
}

/// Crockford Base32: karışan harfler (I, L, O, U) yok.
const ALPHABET: &[u8; 32] = b"0123456789ABCDEFGHJKMNPQRSTVWXYZ";
/// 256 bit = 52 karakter (son karakterin 4 biti boş).
const RECOVERY_CHARS: usize = 52;

/// Anahtarı kurtarma anahtarı olarak yazar: 13 grup, aralarında tire.
pub fn encode_recovery(key: &Key) -> String {
    let mut out = String::with_capacity(RECOVERY_CHARS + 12);
    let (mut acc, mut bits) = (0u32, 0u32);
    let mut n = 0;
    let mut push = |v: u32, out: &mut String| {
        if n > 0 && n % 4 == 0 {
            out.push('-');
        }
        out.push(ALPHABET[v as usize] as char);
        n += 1;
    };
    for &b in key {
        acc = (acc << 8) | u32::from(b);
        bits += 8;
        while bits >= 5 {
            bits -= 5;
            push((acc >> bits) & 31, &mut out);
        }
    }
    if bits > 0 {
        push((acc << (5 - bits)) & 31, &mut out);
    }
    out
}

/// Kurtarma anahtarını okur. Büyük/küçük harf, boşluk ve tire fark etmez; I ve L
/// 1, O 0 sayılır. Geçersizse `None`.
pub fn decode_recovery(text: &str) -> Option<Key> {
    let mut values = Vec::with_capacity(RECOVERY_CHARS);
    for c in text.chars() {
        if c == '-' || c.is_whitespace() {
            continue;
        }
        let c = match c.to_ascii_uppercase() {
            'I' | 'L' => '1',
            'O' => '0',
            c => c,
        };
        values.push(ALPHABET.iter().position(|&a| a as char == c)? as u32);
    }
    if values.len() != RECOVERY_CHARS {
        return None;
    }
    let mut key = [0u8; 32];
    let (mut acc, mut bits, mut i) = (0u32, 0u32, 0);
    for v in values {
        acc = (acc << 5) | v;
        bits += 5;
        if bits >= 8 {
            bits -= 8;
            key[i] = (acc >> bits) as u8;
            i += 1;
        }
    }
    // Kalan dolgu bitleri sıfır olmalı; değilse yazım hatası vardır.
    (acc & ((1 << bits) - 1) == 0).then_some(key)
}

#[cfg(windows)]
/// Kayıtlı anahtarı okur; yoksa üretip kaydeder. `created` yeni üretildiyse true.
pub fn load_or_create(target: &str) -> io::Result<(Key, bool)> {
    if let Some(key) = read(target)? {
        return Ok((key, false));
    }
    let key = generate_key()?;
    write(target, &key)?;
    Ok((key, true))
}

#[cfg(windows)]
pub use win::{delete, read, write};

#[cfg(windows)]
mod win {
    use std::io;

    use windows::core::{HSTRING, PWSTR};
    use windows::Win32::Foundation::ERROR_NOT_FOUND;
    use windows::Win32::Security::Credentials::{
        CredDeleteW, CredFree, CredReadW, CredWriteW, CREDENTIALW, CRED_PERSIST_LOCAL_MACHINE,
        CRED_TYPE_GENERIC,
    };

    use crate::storage::Key;

    fn to_io(e: windows::core::Error) -> io::Error {
        io::Error::other(e)
    }

    fn is_not_found(e: &windows::core::Error) -> bool {
        e.code() == ERROR_NOT_FOUND.to_hresult()
    }

    /// Anahtarı okur. Kayıt yoksa `None`; boyutu yanlışsa hata.
    pub fn read(target: &str) -> io::Result<Option<Key>> {
        let name = HSTRING::from(target);
        let mut cred: *mut CREDENTIALW = std::ptr::null_mut();
        match unsafe { CredReadW(&name, CRED_TYPE_GENERIC, None, &mut cred) } {
            Ok(()) => {}
            Err(e) if is_not_found(&e) => return Ok(None),
            Err(e) => return Err(to_io(e)),
        }

        // CredFree her durumda çağrılsın.
        let result = unsafe {
            let c = &*cred;
            if c.CredentialBlobSize as usize != 32 || c.CredentialBlob.is_null() {
                Err(io::Error::new(io::ErrorKind::InvalidData, "stored key has wrong size"))
            } else {
                let mut key = [0u8; 32];
                std::ptr::copy_nonoverlapping(c.CredentialBlob, key.as_mut_ptr(), 32);
                Ok(Some(key))
            }
        };
        unsafe { CredFree(cred as *const _) };
        result
    }

    pub fn write(target: &str, key: &Key) -> io::Result<()> {
        let mut name: Vec<u16> = target.encode_utf16().chain(Some(0)).collect();
        let mut user: Vec<u16> = "Tuckler".encode_utf16().chain(Some(0)).collect();
        let mut blob = *key;
        let cred = CREDENTIALW {
            Type: CRED_TYPE_GENERIC,
            TargetName: PWSTR(name.as_mut_ptr()),
            UserName: PWSTR(user.as_mut_ptr()),
            CredentialBlobSize: blob.len() as u32,
            CredentialBlob: blob.as_mut_ptr(),
            Persist: CRED_PERSIST_LOCAL_MACHINE,
            ..Default::default()
        };
        let r = unsafe { CredWriteW(&cred, 0) }.map_err(to_io);
        blob.fill(0);
        r
    }

    /// Kaydı siler; zaten yoksa sorun değil.
    pub fn delete(target: &str) -> io::Result<()> {
        let name = HSTRING::from(target);
        match unsafe { CredDeleteW(&name, CRED_TYPE_GENERIC, None) } {
            Ok(()) => Ok(()),
            Err(e) if is_not_found(&e) => Ok(()),
            Err(e) => Err(to_io(e)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn generated_keys_are_random() {
        let a = generate_key().unwrap();
        let b = generate_key().unwrap();
        assert_ne!(a, b);
        assert_ne!(a, [0; 32]);
    }

    /// Gerçek Credential Manager'a yazar; yalnızca kendi test kaydını kullanır ve siler.
    #[cfg(windows)]
    #[test]
    fn credential_round_trip() {
        let target = format!("Tuckler/test-{}", std::process::id());
        delete(&target).unwrap();
        assert_eq!(read(&target).unwrap(), None);

        let (k1, created) = load_or_create(&target).unwrap();
        assert!(created);
        let (k2, created) = load_or_create(&target).unwrap();
        assert!(!created);
        assert_eq!(k1, k2);

        delete(&target).unwrap();
        assert_eq!(read(&target).unwrap(), None);
        delete(&target).unwrap();
    }
}

#[cfg(test)]
mod recovery_tests {
    use super::*;

    #[test]
    fn recovery_key_round_trips_and_forgives_typing() {
        let key: Key = std::array::from_fn(|i| (i as u8).wrapping_mul(37).wrapping_add(11));
        let text = encode_recovery(&key);
        assert_eq!(text.len(), 52 + 12);
        assert_eq!(text.split('-').count(), 13);
        assert_eq!(decode_recovery(&text), Some(key));
        // Küçük harf, boşluk, tiresiz yazım ve O/0, I/1 karışıklığı tolere edilir.
        let sloppy = text.to_lowercase().replace('-', " ").replace('0', "o").replace('1', "i");
        assert_eq!(decode_recovery(&sloppy), Some(key));
        assert_eq!(decode_recovery(&[0u8; 32].map(|_| 0).iter().map(|_| "0").collect::<String>()), None);
    }

    #[test]
    fn wrong_length_or_letters_are_refused() {
        let text = encode_recovery(&[255; 32]);
        assert_eq!(decode_recovery(&text[..text.len() - 1]), None);
        assert_eq!(decode_recovery(&format!("{text}A")), None);
        assert_eq!(decode_recovery(&text.replacen('Z', "U", 1)), None);
        // Son karakterin boş bitleri dolu: yazım hatası.
        let mut bad = text.clone();
        bad.pop();
        bad.push('Z');
        assert_eq!(decode_recovery(&bad), None);
    }
}
