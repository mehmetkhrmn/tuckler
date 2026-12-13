//! Tucklet → Tuckler (13 Ara 2026). Uygulamanın eski adıyla kalan veriyi yeni yere
//! taşır: geçmiş klasörü (`%LOCALAPPDATA%\app.tucklet`), Credential Manager'daki
//! veritabanı anahtarı ve "Windows ile başlat" kaydı. Her açılışta bakılır; taşınacak
//! bir şey yoksa hiçbir şey yapmaz.

use std::fs;
use std::io;
use std::path::Path;

/// Eski uygulama kimliği; veri klasörünün adı.
pub const OLD_IDENTIFIER: &str = "app.tucklet";
/// Eski anahtar kaydının adı.
pub const OLD_KEY_TARGET: &str = "Tucklet/database-key";
/// Eski "Windows ile başlat" kaydının adı.
pub const OLD_RUN_VALUE: &str = "Tucklet";

/// WebView2'nin önbelleği; yeni pencere kendi önbelleğini zaten kurmuş olur.
const WEBVIEW_CACHE: &str = "EBWebView";
const DB_FILE: &str = "history.db";

/// Eski klasördeki dosyaları (önbellek hariç) yeni klasöre taşır; yeni klasörde aynı
/// adlı dosya varsa ona dokunmaz. Önce veritabanı kenara alınır: eski uygulama hâlâ
/// açıksa dosya kilitlidir ve hiçbir şey taşınmadan hata döner. Taşınan dosya sayısı.
pub fn move_data(old: &Path, new: &Path) -> io::Result<usize> {
    if !old.is_dir() {
        return Ok(0);
    }
    fs::create_dir_all(new)?;
    let old_db = old.join(DB_FILE);
    let parked = old.join("history.db.moving");
    let db_to_move = old_db.is_file() && !new.join(DB_FILE).exists();
    if db_to_move {
        fs::rename(&old_db, &parked).map_err(|e| {
            io::Error::new(e.kind(), format!("the old Tucklet is still running; close it and start Tuckler again ({e})"))
        })?;
    }
    let mut moved = 0;
    for entry in fs::read_dir(old)? {
        let entry = entry?;
        let name = entry.file_name();
        if name == WEBVIEW_CACHE || entry.path() == parked {
            continue;
        }
        let dest = new.join(&name);
        if !dest.exists() {
            fs::rename(entry.path(), dest)?;
            moved += 1;
        }
    }
    if db_to_move {
        fs::rename(&parked, new.join(DB_FILE))?;
        moved += 1;
    }
    Ok(moved)
}

/// Eski "Windows ile başlat" kaydını siler; kayıt varsa `true` (yeni adla açılmalı).
#[cfg(windows)]
pub fn take_old_autostart() -> bool {
    use windows::core::HSTRING;
    use windows::Win32::System::Registry::{
        RegCloseKey, RegDeleteValueW, RegOpenKeyExW, HKEY, HKEY_CURRENT_USER, KEY_QUERY_VALUE, KEY_SET_VALUE,
    };
    let delete = |path: &str| -> bool {
        let mut key = HKEY::default();
        let opened = unsafe {
            RegOpenKeyExW(HKEY_CURRENT_USER, &HSTRING::from(path), None, KEY_QUERY_VALUE | KEY_SET_VALUE, &mut key)
        };
        if opened.is_err() {
            return false;
        }
        let deleted = unsafe { RegDeleteValueW(key, &HSTRING::from(OLD_RUN_VALUE)) }.is_ok();
        unsafe {
            let _ = RegCloseKey(key);
        }
        deleted
    };
    let was_on = delete(r"Software\Microsoft\Windows\CurrentVersion\Run");
    // Görev Yöneticisi'nin "devre dışı" işareti de eski adla kalmasın.
    delete(r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run");
    was_on
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(name: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("tuckler-rename-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        dir
    }

    #[test]
    fn history_moves_to_the_new_folder_without_the_webview_cache() {
        let root = temp("move");
        let (old, new) = (root.join("app.tucklet"), root.join("app.tuckler"));
        fs::create_dir_all(old.join(WEBVIEW_CACHE)).unwrap();
        fs::create_dir_all(new.join(WEBVIEW_CACHE)).unwrap();
        fs::write(old.join(DB_FILE), b"db").unwrap();
        fs::write(old.join("history.db-wal"), b"wal").unwrap();
        fs::write(old.join("history-locked-1.db"), b"locked").unwrap();

        assert_eq!(move_data(&old, &new).unwrap(), 3);
        assert_eq!(fs::read(new.join(DB_FILE)).unwrap(), b"db");
        assert_eq!(fs::read(new.join("history.db-wal")).unwrap(), b"wal");
        assert!(new.join("history-locked-1.db").is_file());
        assert!(!old.join(DB_FILE).exists());
        assert!(old.join(WEBVIEW_CACHE).is_dir());
        // İkinci açılışta taşınacak bir şey yok.
        assert_eq!(move_data(&old, &new).unwrap(), 0);
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn existing_new_history_is_never_overwritten() {
        let root = temp("keep");
        let (old, new) = (root.join("old"), root.join("new"));
        fs::create_dir_all(&old).unwrap();
        fs::create_dir_all(&new).unwrap();
        fs::write(old.join(DB_FILE), b"old").unwrap();
        fs::write(new.join(DB_FILE), b"new").unwrap();
        assert_eq!(move_data(&old, &new).unwrap(), 0);
        assert_eq!(fs::read(new.join(DB_FILE)).unwrap(), b"new");
        assert_eq!(fs::read(old.join(DB_FILE)).unwrap(), b"old");
        assert_eq!(move_data(&root.join("none"), &new).unwrap(), 0);
        fs::remove_dir_all(&root).unwrap();
    }

    #[cfg(windows)]
    #[test]
    fn a_locked_history_stops_the_move() {
        use std::os::windows::fs::OpenOptionsExt;
        let root = temp("locked");
        let (old, new) = (root.join("old"), root.join("new"));
        fs::create_dir_all(&old).unwrap();
        fs::write(old.join(DB_FILE), b"db").unwrap();
        fs::write(old.join("history.db-wal"), b"wal").unwrap();
        // SQLite gibi: okuma/yazma paylaşımı var, silme/yeniden adlandırma yok.
        let open = fs::OpenOptions::new().read(true).share_mode(0x1 | 0x2).open(old.join(DB_FILE)).unwrap();
        assert!(move_data(&old, &new).is_err());
        assert!(old.join("history.db-wal").is_file());
        assert!(!new.join("history.db-wal").exists());
        drop(open);
        fs::remove_dir_all(&root).unwrap();
    }
}
