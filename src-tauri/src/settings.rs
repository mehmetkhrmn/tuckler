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
const MENU_POSITION: &str = "menu_position";
const SHORTCUTS: &str = "shortcuts";
const SECRET_SENSITIVITY: &str = "secret_sensitivity";
const PERSONAL_SECRETS: &str = "personal_secrets";
const HIDE_FROM_CAPTURE: &str = "hide_from_capture";
const LANGUAGE: &str = "language";
const MENU_HOTKEY: &str = "menu_hotkey";
const INCOGNITO_HOTKEY: &str = "incognito_hotkey";
const EXCLUDED_APPS: &str = "excluded_apps";
const SENSITIVE_LIFETIME: &str = "sensitive_lifetime";
const AUTO_PASTE: &str = "auto_paste";
const PLAIN_PASTE: &str = "plain_paste";
const FUZZY_SEARCH: &str = "fuzzy_search";
const CLEAN_LINKS: &str = "clean_links";
const PLAIN_APPS: &str = "plain_apps";
const PASTE_NTH: &str = "paste_nth";
const RELATED_OFF: &str = "related_off";
const LOOK: &str = "look";
const MOTION: &str = "motion";
const RING_DECOR: &str = "ring_decor";
const TUTORIAL_SEEN: &str = "tutorial_seen";
const SCREENSHOT_TOOL: &str = "screenshot_tool";
const LOOK_COLORS: &str = "look_colors";
const DISK_QUOTA_MB: &str = "disk_quota_mb";
const VAULT_ENABLED: &str = "vault_enabled";
const VAULT_FORM: &str = "vault_form";
const VAULT_UNLOCK: &str = "vault_unlock";
/// Tuckler PIN'inin tuzlu özeti (Windows Hello yoksa kasayı açar).
pub const VAULT_PIN: &str = "vault_pin";

/// Quota choices on the settings screen, in MB; 0 means unlimited.
pub const QUOTA_CHOICES_MB: [u32; 5] = [0, 100, 500, 1024, 5120];

/// Smallest and largest custom quota in MB; a tiny quota would delete almost everything.
pub const QUOTA_MIN_MB: u32 = 10;
pub const QUOTA_MAX_MB: u32 = 1024 * 1024;

/// A quota as stored: 0 stays unlimited, anything else is kept within the bounds.
pub fn clamp_quota(mb: u32) -> u32 {
    if mb == 0 { 0 } else { mb.clamp(QUOTA_MIN_MB, QUOTA_MAX_MB) }
}

/// How long items saved with "Save anyway" are kept.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Lifetime {
    Hour,
    Day,
    #[default]
    TwoDays,
    Week,
    Never,
}

impl Lifetime {
    const ALL: [Self; 5] = [Self::Hour, Self::Day, Self::TwoDays, Self::Week, Self::Never];

    fn as_str(self) -> &'static str {
        match self {
            Self::Hour => "hour",
            Self::Day => "day",
            Self::TwoDays => "twoDays",
            Self::Week => "week",
            Self::Never => "never",
        }
    }

    fn parse(s: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|v| v.as_str() == s)
    }

    /// `None`: never deleted.
    pub fn duration(self) -> Option<std::time::Duration> {
        let hour = std::time::Duration::from_secs(3600);
        match self {
            Self::Hour => Some(hour),
            Self::Day => Some(hour * 24),
            Self::TwoDays => Some(hour * 48),
            Self::Week => Some(hour * 24 * 7),
            Self::Never => None,
        }
    }
}

/// Excluded app names in the form the watcher reports, e.g. "keepass" for KeePass.exe.
fn clean_apps(apps: Vec<String>) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for a in apps.iter().map(|a| crate::user_category::app_key(a)) {
        if !a.is_empty() && !out.contains(&a) {
            out.push(a);
        }
    }
    out
}

/// Bu uygulamaya yapıştırılan kopya düz metin olur mu (`app`: hedef pencerenin uygulaması).
pub fn plain_for(settings: &Settings, app: Option<&str>) -> bool {
    app.is_some_and(|a| settings.plain_apps.contains(&crate::user_category::app_key(a)))
}

/// Copies from these apps are never saved.
pub fn is_excluded(settings: &Settings, source_app: Option<&str>) -> bool {
    source_app.is_some_and(|app| settings.excluded_apps.contains(&crate::user_category::app_key(app)))
}

