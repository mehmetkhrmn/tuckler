//! Menüdeki uygulama kısayolları: "calc" yazıp Enter'a basınca Hesap Makinesi açılır.
//!
//! Kısayol yalnızca bir şeyi açar (program, dosya, klasör, web adresi ya da
//! `ms-settings:` gibi Windows adresi); komut satırı çalıştırmaz.
//! Kullanıcının kendi kısayolları ayarlar ekranıyla gelecek.

/// Bir kısayol: menüde yazılan ad, gösterilen başlık ve açılacak hedefler.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Shortcut {
    /// Menüde yazılan ad, ör. "calc". Küçük harf.
    pub name: &'static str,
    /// Listede gösterilen ad, ör. "Calculator".
    pub title: &'static str,
    /// Sırayla denenen hedefler; ilki açılamazsa bir sonraki denenir.
    pub targets: &'static [&'static str],
}

/// Varsayılan kısayollar (OQ-73).
pub const DEFAULTS: &[Shortcut] = &[
    Shortcut { name: "calc", title: "Calculator", targets: &["calc.exe"] },
    Shortcut { name: "note", title: "Notepad", targets: &["notepad.exe"] },
    Shortcut { name: "paint", title: "Paint", targets: &["mspaint.exe"] },
    // Windows Terminal yoksa klasik komut istemi açılır.
    Shortcut { name: "cmd", title: "Terminal", targets: &["wt.exe", "cmd.exe"] },
    Shortcut { name: "exp", title: "File Explorer", targets: &["explorer.exe"] },
    Shortcut { name: "sett", title: "Settings", targets: &["ms-settings:"] },
    Shortcut { name: "snip", title: "Snipping Tool", targets: &["ms-screenclip:"] },
];

/// Yalnızca kısayolları listeleyen ön ek.
pub const PREFIX: char = '>';

/// Arama kutusundaki yazıya uyan kısayollar.
///
/// - `>` ile başlıyorsa: adı geri kalanla başlayan tüm kısayollar (`>` tek başına hepsi).
/// - Değilse: adı yazıyla tam eşleşen kısayol (büyük/küçük harf ve baştaki/sondaki boşluk önemsiz).
pub fn matching(query: &str) -> Vec<Shortcut> {
    let q = query.trim();
    if let Some(rest) = q.strip_prefix(PREFIX) {
        let rest = rest.trim().to_lowercase();
        return DEFAULTS.iter().copied().filter(|s| s.name.starts_with(&rest)).collect();
    }
    let q = q.to_lowercase();
    DEFAULTS.iter().copied().filter(|s| s.name == q).collect()
}

/// Yazı yalnızca kısayol mu arıyor? O zaman geçmişte arama yapılmaz.
pub fn shortcuts_only(query: &str) -> bool {
    query.trim_start().starts_with(PREFIX)
}

/// Adı verilen kısayol.
pub fn find(name: &str) -> Option<Shortcut> {
    DEFAULTS.iter().copied().find(|s| s.name == name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exact_name_matches_regardless_of_case_and_spaces() {
        assert_eq!(matching(" Calc ").iter().map(|s| s.name).collect::<Vec<_>>(), ["calc"]);
        assert!(matching("cal").is_empty());
        assert!(matching("calculator").is_empty());
        assert!(matching("").is_empty());
    }

    #[test]
    fn prefix_lists_shortcuts_by_name_start() {
        assert_eq!(matching(">").len(), DEFAULTS.len());
        assert_eq!(matching("> s").iter().map(|s| s.name).collect::<Vec<_>>(), ["sett", "snip"]);
        assert!(matching(">zzz").is_empty());
        assert!(shortcuts_only("  >c"));
        assert!(!shortcuts_only("calc"));
    }

    #[test]
    fn defaults_are_unique_lowercase_and_never_run_a_shell() {
        let mut names: Vec<_> = DEFAULTS.iter().map(|s| s.name).collect();
        names.sort();
        names.dedup();
        assert_eq!(names.len(), DEFAULTS.len());
        for s in DEFAULTS {
            assert_eq!(s.name, s.name.to_lowercase());
            assert!(!s.targets.is_empty());
            // Kısayol hedefleri argüman taşımaz; "cmd.exe /c ..." gibi bir şey olamaz.
            assert!(s.targets.iter().all(|t| !t.contains(' ')), "{}", s.name);
        }
        assert_eq!(find("cmd").unwrap().targets, ["wt.exe", "cmd.exe"]);
        assert!(find("nope").is_none());
    }
}
