//! Interface language (OQ-94, OQ-95).
//!
//! The web pages translate their own text; this module picks the language
//! and holds the few strings Rust shows itself (tray menu, Windows Hello).

/// Supported interface languages, in the order the settings list shows them.
pub const LANGUAGES: [&str; 10] = ["en", "tr", "de", "es", "fr", "pt", "ru", "zh", "ja", "ar"];

/// The setting value that follows the Windows display language.
pub const AUTO: &str = "auto";

/// The supported language a tag such as "tr-TR" or "zh_Hans_CN" belongs to.
pub fn known(tag: &str) -> Option<&'static str> {
    let base = tag.split(['-', '_']).next()?.to_ascii_lowercase();
    LANGUAGES.iter().copied().find(|l| *l == base)
}

/// A stored setting cleaned up: "auto" or one of [`LANGUAGES`].
pub fn normalize(setting: &str) -> &'static str {
    LANGUAGES.iter().copied().find(|l| *l == setting).unwrap_or(AUTO)
}

/// The language to show: the setting when it names one, otherwise the first
/// Windows display language on the list, otherwise English.
pub fn resolve(setting: &str, preferred: &[String]) -> &'static str {
    match normalize(setting) {
        AUTO => preferred.iter().find_map(|t| known(t)).unwrap_or("en"),
        lang => lang,
    }
}

/// Strings Rust shows itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Text {
    Open,
    Settings,
    Incognito,
    Quit,
    /// Message in the Windows Hello window.
    Unlock,
}

pub fn text(lang: &str, key: Text) -> &'static str {
    use Text::*;
    match (lang, key) {
        ("tr", Open) => "Tucklet'i aç",
        ("tr", Settings) => "Ayarlar",
        ("tr", Incognito) => "Gizli mod",
        ("tr", Quit) => "Tucklet'ten çık",
        ("tr", Unlock) => "Tucklet: şifre kasasını aç",
        ("de", Open) => "Tucklet öffnen",
        ("de", Settings) => "Einstellungen",
        ("de", Incognito) => "Inkognito-Modus",
        ("de", Quit) => "Tucklet beenden",
        ("de", Unlock) => "Tucklet: Passwort-Tresor entsperren",
        ("es", Open) => "Abrir Tucklet",
        ("es", Settings) => "Configuración",
        ("es", Incognito) => "Modo incógnito",
        ("es", Quit) => "Salir de Tucklet",
        ("es", Unlock) => "Tucklet: desbloquear la bóveda de contraseñas",
        ("fr", Open) => "Ouvrir Tucklet",
        ("fr", Settings) => "Paramètres",
        ("fr", Incognito) => "Mode incognito",
        ("fr", Quit) => "Quitter Tucklet",
        ("fr", Unlock) => "Tucklet : déverrouiller le coffre de mots de passe",
        ("pt", Open) => "Abrir o Tucklet",
        ("pt", Settings) => "Configurações",
        ("pt", Incognito) => "Modo anônimo",
        ("pt", Quit) => "Sair do Tucklet",
        ("pt", Unlock) => "Tucklet: desbloquear o cofre de senhas",
        ("ru", Open) => "Открыть Tucklet",
        ("ru", Settings) => "Настройки",
        ("ru", Incognito) => "Режим инкогнито",
        ("ru", Quit) => "Выйти из Tucklet",
        ("ru", Unlock) => "Tucklet: открыть хранилище паролей",
        ("zh", Open) => "打开 Tucklet",
        ("zh", Settings) => "设置",
        ("zh", Incognito) => "无痕模式",
        ("zh", Quit) => "退出 Tucklet",
        ("zh", Unlock) => "Tucklet：解锁密码保险库",
        ("ja", Open) => "Tucklet を開く",
        ("ja", Settings) => "設定",
        ("ja", Incognito) => "シークレット モード",
        ("ja", Quit) => "Tucklet を終了",
        ("ja", Unlock) => "Tucklet: パスワード保管庫のロックを解除",
        ("ar", Open) => "فتح Tucklet",
        ("ar", Settings) => "الإعدادات",
        ("ar", Incognito) => "وضع التصفح الخفي",
        ("ar", Quit) => "إنهاء Tucklet",
        ("ar", Unlock) => "Tucklet: فتح خزنة كلمات المرور",
        (_, Open) => "Open Tucklet",
        (_, Settings) => "Settings",
        (_, Incognito) => "Incognito mode",
        (_, Quit) => "Quit Tucklet",
        (_, Unlock) => "Tucklet: unlock the password vault",
    }
}

/// Windows display languages in the user's order, e.g. ["tr-TR", "en-US"].
#[cfg(windows)]
pub fn system_languages() -> Vec<String> {
    use windows::core::PWSTR;
    use windows::Win32::Globalization::{GetUserPreferredUILanguages, MUI_LANGUAGE_NAME};

    let mut count = 0u32;
    let mut len = 0u32;
    if unsafe { GetUserPreferredUILanguages(MUI_LANGUAGE_NAME, &mut count, None, &mut len) }.is_err() || len == 0 {
        return Vec::new();
    }
    let mut buf = vec![0u16; len as usize];
    if unsafe { GetUserPreferredUILanguages(MUI_LANGUAGE_NAME, &mut count, Some(PWSTR(buf.as_mut_ptr())), &mut len) }
        .is_err()
    {
        return Vec::new();
    }
    // Names are separated by NULs and the list ends with two.
    buf.split(|c| *c == 0).filter(|s| !s.is_empty()).map(String::from_utf16_lossy).collect()
}

#[cfg(not(windows))]
pub fn system_languages() -> Vec<String> {
    Vec::new()
}

/// The language to show for a stored setting on this computer.
pub fn current(setting: &str) -> &'static str {
    resolve(setting, &system_languages())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tags_map_to_supported_languages() {
        assert_eq!(known("tr-TR"), Some("tr"));
        assert_eq!(known("zh-Hans-CN"), Some("zh"));
        assert_eq!(known("PT_br"), Some("pt"));
        assert_eq!(known("nl-NL"), None);
        assert_eq!(known(""), None);
    }

    #[test]
    fn auto_follows_windows_then_english() {
        let langs = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert_eq!(resolve("auto", &langs(&["nl-NL", "de-DE"])), "de");
        assert_eq!(resolve("auto", &langs(&["nl-NL"])), "en");
        assert_eq!(resolve("auto", &[]), "en");
        assert_eq!(resolve("ja", &langs(&["tr-TR"])), "ja");
        assert_eq!(resolve("xx", &langs(&["tr-TR"])), "tr");
    }

    #[test]
    fn every_language_has_tray_texts() {
        for l in LANGUAGES {
            for k in [Text::Open, Text::Settings, Text::Incognito, Text::Quit, Text::Unlock] {
                assert!(!text(l, k).is_empty());
            }
        }
        assert_eq!(text("tr", Text::Settings), "Ayarlar");
        assert_eq!(text("nl", Text::Settings), "Settings");
    }
}
