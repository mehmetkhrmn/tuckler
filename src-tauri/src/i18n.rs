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
    Projects,
    Snippets,
    Incognito,
    Quit,
    /// Message in the Windows Hello window.
    Unlock,
}

pub fn text(lang: &str, key: Text) -> &'static str {
    use Text::*;
    match (lang, key) {
        ("tr", Open) => "Tuckler'i aç",
        ("tr", Settings) => "Ayarlar",
        ("tr", Projects) => "Projeler",
        ("tr", Snippets) => "Snippetler",
        ("tr", Incognito) => "Gizli mod",
        ("tr", Quit) => "Tuckler'den çık",
        ("tr", Unlock) => "Tuckler: şifre kasasını aç",
        ("de", Open) => "Tuckler öffnen",
        ("de", Settings) => "Einstellungen",
        ("de", Projects) => "Projekte",
        ("de", Snippets) => "Textbausteine",
        ("de", Incognito) => "Inkognito-Modus",
        ("de", Quit) => "Tuckler beenden",
        ("de", Unlock) => "Tuckler: Passwort-Tresor entsperren",
        ("es", Open) => "Abrir Tuckler",
        ("es", Settings) => "Configuración",
        ("es", Projects) => "Proyectos",
        ("es", Snippets) => "Fragmentos",
        ("es", Incognito) => "Modo incógnito",
        ("es", Quit) => "Salir de Tuckler",
        ("es", Unlock) => "Tuckler: desbloquear la bóveda de contraseñas",
        ("fr", Open) => "Ouvrir Tuckler",
        ("fr", Settings) => "Paramètres",
        ("fr", Projects) => "Projets",
        ("fr", Snippets) => "Extraits",
        ("fr", Incognito) => "Mode incognito",
        ("fr", Quit) => "Quitter Tuckler",
        ("fr", Unlock) => "Tuckler : déverrouiller le coffre de mots de passe",
        ("pt", Open) => "Abrir o Tuckler",
        ("pt", Settings) => "Configurações",
        ("pt", Projects) => "Projetos",
        ("pt", Snippets) => "Trechos",
        ("pt", Incognito) => "Modo anônimo",
        ("pt", Quit) => "Sair do Tuckler",
        ("pt", Unlock) => "Tuckler: desbloquear o cofre de senhas",
        ("ru", Open) => "Открыть Tuckler",
        ("ru", Settings) => "Настройки",
        ("ru", Projects) => "Проекты",
        ("ru", Snippets) => "Шаблоны",
        ("ru", Incognito) => "Режим инкогнито",
        ("ru", Quit) => "Выйти из Tuckler",
        ("ru", Unlock) => "Tuckler: открыть хранилище паролей",
        ("zh", Open) => "打开 Tuckler",
        ("zh", Settings) => "设置",
        ("zh", Projects) => "项目",
        ("zh", Snippets) => "片段",
        ("zh", Incognito) => "无痕模式",
        ("zh", Quit) => "退出 Tuckler",
        ("zh", Unlock) => "Tuckler：解锁密码保险库",
        ("ja", Open) => "Tuckler を開く",
        ("ja", Settings) => "設定",
        ("ja", Projects) => "プロジェクト",
        ("ja", Snippets) => "スニペット",
        ("ja", Incognito) => "シークレット モード",
        ("ja", Quit) => "Tuckler を終了",
        ("ja", Unlock) => "Tuckler: パスワード保管庫のロックを解除",
        ("ar", Open) => "فتح Tuckler",
        ("ar", Settings) => "الإعدادات",
        ("ar", Projects) => "المشاريع",
        ("ar", Snippets) => "المقتطفات",
        ("ar", Incognito) => "وضع التصفح الخفي",
        ("ar", Quit) => "إنهاء Tuckler",
        ("ar", Unlock) => "Tuckler: فتح خزنة كلمات المرور",
        (_, Open) => "Open Tuckler",
        (_, Settings) => "Settings",
        (_, Projects) => "Projects",
        (_, Snippets) => "Snippets",
        (_, Incognito) => "Incognito mode",
        (_, Quit) => "Quit Tuckler",
        (_, Unlock) => "Tuckler: unlock the password vault",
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