/// What the shortcut opens: the ring, or a list of recent copies (OQ-78).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum MenuView {
    #[default]
    Ring,
    List,
}

/// How the windows look. Glass: translucent surfaces over the Windows blur. Black: pure
/// black, high contrast. Brutal: neo-brutalism (thick borders, hard shadows, bold colour).
/// Clay: soft pastel, puffy shapes. Terminal: green phosphor on black, monospace. Aurora:
/// vivid gradient behind soft white cards. Paper: cream paper, serif headings, red accent.
/// Anime: pastel sakura colours, two original characters beside the menu ring. All of
/// these have short animations; Classic is the first look, without motion.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Look {
    #[default]
    Glass,
    Black,
    Brutal,
    Clay,
    Terminal,
    Aurora,
    Paper,
    Anime,
    /// Arcade: 80'ler atari oyunu gibi piksel görünüm (koyu mor zemin, neon renkler, tarama çizgileri).
    Pixel,
    /// Blocks: blok inşa oyunu havası (toprak, tahta, taş, çimen dokuları).
    Blocks,
    Classic,
}

/// Halkada Ctrl+S ile açılan ekran görüntüsü aracı.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ScreenshotTool {
    /// Tuckler'ın kendi aracı: bölge seçme, sansür, kalem (snip.rs).
    #[default]
    Tuckler,
    /// Windows'un Ekran Alıntısı Aracı (`ms-screenclip:`).
    Windows,
}

impl ScreenshotTool {
    fn as_str(self) -> &'static str {
        match self {
            Self::Tuckler => "tuckler",
            Self::Windows => "windows",
        }
    }

    fn parse(s: &str) -> Option<Self> {
        match s {
            "tuckler" => Some(Self::Tuckler),
            "windows" => Some(Self::Windows),
            _ => None,
        }
    }
}

impl Look {
    /// Rengi seçilebilen görünümler. Cam ve Klasik Windows'un vurgu rengini izler,
    /// Blocks'un çimen ve toprak renkleri görünümün kendisi.
    pub fn tintable(self) -> bool {
        !matches!(self, Self::Glass | Self::Classic | Self::Blocks)
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Glass => "glass",
            Self::Black => "black",
            Self::Brutal => "brutal",
            Self::Clay => "clay",
            Self::Terminal => "terminal",
            Self::Aurora => "aurora",
            Self::Paper => "paper",
            Self::Anime => "anime",
            Self::Pixel => "pixel",
            Self::Blocks => "blocks",
            Self::Classic => "classic",
        }
    }

    fn parse(s: &str) -> Option<Self> {
        match s {
            // "modern": Cam'dan önceki adı; kaydedilmiş değer Cam olarak okunur.
            "glass" | "modern" => Some(Self::Glass),
            "black" => Some(Self::Black),
            "brutal" => Some(Self::Brutal),
            "clay" => Some(Self::Clay),
            "terminal" => Some(Self::Terminal),
            "aurora" => Some(Self::Aurora),
            "paper" => Some(Self::Paper),
            "anime" => Some(Self::Anime),
            "pixel" => Some(Self::Pixel),
            "blocks" => Some(Self::Blocks),
            "classic" => Some(Self::Classic),
            _ => None,
        }
    }
}

/// Animation style: what kind of movement panels, rows, the ring and the toast make,
/// not only how fast. Each look offers its own few styles (the list lives in the
/// interface, `src/lib/motion.ts`); Auto takes the look's first style, and a style the
/// current look does not offer falls back to that too. Off has no movement.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Motion {
    #[default]
    Auto,
    Slide,
    Blur,
    Pop,
    Spin,
    Drop,
    Glitch,
    Type,
    Slam,
    Flip,
    Sparkle,
    Glow,
    Squish,
    /// 8-bit (Arcade): sprite gibi kademeli büyüyüp yerine oturur.
    Bit,
    Off,
}

impl Motion {
    pub const ALL: [Motion; 15] = [Self::Auto, Self::Slide, Self::Blur, Self::Pop, Self::Spin, Self::Drop, Self::Glitch, Self::Type, Self::Slam, Self::Flip, Self::Sparkle, Self::Glow, Self::Squish, Self::Bit, Self::Off];

