//! Hariç tutulacak uygulamayı seçmek için uygulama listesi: Başlat menüsündeki
//! kısayollar (kurulu uygulamalar) ve geçmişte kopya yapılmış uygulamalar.

use serde::Serialize;

use crate::user_category::app_key;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct AppEntry {
    /// Görünen ad, ör. "KeePass 2".
    pub name: String,
    /// Eşleştirmede kullanılan program adı, ör. "keepass".
    pub key: String,
    /// Program dosyası, ör. "KeePass.exe".
    pub exe: String,
}

/// Kısayollar (ad, hedef yol) ve geçmişteki program adlarından tek bir liste yapar:
/// yalnızca .exe hedefler, kaldırıcılar hariç, program başına bir giriş, ada göre sıralı.
pub fn merge(shortcuts: Vec<(String, String)>, history: Vec<String>) -> Vec<AppEntry> {
    let mut out: Vec<AppEntry> = Vec::new();
    let mut add = |name: String, exe: String| {
        let key = app_key(&exe);
        if key.is_empty() || out.iter().any(|a| a.key == key) {
            return;
        }
        out.push(AppEntry { name, key, exe });
    };
    for (name, target) in shortcuts {
        let lower = target.to_lowercase();
        let n = name.to_lowercase();
        if !lower.ends_with(".exe")
            || n.contains("uninstall")
            || n.contains("kaldır")
            || lower.contains("unins")
        {
            continue;
        }
        let exe = target
            .rsplit(['\\', '/'])
            .next()
            .unwrap_or(&target)
            .to_string();
        add(name, exe);
    }
    for exe in history {
        let name = exe
            .strip_suffix(".exe")
            .or(exe.strip_suffix(".EXE"))
            .unwrap_or(&exe)
            .to_string();
        add(name, exe);
    }
    out.sort_by_key(|a| a.name.to_lowercase());
    out
}

/// Başlat menüsündeki kısayolların adları ve hedefleri (yalnız Windows).
#[cfg(windows)]
pub fn start_menu_shortcuts() -> Vec<(String, String)> {
    use std::path::{Path, PathBuf};
    use windows::Win32::System::Com::{
        CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx,
        CoUninitialize, IPersistFile, STGM_READ,
    };
    use windows::Win32::UI::Shell::{IShellLinkW, ShellLink};
    use windows::core::{HSTRING, Interface};

    fn walk(dir: &Path, out: &mut Vec<PathBuf>, depth: u8) {
        let Ok(entries) = std::fs::read_dir(dir) else {
            return;
        };
        for e in entries.flatten() {
            let p = e.path();
            if p.is_dir() && depth < 4 {
                walk(&p, out, depth + 1);
            } else if p.extension().is_some_and(|x| x.eq_ignore_ascii_case("lnk")) {
                out.push(p);
            }
        }
    }

    let mut links = Vec::new();
    for base in [std::env::var_os("ProgramData"), std::env::var_os("APPDATA")]
        .into_iter()
        .flatten()
    {
        walk(
            &Path::new(&base).join(r"Microsoft\Windows\Start Menu\Programs"),
            &mut links,
            0,
        );
    }

    let mut out = Vec::new();
    unsafe {
        let inited = CoInitializeEx(None, COINIT_APARTMENTTHREADED).is_ok();
        if let Ok(link) = CoCreateInstance::<_, IShellLinkW>(&ShellLink, None, CLSCTX_INPROC_SERVER)
            && let Ok(file) = link.cast::<IPersistFile>()
        {
            {
                for p in links {
                    if file.Load(&HSTRING::from(p.as_os_str()), STGM_READ).is_err() {
                        continue;
                    }
                    let mut buf = [0u16; 520];
                    if link.GetPath(&mut buf, std::ptr::null_mut(), 0).is_err() {
                        continue;
                    }
                    let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
                    let target = String::from_utf16_lossy(&buf[..len]);
                    let name = p
                        .file_stem()
                        .map(|s| s.to_string_lossy().into_owned())
                        .unwrap_or_default();
                    if !target.is_empty() {
                        out.push((name, target));
                    }
                }
            }
        }
        if inited {
            CoUninitialize();
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn apps_are_merged_one_per_program_and_sorted() {
        let list = merge(
            vec![
                (
                    "KeePass 2".into(),
                    r"C:\Program Files\KeePass\KeePass.exe".into(),
                ),
                (
                    "Uninstall KeePass".into(),
                    r"C:\Program Files\KeePass\unins000.exe".into(),
                ),
                (
                    "KeePass Help".into(),
                    r"C:\Program Files\KeePass\KeePass.chm".into(),
                ),
                ("Bitwarden".into(), r"C:\Apps\Bitwarden.exe".into()),
            ],
            vec!["keepass.exe".into(), "slack.exe".into()],
        );
        let names: Vec<&str> = list.iter().map(|a| a.name.as_str()).collect();
        assert_eq!(names, ["Bitwarden", "KeePass 2", "slack"]);
        assert_eq!(list[1].key, "keepass");
        assert_eq!(list[1].exe, "KeePass.exe");
    }

    #[cfg(windows)]
    #[test]
    fn start_menu_has_some_programs() {
        let found = start_menu_shortcuts();
        assert!(
            found
                .iter()
                .any(|(_, t)| t.to_lowercase().ends_with(".exe")),
            "{found:?}"
        );
    }
}
