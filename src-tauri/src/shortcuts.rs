//! Menüdeki uygulama kısayolları: "calc" yazıp Enter'a basınca Hesap Makinesi açılır.
//!
//! Kısayol yalnızca bir şeyi açar (program, dosya, klasör, web adresi ya da
//! `ms-settings:` gibi Windows adresi); komut satırı çalıştırmaz.
//! Varsayılanlar kapatılabilir, yeniden adlandırılabilir ya da silinebilir; kullanıcı kendi
//! kısayollarını ekleyebilir (OQ-79, OQ-80). Bunlar ayarlarda JSON olarak durur.

use serde::{Deserialize, Serialize};

/// Bir varsayılan kısayol: menüde yazılan ad, gösterilen başlık ve açılacak hedefler.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Builtin {
    /// Menüde yazılan ad, ör. "calc". Küçük harf. Ayarlarda kimlik olarak da kullanılır.
    pub name: &'static str,
    /// Listede gösterilen ad, ör. "Calculator".
    pub title: &'static str,
    /// Sırayla denenen hedefler; ilki açılamazsa bir sonraki denenir.
    pub targets: &'static [&'static str],
}

/// Varsayılan kısayollar (OQ-73).
pub const DEFAULTS: &[Builtin] = &[
    Builtin { name: "calc", title: "Calculator", targets: &["calc.exe"] },
    Builtin { name: "note", title: "Notepad", targets: &["notepad.exe"] },
    Builtin { name: "paint", title: "Paint", targets: &["mspaint.exe"] },
    // Windows Terminal yoksa klasik komut istemi açılır.
    Builtin { name: "cmd", title: "Terminal", targets: &["wt.exe", "cmd.exe"] },
    Builtin { name: "exp", title: "File Explorer", targets: &["explorer.exe"] },
    Builtin { name: "sett", title: "Settings", targets: &["ms-settings:"] },
    Builtin { name: "snip", title: "Snipping Tool", targets: &["ms-screenclip:"] },
];

/// Yalnızca kısayolları listeleyen ön ek.
pub const PREFIX: char = '>';

/// Kısayol adının en fazla karakter sayısı.
const MAX_NAME_CHARS: usize = 20;

/// Bir varsayılanın kullanıcı tarafından değiştirilmiş hâli.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BuiltinOverride {
    /// Hangi varsayılan (`DEFAULTS` içindeki özgün ad).
    pub id: String,
    pub name: String,
    pub enabled: bool,
}

/// Kullanıcının eklediği kısayol.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Custom {
    pub name: String,
    /// Program, dosya, klasör yolu ya da http(s) adresi.
    pub target: String,
}

/// Ayarlarda saklanan kısayol yapılandırması.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Config {
    #[serde(default)]
    pub builtins: Vec<BuiltinOverride>,
    #[serde(default)]
    pub custom: Vec<Custom>,
    /// Silinen varsayılanların özgün adları; listede ve menüde görünmezler,
    /// adları da boşa çıkar. "Varsayılanları geri getir" bu listeyi boşaltır.
    #[serde(default)]
    pub removed: Vec<String>,
}

/// Menünün kullandığı, ayarlar uygulanmış kısayol.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Shortcut {
    pub name: String,
    pub title: String,
    #[serde(skip)]
    pub targets: Vec<String>,
    /// Varsayılansa özgün adı; kullanıcınınkiyse yok.
    pub builtin: Option<&'static str>,
    pub enabled: bool,
    /// Kullanıcı kısayolunun hedefi (ayarlar ekranı için); varsayılanlarda yok.
    pub target: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConfigError {
    InvalidName(String),
    NameTaken(String),
    InvalidTarget(String),
}

impl std::fmt::Display for ConfigError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::InvalidName(n) => {
                write!(f, "\"{n}\": a name is 1-{MAX_NAME_CHARS} letters or digits, without spaces or \">\"")
            }
            Self::NameTaken(n) => write!(f, "\"{n}\" is already used by another shortcut"),
            Self::InvalidTarget(t) => {
                write!(f, "\"{t}\": the target must be a full path to a program, file or folder, or an http(s) address")
            }
        }
    }
}

