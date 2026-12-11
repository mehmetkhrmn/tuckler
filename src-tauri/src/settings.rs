//! User settings that work today (OQ-77). Stored as strings in the encrypted
//! `settings` table; a missing key means the default.
//!
//! "Start with Windows" is not stored here: the autostart plugin's registry
//! entry is the source of truth.

use serde::{Deserialize, Serialize};

use crate::secret::Sensitivity;
use crate::shortcuts;
use crate::storage::{Result as StoreResult, Store};

const SAVED_TOAST: &str = "saved_toast";
const SKIPPED_TOAST: &str = "skipped_toast";
const MENU_VIEW: &str = "menu_view";
const SHORTCUTS: &str = "shortcuts";
const SECRET_SENSITIVITY: &str = "secret_sensitivity";
const PERSONAL_SECRETS: &str = "personal_secrets";

/// What the shortcut opens: the ring, or a list of recent copies (OQ-78).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum MenuView {
    #[default]
    Ring,
    List,
}

impl MenuView {
    fn as_str(self) -> &'static str {
        match self {
            Self::Ring => "ring",
            Self::List => "list",
        }
    }

    fn parse(s: &str) -> Option<Self> {
        match s {
            "ring" => Some(Self::Ring),
            "list" => Some(Self::List),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Settings {
    /// The "Saved" toast next to the cursor.
    pub saved_toast: bool,
    /// The "Password not saved" warning.
    pub skipped_toast: bool,
    pub menu_view: MenuView,
    /// Secret detector sensitivity (Layer 2).
    pub secret_sensitivity: Sensitivity,
    /// Count card numbers and national ID numbers as secret.
    pub personal_secrets: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            saved_toast: true,
            skipped_toast: true,
            menu_view: MenuView::default(),
            secret_sensitivity: Sensitivity::default(),
            personal_secrets: true,
        }
    }
}

/// One change from the settings screen.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(tag = "key", content = "value", rename_all = "camelCase")]
pub enum Change {
    SavedToast(bool),
    SkippedToast(bool),
    MenuView(MenuView),
    SecretSensitivity(Sensitivity),
    PersonalSecrets(bool),
}

fn flag(store: &Store, key: &str, default: bool) -> StoreResult<bool> {
    Ok(store.setting(key)?.map_or(default, |v| v == "1"))
}

pub fn load(store: &Store) -> StoreResult<Settings> {
    Ok(Settings {
        saved_toast: flag(store, SAVED_TOAST, true)?,
        skipped_toast: flag(store, SKIPPED_TOAST, true)?,
        menu_view: store.setting(MENU_VIEW)?.as_deref().and_then(MenuView::parse).unwrap_or_default(),
        secret_sensitivity: store
            .setting(SECRET_SENSITIVITY)?
            .as_deref()
            .and_then(Sensitivity::parse)
            .unwrap_or_default(),
        personal_secrets: flag(store, PERSONAL_SECRETS, true)?,
    })
}

/// Applies one change at once; there is no Save button (OQ-81).
pub fn apply(store: &Store, change: Change) -> StoreResult<()> {
    let on = |b: bool| if b { "1" } else { "0" };
    match change {
        Change::SavedToast(b) => store.set_setting(SAVED_TOAST, on(b)),
        Change::SkippedToast(b) => store.set_setting(SKIPPED_TOAST, on(b)),
        Change::MenuView(v) => store.set_setting(MENU_VIEW, v.as_str()),
        Change::SecretSensitivity(v) => store.set_setting(SECRET_SENSITIVITY, v.as_str()),
        Change::PersonalSecrets(b) => store.set_setting(PERSONAL_SECRETS, on(b)),
    }
}

/// The shortcut config; a stored value that no longer parses falls back to the defaults.
pub fn shortcut_config(store: &Store) -> StoreResult<shortcuts::Config> {
    Ok(store
        .setting(SHORTCUTS)?
        .and_then(|json| serde_json::from_str(&json).ok())
        .unwrap_or_default())
}

pub fn save_shortcut_config(store: &Store, config: &shortcuts::Config) -> StoreResult<()> {
    let json = serde_json::to_string(config).expect("shortcut config always serializes");
    store.set_setting(SHORTCUTS, &json)
}

/// Shortcuts with the user's changes applied, disabled ones included.
pub fn shortcuts(store: &Store) -> StoreResult<Vec<shortcuts::Shortcut>> {
    Ok(shortcuts::resolve(&shortcut_config(store)?))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shortcuts::{Config, Custom};

    fn store() -> Store {
        Store::open_in_memory(&[2; 32]).unwrap()
    }

    #[test]
    fn defaults_apply_until_changed() {
        let s = store();
        assert_eq!(load(&s).unwrap(), Settings {
                saved_toast: true,
                skipped_toast: true,
                menu_view: MenuView::Ring,
                secret_sensitivity: Sensitivity::Normal,
                personal_secrets: true,
            });
        apply(&s, Change::SavedToast(false)).unwrap();
        apply(&s, Change::MenuView(MenuView::List)).unwrap();
        let now = load(&s).unwrap();
        assert!(!now.saved_toast);
        assert!(now.skipped_toast);
        assert_eq!(now.menu_view, MenuView::List);
    }

    #[test]
    fn changes_come_from_the_ui_as_key_and_value() {
        let c: Change = serde_json::from_str(r#"{"key":"menuView","value":"list"}"#).unwrap();
        assert_eq!(c, Change::MenuView(MenuView::List));
        let c: Change = serde_json::from_str(r#"{"key":"skippedToast","value":false}"#).unwrap();
        assert_eq!(c, Change::SkippedToast(false));
        assert!(serde_json::from_str::<Change>(r#"{"key":"menuView","value":"grid"}"#).is_err());
        let json = serde_json::to_value(load(&store()).unwrap()).unwrap();
        assert_eq!(json["menuView"], "ring");
        assert_eq!(json["savedToast"], true);
    }

    #[test]
    fn shortcut_config_round_trips_and_survives_garbage() {
        let s = store();
        assert_eq!(shortcut_config(&s).unwrap(), Config::default());
        let config = Config { builtins: vec![], custom: vec![Custom { name: "gh".into(), target: "https://github.com".into() }] };
        save_shortcut_config(&s, &config).unwrap();
        assert_eq!(shortcut_config(&s).unwrap(), config);
        assert!(shortcuts(&s).unwrap().iter().any(|x| x.name == "gh"));
        s.set_setting(SHORTCUTS, "not json").unwrap();
        assert_eq!(shortcut_config(&s).unwrap(), Config::default());
    }
}