    fn as_str(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Slide => "slide",
            Self::Blur => "blur",
            Self::Pop => "pop",
            Self::Spin => "spin",
            Self::Drop => "drop",
            Self::Glitch => "glitch",
            Self::Type => "type",
            Self::Slam => "slam",
            Self::Flip => "flip",
            Self::Sparkle => "sparkle",
            Self::Glow => "glow",
            Self::Squish => "squish",
            Self::Bit => "bit",
            Self::Off => "off",
        }
    }

    fn parse(s: &str) -> Option<Self> {
        match s {
            "auto" => Some(Self::Auto),
            "slide" => Some(Self::Slide),
            "blur" => Some(Self::Blur),
            "pop" => Some(Self::Pop),
            "spin" => Some(Self::Spin),
            "drop" => Some(Self::Drop),
            "glitch" => Some(Self::Glitch),
            "type" => Some(Self::Type),
            "slam" => Some(Self::Slam),
            "flip" => Some(Self::Flip),
            "sparkle" => Some(Self::Sparkle),
            "glow" => Some(Self::Glow),
            "bit" => Some(Self::Bit),
            "squish" => Some(Self::Squish),
            "off" => Some(Self::Off),
            _ => None,
        }
    }
}

/// Where the menu opens: next to the cursor, or the center of the screen under the cursor.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum MenuPosition {
    #[default]
    Cursor,
    Center,
}

impl MenuPosition {
    fn as_str(self) -> &'static str {
        match self {
            Self::Cursor => "cursor",
            Self::Center => "center",
        }
    }

    fn parse(s: &str) -> Option<Self> {
        match s {
            "cursor" => Some(Self::Cursor),
            "center" => Some(Self::Center),
            _ => None,
        }
    }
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
    pub menu_position: MenuPosition,
    /// Secret detector sensitivity (Layer 2).
    pub secret_sensitivity: Sensitivity,
    /// Count card numbers and national ID numbers as secret.
    pub personal_secrets: bool,
    /// Apps whose copies are never saved; empty at first (no question at first launch).
    pub excluded_apps: Vec<String>,
    pub sensitive_lifetime: Lifetime,
    /// Choosing a copy in the menu pastes it into the app (otherwise it only goes to the clipboard).
    pub auto_paste: bool,
    /// Paste as plain text by default; Shift picks the other form.
    pub plain_paste: bool,
    /// Search also finds copies with typos and missing letters.
    pub fuzzy_search: bool,
    /// Copying or pasting a link drops tracking parameters (utm_…, fbclid…).
    pub clean_links: bool,
    /// Bu uygulamalara her zaman düz metin yapıştırılır (varsayılan biçim ne olursa olsun).
    pub plain_apps: Vec<String>,
    /// Kendiliğinden kurulmayan "related" türleri (`relate::LinkKind::as_str`); boş = hepsi açık.
    pub related_off: Vec<String>,
    pub look: Look,
    pub motion: Motion,
    /// Halka menünün dilimleri ve ortası görünümün deseniyle dolar.
    pub ring_decor: bool,
    /// Görünüm başına seçilen vurgu rengi (`#rrggbb`); olmayan görünüm kendi rengini kullanır.
    pub look_colors: std::collections::BTreeMap<String, String>,
    pub screenshot_tool: ScreenshotTool,
    /// Total size limit for saved copies in MB; 0 = unlimited.
    pub disk_quota_mb: u32,
    pub vault_enabled: bool,
    pub vault_form: crate::vault::VaultForm,
    /// How long one Windows Hello / PIN check lasts.
    pub vault_unlock: crate::vault::UnlockFor,
    /// Tuckler's windows are left out of screenshots, recordings and screen sharing.
    pub hide_from_capture: bool,
    /// İlk açılıştaki kısa tanıtım görüldü ya da geçildi (Ayarlar'dan yeniden açılır).
    pub tutorial_seen: bool,
    /// Interface language: "auto" (Windows display language) or a code from `i18n::LANGUAGES`.
    pub language: String,
    /// Menu and incognito shortcuts (OQ-98); sent to the UI as labels by lib.rs.
    #[serde(skip)]
    pub hotkeys: crate::hotkey::Bindings,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            saved_toast: true,
            skipped_toast: true,
            menu_view: MenuView::default(),
            menu_position: MenuPosition::default(),
            secret_sensitivity: Sensitivity::default(),
            personal_secrets: true,
            excluded_apps: Vec::new(),
            sensitive_lifetime: Lifetime::default(),
            auto_paste: true,
            plain_paste: false,
            fuzzy_search: true,
            clean_links: true,
            plain_apps: Vec::new(),
            related_off: Vec::new(),
            look: Look::default(),
            motion: Motion::default(),
            ring_decor: true,
            look_colors: Default::default(),
            screenshot_tool: ScreenshotTool::Tuckler,
            disk_quota_mb: 0,
            vault_enabled: false,
            vault_form: crate::vault::VaultForm::default(),
            vault_unlock: crate::vault::UnlockFor::default(),
            hide_from_capture: true,
            tutorial_seen: false,
            language: crate::i18n::AUTO.into(),
            hotkeys: crate::hotkey::Bindings::default(),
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
    MenuPosition(MenuPosition),
    SecretSensitivity(Sensitivity),
    PersonalSecrets(bool),
    ExcludedApps(Vec<String>),
    SensitiveLifetime(Lifetime),
    AutoPaste(bool),
    PlainPaste(bool),
    FuzzySearch(bool),
    CleanLinks(bool),
    PlainApps(Vec<String>),
    PasteNth(bool),
    /// Kapalı "related" türlerinin tam listesi.
    RelatedOff(Vec<String>),
    Look(Look),
    Motion(Motion),
    RingDecor(bool),
    /// Bir görünümün rengi; `color` boşsa görünüm kendi rengine döner.
    LookColor(LookColor),
    ScreenshotTool(ScreenshotTool),
    DiskQuotaMb(u32),
    VaultEnabled(bool),
    VaultForm(crate::vault::VaultForm),
    VaultUnlock(crate::vault::UnlockFor),
    HideFromCapture(bool),
    TutorialSeen(bool),
    Language(String),
    /// Encoded `hotkey::Binding` ("mods:3", "double:1", "combo:3:90").
    MenuHotkey(String),
    IncognitoHotkey(String),
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct LookColor {
    pub look: Look,
    pub color: Option<String>,
}