impl std::error::Error for ConfigError {}

/// Varsayılanlar ve kullanıcınınkiler, ayarlar uygulanmış olarak. Kapalılar da listede.
pub fn resolve(config: &Config) -> Vec<Shortcut> {
    let builtins = DEFAULTS.iter().filter(|b| !config.removed.iter().any(|r| r == b.name)).map(|b| {
        let o = config.builtins.iter().find(|o| o.id == b.name);
        Shortcut {
            name: o.map_or(b.name.to_string(), |o| o.name.clone()),
            title: b.title.to_string(),
            targets: b.targets.iter().map(|t| t.to_string()).collect(),
            builtin: Some(b.name),
            enabled: o.is_none_or(|o| o.enabled),
            target: None,
        }
    });
    let custom = config.custom.iter().map(|c| Shortcut {
        name: c.name.clone(),
        title: title_of(&c.target),
        targets: vec![c.target.clone()],
        builtin: None,
        enabled: true,
        target: Some(c.target.clone()),
    });
    builtins.chain(custom).collect()
}

/// Kullanıcı kısayolunun listede görünen adı: dosya adı ya da web adresinin alanı.
fn title_of(target: &str) -> String {
    if let Some(rest) = target.strip_prefix("https://").or_else(|| target.strip_prefix("http://")) {
        return rest.split('/').next().unwrap_or(rest).to_string();
    }
    let last = target.trim_end_matches(['\\', '/']).rsplit(['\\', '/']).next().unwrap_or(target);
    last.strip_suffix(".exe").or_else(|| last.strip_suffix(".EXE")).unwrap_or(last).to_string()
}

/// Arama kutusundaki yazıya uyan açık kısayollar.
///
/// - `>` ile başlıyorsa: adı geri kalanla başlayan tüm kısayollar (`>` tek başına hepsi).
/// - Değilse: adı yazıyla tam eşleşen kısayol (büyük/küçük harf ve baştaki/sondaki boşluk önemsiz).
pub fn matching(all: &[Shortcut], query: &str) -> Vec<Shortcut> {
    let q = query.trim();
    let enabled = all.iter().filter(|s| s.enabled);
    if let Some(rest) = q.strip_prefix(PREFIX) {
        let rest = rest.trim().to_lowercase();
        return enabled.filter(|s| s.name.to_lowercase().starts_with(&rest)).cloned().collect();
    }
    let q = q.to_lowercase();
    enabled.filter(|s| s.name.to_lowercase() == q).cloned().collect()
}

/// Yazı yalnızca kısayol mu arıyor? O zaman geçmişte arama yapılmaz.
pub fn shortcuts_only(query: &str) -> bool {
    query.trim_start().starts_with(PREFIX)
}

/// Adı verilen açık kısayol.
pub fn find(all: &[Shortcut], name: &str) -> Option<Shortcut> {
    all.iter().find(|s| s.enabled && s.name.eq_ignore_ascii_case(name)).cloned()
}

fn valid_name(name: &str) -> bool {
    let n = name.chars().count();
    (1..=MAX_NAME_CHARS).contains(&n) && name.chars().all(|c| c.is_alphanumeric() || c == '-' || c == '_')
}

/// Hedef biçimce geçerli mi: http(s) adresi ya da tam yol (argümansız).
/// Yolun gerçekten var olup olmadığına çağıran bakar.
pub fn valid_target_form(target: &str) -> bool {
    let t = target.trim();
    if t != target || t.is_empty() || t.contains(['"', '\n', '\r', '\t']) {
        return false;
    }
    if let Some(rest) = t.strip_prefix("https://").or_else(|| t.strip_prefix("http://")) {
        return !rest.is_empty() && !rest.contains(' ');
    }
    // C:\... ya da \\sunucu\...
    let b = t.as_bytes();
    (b.len() >= 3 && b[0].is_ascii_alphabetic() && b[1] == b':' && (b[2] == b'\\' || b[2] == b'/'))
        || t.starts_with("\\\\")
}

