//! Kullanıcı kategorileri: kurallar (OQ-82) ve örnekten öneri (OQ-83).
//!
//! Kural: kaynak uygulama listesi verilmişse kopya onlardan birinden gelmeli;
//! anahtar kelime ya da düzenli ifade verilmişse içerik birine uymalı.
//! En az bir koşul gerekir. Hepsi yereldir.

use std::collections::HashSet;

use regex::{Regex, RegexBuilder};
use serde::{Deserialize, Serialize};

/// Ayarlarda ve ekranda kullanılan kategori tanımı.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UserCategory {
    /// 0: henüz kaydedilmemiş.
    #[serde(default)]
    pub id: i64,
    pub name: String,
    #[serde(default)]
    pub keywords: Vec<String>,
    /// Kaynak uygulamaların exe adları, ör. "slack.exe" ya da "slack".
    #[serde(default)]
    pub apps: Vec<String>,
    #[serde(default)]
    pub pattern: Option<String>,
}

const MAX_NAME_CHARS: usize = 40;
const MAX_PATTERN_CHARS: usize = 300;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RuleError {
    InvalidName,
    NoCondition,
    BadPattern(String),
}

impl std::fmt::Display for RuleError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::InvalidName => write!(f, "A category name is 1-{MAX_NAME_CHARS} characters"),
            Self::NoCondition => write!(f, "Give at least one keyword, app or pattern"),
            Self::BadPattern(e) => write!(f, "The pattern is not valid: {e}"),
        }
    }
}

impl std::error::Error for RuleError {}

/// Uygulama adını karşılaştırma biçimine getirir: yolsuz, küçük harf, ".exe"siz.
pub fn app_key(app: &str) -> String {
    let name = app.trim().rsplit(['\\', '/']).next().unwrap_or(app).to_lowercase();
    name.strip_suffix(".exe").map(str::to_string).unwrap_or(name)
}

impl UserCategory {
    /// Boşlukları kırpar, boş ve yinelenen girdileri atar.
    pub fn cleaned(mut self) -> Self {
        self.name = self.name.trim().to_string();
        let mut seen = HashSet::new();
        self.keywords = self
            .keywords
            .iter()
            .map(|k| k.trim().to_string())
            .filter(|k| !k.is_empty() && seen.insert(k.to_lowercase()))
            .collect();
        let mut seen = HashSet::new();
        self.apps = self
            .apps
            .iter()
            .map(|a| a.trim().to_string())
            .filter(|a| !a.is_empty() && seen.insert(app_key(a)))
            .collect();
        self.pattern = self.pattern.map(|p| p.trim().to_string()).filter(|p| !p.is_empty());
        self
    }
}

/// Derlenmiş kural.
#[derive(Debug)]
pub struct Rule {
    keywords: Vec<String>,
    apps: Vec<String>,
    pattern: Option<Regex>,
}

impl Rule {
    pub fn compile(c: &UserCategory) -> Result<Rule, RuleError> {
        let n = c.name.trim().chars().count();
        if n == 0 || n > MAX_NAME_CHARS {
            return Err(RuleError::InvalidName);
        }
        let pattern = match c.pattern.as_deref().map(str::trim).filter(|p| !p.is_empty()) {
            Some(p) if p.chars().count() > MAX_PATTERN_CHARS => {
                return Err(RuleError::BadPattern(format!("longer than {MAX_PATTERN_CHARS} characters")));
            }
            // regex crate doğrusal zamanlıdır; boyut sınırı derlemeyi de sınırlar.
            Some(p) => Some(
                RegexBuilder::new(p)
                    .size_limit(1 << 20)
                    .build()
                    .map_err(|e| RuleError::BadPattern(e.to_string()))?,
            ),
            None => None,
        };
        let keywords: Vec<String> =
            c.keywords.iter().map(|k| k.trim().to_lowercase()).filter(|k| !k.is_empty()).collect();
        let apps: Vec<String> = c.apps.iter().map(|a| app_key(a)).filter(|a| !a.is_empty()).collect();
        if keywords.is_empty() && apps.is_empty() && pattern.is_none() {
            return Err(RuleError::NoCondition);
        }
        Ok(Rule { keywords, apps, pattern })
    }