/// `#rrggbb` biçimindeki rengi küçük harfe çevirir; başka biçim kabul edilmez.
pub fn clean_color(color: &str) -> Option<String> {
    let c = color.trim();
    let hex = c.strip_prefix('#')?;
    (hex.len() == 6 && hex.chars().all(|ch| ch.is_ascii_hexdigit())).then(|| format!("#{}", hex.to_ascii_lowercase()))
}

/// Görünümün seçilmiş rengi, `0xRRGGBB` olarak (çerçeve için).
pub fn tint(settings: &Settings) -> Option<u32> {
    let c = settings.look_colors.get(settings.look.as_str())?;
    u32::from_str_radix(c.strip_prefix('#')?, 16).ok()
}

fn load_look_colors(store: &Store) -> StoreResult<std::collections::BTreeMap<String, String>> {
    let map: std::collections::BTreeMap<String, String> =
        store.setting(LOOK_COLORS)?.and_then(|v| serde_json::from_str(&v).ok()).unwrap_or_default();
    Ok(map
        .into_iter()
        .filter_map(|(look, color)| {
            let look = Look::parse(&look).filter(|l| l.tintable())?;
            Some((look.as_str().to_string(), clean_color(&color)?))
        })
        .collect())
}

fn flag(store: &Store, key: &str, default: bool) -> StoreResult<bool> {
    Ok(store.setting(key)?.map_or(default, |v| v == "1"))
}

/// "Related" types turned off in settings; unknown and manual names are dropped.
pub fn related_off(store: &Store) -> StoreResult<Vec<crate::relate::LinkKind>> {
    Ok(clean_related_off(store.setting(RELATED_OFF)?.and_then(|v| serde_json::from_str(&v).ok()).unwrap_or_default()))
}

fn clean_related_off(names: Vec<String>) -> Vec<crate::relate::LinkKind> {
    crate::relate::LinkKind::AUTO.into_iter().filter(|k| names.iter().any(|n| n == k.as_str())).collect()
}

/// Only the fuzzy search switch; read on every search, so not the whole settings.
pub fn fuzzy_search(store: &Store) -> StoreResult<bool> {
    flag(store, FUZZY_SEARCH, true)
}

/// Only the link cleaning switch; read on every copy and paste of a link.
pub fn clean_links(store: &Store) -> StoreResult<bool> {
    flag(store, CLEAN_LINKS, true)
}

