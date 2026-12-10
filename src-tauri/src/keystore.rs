//! Veritabanı anahtarının Windows Credential Manager'da saklanması.
//!
//! Anahtar ilk açılışta işletim sisteminin rastgele sayı üretecinden üretilir
//! ve kullanıcı hesabına bağlı (CRED_PERSIST_LOCAL_MACHINE) genel bir kimlik
//! bilgisi olarak yazılır. Kurtarma anahtarı ayrı bir adımda eklenecek.

use std::io;

use crate::storage::Key;

/// Credential Manager'daki kaydın adı.
pub const DEFAULT_TARGET: &str = "Tucklet/database-key";

/// Yeni, rastgele bir anahtar üretir.
pub fn generate_key() -> io::Result<Key> {
    let mut key = [0u8; 32];
    getrandom::fill(&mut key).map_err(|e| io::Error::other(e.to_string()))?;
    Ok(key)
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
        let mut user: Vec<u16> = "Tucklet".encode_utf16().chain(Some(0)).collect();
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
        let target = format!("Tucklet/test-{}", std::process::id());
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