/// Yapılandırmayı denetler ve sadeleştirir: adlar küçük harfe iner, varsayılanla
/// aynı kalan değişiklikler atılır. Adlar (kapalılar dahil) benzersiz olmalı.
/// `target_exists`, yol hedeflerinin diskte olup olmadığını söyler.
pub fn validate(config: Config, target_exists: impl Fn(&str) -> bool) -> Result<Config, ConfigError> {
    let mut removed: Vec<String> = Vec::new();
    for r in config.removed {
        if DEFAULTS.iter().any(|b| b.name == r) && !removed.contains(&r) {
            removed.push(r);
        }
    }
    let mut builtins = Vec::new();
    for o in config.builtins {
        let Some(b) = DEFAULTS.iter().find(|b| b.name == o.id) else { continue };
        if removed.contains(&o.id) {
            continue;
        }
        let name = o.name.trim().to_lowercase();
        if !valid_name(&name) {
            return Err(ConfigError::InvalidName(o.name));
        }
        if name != b.name || !o.enabled {
            builtins.push(BuiltinOverride { id: o.id, name, enabled: o.enabled });
        }
    }
    let mut custom = Vec::new();
    for c in config.custom {
        let name = c.name.trim().to_lowercase();
        if !valid_name(&name) {
            return Err(ConfigError::InvalidName(c.name));
        }
        let target = c.target.trim().to_string();
        let is_url = target.starts_with("http://") || target.starts_with("https://");
        if !valid_target_form(&target) || (!is_url && !target_exists(&target)) {
            return Err(ConfigError::InvalidTarget(c.target));
        }
        custom.push(Custom { name, target });
    }
    let clean = Config { builtins, custom, removed };
    let mut seen = std::collections::HashSet::new();
    for s in resolve(&clean) {
        if !seen.insert(s.name.clone()) {
            return Err(ConfigError::NameTaken(s.name));
        }
    }
    Ok(clean)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(v: &[Shortcut]) -> Vec<&str> {
        v.iter().map(|s| s.name.as_str()).collect()
    }

    fn defaults() -> Vec<Shortcut> {
        resolve(&Config::default())
    }

    #[test]
    fn exact_name_matches_regardless_of_case_and_spaces() {
        let all = defaults();
        assert_eq!(names(&matching(&all, " Calc ")), ["calc"]);
        assert!(matching(&all, "cal").is_empty());
        assert!(matching(&all, "calculator").is_empty());
        assert!(matching(&all, "").is_empty());
    }

    #[test]
    fn prefix_lists_shortcuts_by_name_start() {
        let all = defaults();
        assert_eq!(matching(&all, ">").len(), DEFAULTS.len());
        assert_eq!(names(&matching(&all, "> s")), ["sett", "snip"]);
        assert!(matching(&all, ">zzz").is_empty());
        assert!(shortcuts_only("  >c"));
        assert!(!shortcuts_only("calc"));
    }

    #[test]
    fn defaults_are_unique_lowercase_and_never_run_a_shell() {
        let mut n: Vec<_> = DEFAULTS.iter().map(|s| s.name).collect();
        n.sort();
        n.dedup();
        assert_eq!(n.len(), DEFAULTS.len());
        for s in DEFAULTS {
            assert_eq!(s.name, s.name.to_lowercase());
            assert!(!s.targets.is_empty());
            // Kısayol hedefleri argüman taşımaz; "cmd.exe /c ..." gibi bir şey olamaz.
            assert!(s.targets.iter().all(|t| !t.contains(' ')), "{}", s.name);
        }
        let all = defaults();
        assert_eq!(find(&all, "cmd").unwrap().targets, ["wt.exe", "cmd.exe"]);
        assert!(find(&all, "nope").is_none());
    }

    #[test]
    fn renamed_and_disabled_builtins_follow_the_config() {
        let config = Config {
            builtins: vec![
                BuiltinOverride { id: "calc".into(), name: "hesap".into(), enabled: true },
                BuiltinOverride { id: "note".into(), name: "note".into(), enabled: false },
            ],
            custom: vec![Custom { name: "gh".into(), target: "https://github.com/x".into() }],
            removed: vec![],
        };
        let all = resolve(&config);
        assert!(find(&all, "calc").is_none());
        assert_eq!(find(&all, "HESAP").unwrap().targets, ["calc.exe"]);
        assert!(find(&all, "note").is_none(), "disabled shortcuts do not open");
        assert!(matching(&all, ">n").is_empty());
        let gh = find(&all, "gh").unwrap();
        assert_eq!(gh.title, "github.com");
        assert_eq!(gh.targets, ["https://github.com/x"]);
    }

    #[test]
    fn validate_cleans_names_and_drops_no_op_overrides() {
        let config = Config {
            builtins: vec![
                BuiltinOverride { id: "calc".into(), name: " calc ".into(), enabled: true },
                BuiltinOverride { id: "paint".into(), name: "Ciz".into(), enabled: true },
                BuiltinOverride { id: "ghost".into(), name: "x".into(), enabled: true },
            ],
            custom: vec![Custom { name: " Steam ".into(), target: r"C:\Games\steam.exe".into() }],
            removed: vec![],
        };
        let clean = validate(config, |_| true).unwrap();
        assert_eq!(clean.builtins, [BuiltinOverride { id: "paint".into(), name: "ciz".into(), enabled: true }]);
        assert_eq!(clean.custom[0].name, "steam");
        assert_eq!(resolve(&clean).iter().find(|s| s.name == "steam").unwrap().title, "steam");
    }

    #[test]
    fn validate_rejects_taken_names_bad_names_and_bad_targets() {
        let custom = |name: &str, target: &str| Config {
            builtins: vec![],
            custom: vec![Custom { name: name.into(), target: target.into() }],
            removed: vec![],
        };
        let ok = |_: &str| true;
        assert_eq!(validate(custom("Calc", "https://a.b"), ok), Err(ConfigError::NameTaken("calc".into())));
        assert!(matches!(validate(custom("two words", "https://a.b"), ok), Err(ConfigError::InvalidName(_))));
        assert!(matches!(validate(custom(">x", "https://a.b"), ok), Err(ConfigError::InvalidName(_))));
        assert!(matches!(validate(custom("x", "cmd.exe /c del"), ok), Err(ConfigError::InvalidTarget(_))));
        assert!(matches!(validate(custom("x", "notepad.exe"), ok), Err(ConfigError::InvalidTarget(_))));
        assert!(matches!(validate(custom("x", r"C:\nope.exe"), |_| false), Err(ConfigError::InvalidTarget(_))));
        // A disabled builtin keeps its name: a custom shortcut cannot take it.
        let taken = Config {
            builtins: vec![BuiltinOverride { id: "note".into(), name: "note".into(), enabled: false }],
            custom: vec![Custom { name: "note".into(), target: "https://a.b".into() }],
            removed: vec![],
        };
        assert!(matches!(validate(taken, ok), Err(ConfigError::NameTaken(_))));
        assert!(validate(custom("docs", r"\\server\share\docs"), ok).is_ok());
    }

    #[test]
    fn removed_builtins_disappear_and_free_their_name() {
        let config = Config {
            builtins: vec![BuiltinOverride { id: "note".into(), name: "defter".into(), enabled: false }],
            custom: vec![Custom { name: "note".into(), target: "https://a.b".into() }],
            removed: vec!["note".into(), "note".into(), "ghost".into()],
        };
        let clean = validate(config, |_| true).unwrap();
        assert_eq!(clean.removed, ["note"], "unknown and repeated ids are dropped");
        assert!(clean.builtins.is_empty(), "a removed builtin keeps no override");
        let all = resolve(&clean);
        assert!(all.iter().all(|s| s.builtin != Some("note")));
        assert_eq!(find(&all, "note").unwrap().targets, ["https://a.b"], "the name is free again");
        // Geri getirince varsayılan adıyla döner.
        let back = resolve(&Config { removed: vec![], ..clean });
        assert_eq!(back.iter().filter(|s| s.builtin.is_some()).count(), DEFAULTS.len());
    }
}