pub fn load(store: &Store) -> StoreResult<Settings> {
    Ok(Settings {
        saved_toast: flag(store, SAVED_TOAST, true)?,
        skipped_toast: flag(store, SKIPPED_TOAST, true)?,
        menu_view: store.setting(MENU_VIEW)?.as_deref().and_then(MenuView::parse).unwrap_or_default(),
        menu_position: store.setting(MENU_POSITION)?.as_deref().and_then(MenuPosition::parse).unwrap_or_default(),
        secret_sensitivity: store
            .setting(SECRET_SENSITIVITY)?
            .as_deref()
            .and_then(Sensitivity::parse)
            .unwrap_or_default(),
        personal_secrets: flag(store, PERSONAL_SECRETS, true)?,
        excluded_apps: store
            .setting(EXCLUDED_APPS)?
            .and_then(|v| serde_json::from_str(&v).ok())
            .map(clean_apps)
            .unwrap_or_default(),
        sensitive_lifetime: store
            .setting(SENSITIVE_LIFETIME)?
            .as_deref()
            .and_then(Lifetime::parse)
            .unwrap_or_default(),
        auto_paste: flag(store, AUTO_PASTE, true)?,
        plain_paste: flag(store, PLAIN_PASTE, false)?,
        fuzzy_search: fuzzy_search(store)?,
        clean_links: clean_links(store)?,
        plain_apps: store
            .setting(PLAIN_APPS)?
            .and_then(|v| serde_json::from_str(&v).ok())
            .map(clean_apps)
            .unwrap_or_default(),
        related_off: related_off(store)?.into_iter().map(|k| k.as_str().to_string()).collect(),
        look: store.setting(LOOK)?.as_deref().and_then(Look::parse).unwrap_or_default(),
        motion: store.setting(MOTION)?.as_deref().and_then(Motion::parse).unwrap_or_default(),
        ring_decor: flag(store, RING_DECOR, true)?,
        look_colors: load_look_colors(store)?,
        screenshot_tool: store
            .setting(SCREENSHOT_TOOL)?
            .as_deref()
            .and_then(ScreenshotTool::parse)
            .unwrap_or_default(),
        disk_quota_mb: store.setting(DISK_QUOTA_MB)?.and_then(|v| v.parse().ok()).unwrap_or(0),
        vault_enabled: flag(store, VAULT_ENABLED, false)?,
        vault_form: store.setting(VAULT_FORM)?.as_deref().and_then(crate::vault::VaultForm::parse).unwrap_or_default(),
        vault_unlock: store.setting(VAULT_UNLOCK)?.as_deref().and_then(crate::vault::UnlockFor::parse).unwrap_or_default(),
        hide_from_capture: flag(store, HIDE_FROM_CAPTURE, true)?,
        tutorial_seen: flag(store, TUTORIAL_SEEN, false)?,
        language: crate::i18n::normalize(store.setting(LANGUAGE)?.as_deref().unwrap_or("")).into(),
        hotkeys: load_hotkeys(store)?,
    })
}

fn stored_binding(store: &Store, key: &str) -> StoreResult<Option<crate::hotkey::Binding>> {
    Ok(store
        .setting(key)?
        .as_deref()
        .and_then(crate::hotkey::Binding::parse)
        .filter(|b| b.check().is_ok()))
}

fn load_hotkeys(store: &Store) -> StoreResult<crate::hotkey::Bindings> {
    let default = crate::hotkey::Bindings::default();
    let menu = stored_binding(store, MENU_HOTKEY)?.unwrap_or(default.menu);
    let mut incognito = stored_binding(store, INCOGNITO_HOTKEY)?.unwrap_or(default.incognito);
    if incognito == menu {
        // Bozuk bir kayıt iki kısayolu aynı yaptıysa menü kazanır.
        incognito = if menu == default.incognito { default.menu } else { default.incognito };
    }
    Ok(crate::hotkey::Bindings { menu, incognito, paste_nth: flag(store, PASTE_NTH, true)? })
}