    /// `text`: düz metin ya da dosya yolları; resimlerde yok.
    pub fn matches(&self, text: Option<&str>, source_app: Option<&str>) -> bool {
        if !self.apps.is_empty() {
            let Some(app) = source_app.map(app_key) else { return false };
            if !self.apps.contains(&app) {
                return false;
            }
        }
        if self.keywords.is_empty() && self.pattern.is_none() {
            return true;
        }
        let Some(text) = text else { return false };
        let lower = text.to_lowercase();
        self.keywords.iter().any(|k| lower.contains(k.as_str()))
            || self.pattern.as_ref().is_some_and(|p| p.is_match(text))
    }
}

/// Benzerlik için kelimeler: 3+ harf/rakam, küçük harf.
pub fn tokens(text: &str) -> HashSet<String> {
    text.split(|c: char| !c.is_alphanumeric())
        .filter(|w| w.chars().count() >= 3)
        .map(str::to_lowercase)
        .collect()
}

/// İki kopya birbirine benziyor mu: en az 2 ortak kelime ve ortak kelimeler
/// kısa olanın kelimelerinin en az yarısı.
pub fn similar(a: &HashSet<String>, b: &HashSet<String>) -> bool {
    let shared = a.intersection(b).count();
    let smaller = a.len().min(b.len());
    shared >= 2 && shared * 2 >= smaller
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cat(keywords: &[&str], apps: &[&str], pattern: Option<&str>) -> UserCategory {
        UserCategory {
            id: 0,
            name: "Work".into(),
            keywords: keywords.iter().map(|s| s.to_string()).collect(),
            apps: apps.iter().map(|s| s.to_string()).collect(),
            pattern: pattern.map(str::to_string),
        }
    }

    #[test]
    fn keywords_match_case_insensitively() {
        let r = Rule::compile(&cat(&["Fatura"], &[], None)).unwrap();
        assert!(r.matches(Some("Ekim FATURASI ektedir"), None));
        assert!(!r.matches(Some("selam"), None));
        assert!(!r.matches(None, None), "images have no text");
    }

    #[test]
    fn apps_restrict_and_can_stand_alone() {
        let only_app = Rule::compile(&cat(&[], &["Slack.exe"], None)).unwrap();
        assert!(only_app.matches(Some("anything"), Some(r"C:\Apps\slack.exe")));
        assert!(only_app.matches(None, Some("slack")));
        assert!(!only_app.matches(Some("anything"), Some("chrome.exe")));
        assert!(!only_app.matches(Some("anything"), None));
        let both = Rule::compile(&cat(&["deploy"], &["slack"], None)).unwrap();
        assert!(both.matches(Some("deploy done"), Some("slack.exe")));
        assert!(!both.matches(Some("deploy done"), Some("chrome.exe")));
        assert!(!both.matches(Some("lunch"), Some("slack.exe")));
    }

    #[test]
    fn pattern_matches_and_bad_rules_are_refused() {
        let r = Rule::compile(&cat(&[], &[], Some(r"^JIRA-\d+$"))).unwrap();
        assert!(r.matches(Some("JIRA-142"), None));
        assert!(!r.matches(Some("see JIRA-142"), None));
        assert!(matches!(Rule::compile(&cat(&[], &[], Some("(unclosed"))), Err(RuleError::BadPattern(_))));
        assert_eq!(Rule::compile(&cat(&[" "], &[], Some(" "))).unwrap_err(), RuleError::NoCondition);
        let mut nameless = cat(&["x"], &[], None);
        nameless.name = "  ".into();
        assert_eq!(Rule::compile(&nameless).unwrap_err(), RuleError::InvalidName);
    }

    #[test]
    fn cleaned_drops_blanks_and_duplicates() {
        let c = UserCategory {
            id: 0,
            name: " Work ".into(),
            keywords: vec!["a".into(), " A ".into(), "".into(), "b".into()],
            apps: vec!["slack.exe".into(), "Slack".into()],
            pattern: Some("  ".into()),
        }
        .cleaned();
        assert_eq!(c.name, "Work");
        assert_eq!(c.keywords, ["a", "b"]);
        assert_eq!(c.apps, ["slack.exe"]);
        assert_eq!(c.pattern, None);
    }

    #[test]
    fn similar_texts_share_most_words() {
        let a = tokens("Sprint planning notes for team Alpha");
        let b = tokens("planning notes, team Alpha, sprint 14");
        let c = tokens("grocery list: milk eggs bread");
        assert!(similar(&a, &b));
        assert!(!similar(&a, &c));
        assert!(!similar(&tokens("ok"), &tokens("ok")), "needs at least two shared words");
    }
}