/// Checks a shortcut change before it is applied. The error is English text
/// the UI translates.
pub fn check_change(store: &Store, change: &Change) -> Result<(), String> {
    let current = load_hotkeys(store).map_err(|e| e.to_string())?;
    let (code, other) = match change {
        Change::MenuHotkey(c) => (c, current.incognito),
        Change::IncognitoHotkey(c) => (c, current.menu),
        _ => return Ok(()),
    };
    let binding = crate::hotkey::Binding::parse(code).ok_or("This key cannot be used")?;
    binding.check()?;
    if binding == other {
        return Err("The menu and incognito shortcuts must be different".into());
    }
    Ok(())
}

/// Applies one change at once; there is no Save button (OQ-81).
pub fn apply(store: &Store, change: Change) -> StoreResult<()> {
    let on = |b: bool| if b { "1" } else { "0" };
    match change {
        Change::SavedToast(b) => store.set_setting(SAVED_TOAST, on(b)),
        Change::SkippedToast(b) => store.set_setting(SKIPPED_TOAST, on(b)),
        Change::MenuView(v) => store.set_setting(MENU_VIEW, v.as_str()),
        Change::MenuPosition(p) => store.set_setting(MENU_POSITION, p.as_str()),
        Change::SecretSensitivity(v) => store.set_setting(SECRET_SENSITIVITY, v.as_str()),
        Change::PersonalSecrets(b) => store.set_setting(PERSONAL_SECRETS, on(b)),
        Change::ExcludedApps(apps) => {
            let json = serde_json::to_string(&clean_apps(apps)).unwrap_or_else(|_| "[]".into());
            store.set_setting(EXCLUDED_APPS, &json)
        }
        Change::SensitiveLifetime(l) => store.set_setting(SENSITIVE_LIFETIME, l.as_str()),
        Change::AutoPaste(b) => store.set_setting(AUTO_PASTE, on(b)),
        Change::FuzzySearch(b) => store.set_setting(FUZZY_SEARCH, on(b)),
        Change::CleanLinks(b) => store.set_setting(CLEAN_LINKS, on(b)),
        Change::PlainApps(apps) => {
            let json = serde_json::to_string(&clean_apps(apps)).unwrap_or_else(|_| "[]".into());
            store.set_setting(PLAIN_APPS, &json)
        }
        Change::PasteNth(b) => store.set_setting(PASTE_NTH, on(b)),
        Change::RelatedOff(names) => {
            let names: Vec<&str> = clean_related_off(names).into_iter().map(|k| k.as_str()).collect();
            store.set_setting(RELATED_OFF, &serde_json::to_string(&names).unwrap_or_else(|_| "[]".into()))
        }
        Change::Look(l) => store.set_setting(LOOK, l.as_str()),
        Change::Motion(m) => store.set_setting(MOTION, m.as_str()),
        Change::RingDecor(b) => store.set_setting(RING_DECOR, on(b)),
        Change::ScreenshotTool(t) => store.set_setting(SCREENSHOT_TOOL, t.as_str()),
        Change::LookColor(LookColor { look, color }) => {
            let mut map = load_look_colors(store)?;
            match color.as_deref().and_then(clean_color).filter(|_| look.tintable()) {
                Some(c) => map.insert(look.as_str().to_string(), c),
                None => map.remove(look.as_str()),
            };
            store.set_setting(LOOK_COLORS, &serde_json::to_string(&map).unwrap_or_else(|_| "{}".into()))
        }
        Change::PlainPaste(b) => store.set_setting(PLAIN_PASTE, on(b)),
        Change::DiskQuotaMb(mb) => store.set_setting(DISK_QUOTA_MB, &clamp_quota(mb).to_string()),
        Change::VaultEnabled(b) => store.set_setting(VAULT_ENABLED, on(b)),
        Change::VaultForm(f) => store.set_setting(VAULT_FORM, f.as_str()),
        Change::VaultUnlock(u) => store.set_setting(VAULT_UNLOCK, u.as_str()),
        Change::HideFromCapture(b) => store.set_setting(HIDE_FROM_CAPTURE, on(b)),
        Change::TutorialSeen(b) => store.set_setting(TUTORIAL_SEEN, on(b)),
        Change::Language(l) => store.set_setting(LANGUAGE, crate::i18n::normalize(&l)),
        Change::MenuHotkey(c) => set_hotkey(store, MENU_HOTKEY, &c),
        Change::IncognitoHotkey(c) => set_hotkey(store, INCOGNITO_HOTKEY, &c),
    }
}

/// Stores a shortcut; an unusable one is ignored (`check_change` reports why).
fn set_hotkey(store: &Store, key: &str, code: &str) -> StoreResult<()> {
    match crate::hotkey::Binding::parse(code).filter(|b| b.check().is_ok()) {
        Some(b) => store.set_setting(key, &b.encode()),
        None => Ok(()),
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

    #[test]
    fn hotkeys_are_checked_and_must_differ() {
        use crate::hotkey::{Binding, Bindings, CTRL, SHIFT};
        let s = store();
        assert_eq!(load(&s).unwrap().hotkeys, Bindings::default());
        let combo = Binding::Combo { mods: CTRL | SHIFT, vk: 0x56 }.encode();
        let change = Change::MenuHotkey(combo.clone());
        assert_eq!(check_change(&s, &change), Ok(()));
        apply(&s, change).unwrap();
        assert_eq!(load(&s).unwrap().hotkeys.menu, Binding::Combo { mods: CTRL | SHIFT, vk: 0x56 });
        // Gizli mod menüyle aynı olamaz.
        assert!(check_change(&s, &Change::IncognitoHotkey(combo)).is_err());
        // Ctrl+V gibi ayrılmış ya da bozuk kısayollar reddedilir ve kaydedilmez.
        let ctrl_v = Binding::Combo { mods: CTRL, vk: 0x56 }.encode();
        assert!(check_change(&s, &Change::IncognitoHotkey(ctrl_v.clone())).is_err());
        apply(&s, Change::IncognitoHotkey(ctrl_v)).unwrap();
        apply(&s, Change::IncognitoHotkey("garbage".into())).unwrap();
        assert_eq!(load(&s).unwrap().hotkeys.incognito, Binding::INCOGNITO_DEFAULT);
        apply(&s, Change::IncognitoHotkey(Binding::DoubleTap(CTRL).encode())).unwrap();
        assert_eq!(load(&s).unwrap().hotkeys.incognito, Binding::DoubleTap(CTRL));
    }

    #[test]
    fn motion_styles_are_saved_and_parsed() {
        for m in Motion::ALL {
            assert_eq!(Motion::parse(m.as_str()), Some(m));
        }
        assert_eq!(Motion::parse("wobbly"), None);
        let s = store();
        apply(&s, Change::Motion(Motion::Glitch)).unwrap();
        assert_eq!(load(&s).unwrap().motion, Motion::Glitch);
    }

    #[test]
    fn look_parses_only_known_values() {
        assert_eq!(Look::parse("classic"), Some(Look::Classic));
        assert_eq!(Look::parse("glass"), Some(Look::Glass));
        // Önceki sürümün değeri: Modern, Cam'a dönüştü.
        assert_eq!(Look::parse("modern"), Some(Look::Glass));
        for look in [Look::Glass, Look::Black, Look::Brutal, Look::Clay, Look::Terminal, Look::Aurora, Look::Paper, Look::Anime, Look::Pixel, Look::Blocks, Look::Classic] {
            assert_eq!(Look::parse(look.as_str()), Some(look));
        }
        assert_eq!(Look::parse("fancy"), None);
    }

    #[test]
    fn custom_quotas_stay_within_bounds() {
        let s = store();
        apply(&s, Change::DiskQuotaMb(250)).unwrap();
        assert_eq!(load(&s).unwrap().disk_quota_mb, 250);
        apply(&s, Change::DiskQuotaMb(3)).unwrap();
        assert_eq!(load(&s).unwrap().disk_quota_mb, QUOTA_MIN_MB);
        apply(&s, Change::DiskQuotaMb(u32::MAX)).unwrap();
        assert_eq!(load(&s).unwrap().disk_quota_mb, QUOTA_MAX_MB);
        apply(&s, Change::DiskQuotaMb(0)).unwrap();
        assert_eq!(load(&s).unwrap().disk_quota_mb, 0);
    }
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
                menu_position: MenuPosition::Cursor,
                secret_sensitivity: Sensitivity::Normal,
                personal_secrets: true,
                excluded_apps: Vec::new(),
                sensitive_lifetime: Lifetime::TwoDays,
                auto_paste: true,
                plain_paste: false,
                fuzzy_search: true,
                clean_links: true,
                plain_apps: Vec::new(),
                related_off: Vec::new(),
                look: Look::Glass,
                motion: Motion::Auto,
                ring_decor: true,
                look_colors: Default::default(),
                screenshot_tool: ScreenshotTool::Tuckler,
                disk_quota_mb: 0,
                vault_enabled: false,
                vault_form: crate::vault::VaultForm::Encrypted,
                vault_unlock: crate::vault::UnlockFor::EveryTime,
                hide_from_capture: true,
                tutorial_seen: false,
                language: "auto".into(),
                hotkeys: crate::hotkey::Bindings::default(),
            });
        apply(&s, Change::SavedToast(false)).unwrap();
        apply(&s, Change::MenuView(MenuView::List)).unwrap();
        apply(&s, Change::FuzzySearch(false)).unwrap();
        apply(&s, Change::Look(Look::Classic)).unwrap();
        assert_eq!(load(&s).unwrap().look, Look::Classic);
        apply(&s, Change::RingDecor(false)).unwrap();
        let decor = load(&s).unwrap();
        assert!(!decor.ring_decor);
        apply(&s, Change::TutorialSeen(true)).unwrap();
        assert!(load(&s).unwrap().tutorial_seen);
        apply(&s, Change::LookColor(LookColor { look: Look::Terminal, color: Some("#FFB000".into()) })).unwrap();
        apply(&s, Change::LookColor(LookColor { look: Look::Glass, color: Some("#ff0000".into()) })).unwrap();
        apply(&s, Change::LookColor(LookColor { look: Look::Paper, color: Some("red".into()) })).unwrap();
        let colors = load(&s).unwrap().look_colors;
        assert_eq!(colors.into_iter().collect::<Vec<_>>(), [("terminal".to_string(), "#ffb000".to_string())]);
        apply(&s, Change::Look(Look::Terminal)).unwrap();
        assert_eq!(tint(&load(&s).unwrap()), Some(0xffb000));
        apply(&s, Change::LookColor(LookColor { look: Look::Terminal, color: None })).unwrap();
        assert!(load(&s).unwrap().look_colors.is_empty());
        assert_eq!(load(&s).unwrap().screenshot_tool, ScreenshotTool::Tuckler);
        apply(&s, Change::ScreenshotTool(ScreenshotTool::Windows)).unwrap();
        assert_eq!(load(&s).unwrap().screenshot_tool, ScreenshotTool::Windows);
        assert!(!fuzzy_search(&s).unwrap());
        apply(&s, Change::CleanLinks(false)).unwrap();
        assert!(!clean_links(&s).unwrap());
        apply(&s, Change::PlainApps(vec![r"C:\Office\WINWORD.EXE".into(), "winword".into()])).unwrap();
        let loaded = load(&s).unwrap();
        assert_eq!(loaded.plain_apps, ["winword"]);
        assert!(plain_for(&loaded, Some("WINWORD.EXE")) && !plain_for(&loaded, Some("chrome.exe")) && !plain_for(&loaded, None));
        assert!(loaded.hotkeys.paste_nth);
        apply(&s, Change::PasteNth(false)).unwrap();
        assert!(!load(&s).unwrap().hotkeys.paste_nth);
        let now = load(&s).unwrap();
        assert!(!now.fuzzy_search);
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
        let config = Config { builtins: vec![], custom: vec![Custom { name: "gh".into(), target: "https://github.com".into() }], removed: vec![] };
        save_shortcut_config(&s, &config).unwrap();
        assert_eq!(shortcut_config(&s).unwrap(), config);
        assert!(shortcuts(&s).unwrap().iter().any(|x| x.name == "gh"));
        s.set_setting(SHORTCUTS, "not json").unwrap();
        assert_eq!(shortcut_config(&s).unwrap(), Config::default());
    }

    #[test]
    fn excluded_apps_are_cleaned_and_matched_by_name() {
        let s = store();
        apply(&s, Change::ExcludedApps(vec![r"C:\Apps\KeePass.exe".into(), "keepass".into(), " ".into()])).unwrap();
        let loaded = load(&s).unwrap();
        assert_eq!(loaded.excluded_apps, ["keepass"]);
        assert!(is_excluded(&loaded, Some("KeePass.exe")));
        assert!(!is_excluded(&loaded, Some("notepad.exe")));
        assert!(!is_excluded(&loaded, None));
        apply(&s, Change::SensitiveLifetime(Lifetime::Never)).unwrap();
        assert_eq!(load(&s).unwrap().sensitive_lifetime.duration(), None);
    }
}
