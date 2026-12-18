pub mod apps;
pub mod category;
pub mod convert;
pub mod devtext;
pub mod drag;
pub mod embed;
pub mod accent;
pub mod glass;
pub mod fuzzy;
pub mod hotkey;
pub mod image_export;
pub mod qr;
pub mod i18n;
pub mod keystore;
#[cfg(windows)]
pub mod ocr;
pub mod paste;
pub mod place;
pub mod radial;
pub mod frame;
pub mod snip;
pub mod relate;
pub mod rename;
pub mod secret;
pub mod search_filter;
pub mod paste_queue;
pub mod settings;
pub mod shortcuts;
pub mod snippet;
pub mod user_category;
pub mod storage;
pub mod thumbnail;
pub mod topic;
pub mod transform;
pub mod vault;
#[cfg(windows)]
mod vault_cmd;
pub mod watcher;

use std::collections::HashMap;
use std::sync::Mutex;

use serde::{Deserialize, Serialize};
use storage::{Project, Row, Slice, Store};
use watcher::{Decision, SkipReason};

/// Arayüze gönderilen olayların adları.
pub const EVENT_RECORDED: &str = "clip-recorded";
pub const EVENT_SKIPPED: &str = "clip-skipped";
/// Bazı öğeler arka planda silindi (ör. süresi dolan hassas öğeler); listeler yenilenmeli.
pub const EVENT_ITEMS_CHANGED: &str = "items-changed";

/// Menü açıldığında menü penceresine gönderilen olay.
pub const EVENT_MENU_OPENED: &str = "menu-opened";

/// Dairesel menü penceresinin etiketi (tauri.conf.json).
pub const MENU_WINDOW: &str = "menu";

/// "Kaydedildi" bildirim penceresinin etiketi ve ona giden olay.
pub const TOAST_WINDOW: &str = "toast";
pub const EVENT_TOAST: &str = "toast";

/// Bildirimlerin ekranda kalma süresi. "Kaydedilmedi" uyarısında düğmeye
/// basılabilsin diye daha uzun kalır.
const TOAST_SAVED_DURATION: std::time::Duration = std::time::Duration::from_millis(1500);
/// Fare bildirimden çıktıktan sonra kalma süresi.
const TOAST_LEAVE_DURATION: std::time::Duration = std::time::Duration::from_millis(1000);
const TOAST_SKIPPED_DURATION: std::time::Duration = std::time::Duration::from_millis(5000);

/// Bildirim penceresinin mantıksal boyutları (CSS pikseli).
const TOAST_SAVED_SIZE: (f64, f64) = (340.0, 40.0);
const TOAST_SKIPPED_SIZE: (f64, f64) = (300.0, 40.0);

/// Bir dilimde listelenen en fazla öğe sayısı.
const SLICE_ITEMS: usize = 50;

/// Açılışta arayüze gönderilen en fazla öğe sayısı.
const INITIAL_ITEMS: usize = 200;

/// Veritabanı dosyasının adı (uygulamanın yerel veri klasöründe).
const DB_FILE: &str = "history.db";

/// Bir öğenin arayüze giden özeti. Tam içerik Rust tarafında kalır.
#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ClipSummary {
    pub id: i64,
    pub kind: String,
    pub preview: String,
    pub size_bytes: usize,
    pub source_app: Option<String>,
    pub last_used_at_ms: u64,
    pub pinned: bool,
    /// Akıllı kategori kimliği (ör. "email"); düz metinde yok.
    pub category: Option<&'static str>,
    /// "Save anyway" ile kaydedildi; süresi dolunca silinir.
    pub sensitive: bool,
    /// Kasa token'ı; kopyalamak/yapıştırmak doğrulama ister.
    pub vault: bool,
    /// Kullanıcının notu.
    pub note: Option<String>,
}

impl From<Row> for ClipSummary {
    fn from(r: Row) -> Self {
        Self {
            id: r.id,
            kind: r.kind,
            preview: r.preview,
            size_bytes: r.size_bytes,
            source_app: r.source_app,
            last_used_at_ms: r.last_used_at_ms,
            pinned: r.pinned,
            category: r.category.map(category::Category::id),
            sensitive: r.sensitive,
            vault: r.vault,
            note: r.note,
        }
    }
}

/// Atlanan kopyanın nedeni. İçerik asla gönderilmez.
pub fn skip_reason_code(reason: &SkipReason) -> &'static str {
    match reason {
        SkipReason::OwnWrite => "own-write",
        SkipReason::PasswordManager => "password-manager",
        SkipReason::PrivateBrowsing => "private-browsing",
        SkipReason::Empty => "empty",
        SkipReason::TooLarge { .. } => "too-large",
        SkipReason::Secret(_) => "secret",
    }
}

/// Uygulama boyunca paylaşılan depo.
struct StoreState(Mutex<Store>);

/// Ayarda bir disk kotası varsa aşan en eski öğeleri siler.
fn enforce_quota(store: &Store) -> usize {
    let mb = settings::load(store).map(|s| s.disk_quota_mb).unwrap_or(0);
    if mb == 0 {
        return 0;
    }
    store.enforce_quota(u64::from(mb) * 1024 * 1024).unwrap_or_else(|e| {
        eprintln!("tuckler: quota check failed: {e}");
        0
    })
}

/// Kaydı depoya yazar ve arayüze bildirilecek özeti döndürür.
fn record_decision(store: &Mutex<Store>, decision: Decision) -> Result<Option<ClipSummary>, String> {
    let Decision::Record(item) = decision else {
        return Ok(None);
    };
    let mut store = store.lock().map_err(|_| "store lock poisoned".to_string())?;
    let recorded = store.record(&item).map_err(|e| e.to_string())?;
    let id = recorded.id();
    if matches!(recorded, storage::Recorded::Inserted(_)) {
        label_topics(&store, id);
    }
    enforce_quota(&store);
    // Aynı uygulamada az önce kaydedilmiş hassas öğe varsa onunla bağlanır (OQ-88).
    if let Err(e) = store.auto_link(id) {
        eprintln!("tuckler: related links failed: {e}");
    }
    // Aynı sekme, yapıştır → kopyala, ortak değer, benzer, görselden (relate.rs).
    let pasted = relate::pasted_into(item.origin.window, std::time::Instant::now(), id);
    if let Err(e) = store.relate_new(id, pasted) {
        eprintln!("tuckler: related links failed: {e}");
    }
    relate::set_clipboard_item(Some(id));
    Ok(store.row(id).map_err(|e| e.to_string())?.map(ClipSummary::from))
}

/// Kaydedilen kopyanın ardından: resimse OCR kuyruğu, ayar açıksa bildirim ve arayüze
/// haber. Pano izleyicisi ve ekran görüntüsü aracı aynı yolu kullanır.
fn on_recorded(handle: &tauri::AppHandle, decision: Decision, saved_toast: bool) -> tauri::Result<()> {
    use tauri::{Emitter, Manager};
    // Gizli modda Tuckler'ın kendi ürettiği kopyalar (ekran görüntüsü, birleştirme)
    // da kaydedilmez; izleyici kendi kopyalarını zaten daha önce eler.
    if handle.state::<IncognitoState>().0.load(std::sync::atomic::Ordering::SeqCst) {
        relate::set_clipboard_item(None);
        return Ok(());
    }
    let state = handle.state::<StoreState>();
    match record_decision(&state.0, decision) {
        Ok(Some(summary)) if summary.kind == "image" && !saved_toast => {
            handle.state::<ocr::Queue>().push(summary.id);
            handle.emit(EVENT_RECORDED, summary)
        }
        Ok(Some(summary)) if !saved_toast => handle.emit(EVENT_RECORDED, summary),
        Ok(Some(summary)) => {
            if summary.kind == "image" {
                handle.state::<ocr::Queue>().push(summary.id);
            }
            let Ok(info) = state.0.lock().map(|s| saved_toast_info(&s, &summary)) else {
                return Ok(());
            };
            let app = handle.clone();
            let _ = handle.run_on_main_thread(move || {
                if let Err(e) = show_toast(&app, info) {
                    eprintln!("tuckler: could not show toast: {e}");
                }
            });
            handle.emit(EVENT_RECORDED, summary)
        }
        Ok(None) => Ok(()),
        Err(e) => {
            eprintln!("tuckler: could not save item: {e}");
            Ok(())
        }
    }
}

/// Kopyanın konusunu modelle bulur ve yazar; konu alamayan kopyada bir şey yapmaz.
fn label_topics(store: &Store, id: i64) {
    let Ok(Some(text)) = store.text_for_topic(id) else {
        return;
    };
    let decision = topic::decide(&topic::predict(&text));
    if let Err(e) = store.set_model_topics(id, &decision.saved) {
        eprintln!("tuckler: could not save topics: {e}");
    }
}

/// Açılışta, konusuna henüz bakılmamış eski kopyaları arka planda etiketler.
fn spawn_topic_backfill(app: tauri::AppHandle) {
    use tauri::Manager;
    std::thread::spawn(move || {
        let mut after = 0;
        loop {
            // Kilit her parti için kısa süre tutulur; kopyalama beklemez.
            let Some(batch) = app.state::<StoreState>().0.lock().ok().and_then(|s| s.text_for_topics(after, 200).ok())
            else {
                return;
            };
            let Some(last) = batch.last().map(|b| b.0) else {
                return;
            };
            let labels: Vec<_> = batch.iter().map(|(id, text)| (*id, topic::decide(&topic::predict(text)).saved)).collect();
            let state = app.state::<StoreState>();
            let Ok(store) = state.0.lock() else {
                return;
            };
            for (id, saved) in labels {
                let _ = store.set_model_topics(id, &saved);
            }
            drop(store);
            after = last;
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
    });
}

/// Kullanıcının seçtiği konu; boşsa konu kaldırılır. Model bu seçimden öğrenir.
#[tauri::command]
fn set_item_topic(id: i64, topic: Option<String>, state: tauri::State<'_, StoreState>) -> Result<(), String> {
    let chosen = match topic.as_deref() {
        Some(name) => Some(topic::label_index(name).ok_or_else(|| format!("unknown topic: {name}"))?),
        None => None,
    };
    let store = lock(&state)?;
    let text = store.text_for_topic(id).map_err(|e| e.to_string())?;
    if !store.set_user_topic(id, chosen).map_err(|e| e.to_string())? {
        return Ok(());
    }
    if let Some(delta) = text.and_then(|t| topic::teach(&t, chosen)) {
        store.save_model_delta(&delta).map_err(|e| e.to_string())?;
    }
    Ok(())
}

/// Birçok öğenin konuları tek seferde; konusu olmayan öğe listede yer almaz.
#[tauri::command]
fn topic_map(
    ids: Vec<i64>,
    state: tauri::State<'_, StoreState>,
) -> Result<std::collections::HashMap<i64, Vec<&'static str>>, String> {
    let store = lock(&state)?;
    let mut map = std::collections::HashMap::new();
    for id in ids {
        let topics = store.topics(id).map_err(|e| e.to_string())?;
        if !topics.is_empty() {
            map.insert(id, topics.into_iter().map(|(t, _, _)| topic::LABELS[t]).collect());
        }
    }
    Ok(map)
}

/// Konu dilimleri (alt halka ve kenar çubuğu için): yalnızca dolu olanlar.
#[tauri::command]
fn topic_slices(state: tauri::State<'_, StoreState>) -> Result<Vec<SliceInfo>, String> {
    let counts = lock(&state)?.topic_counts().map_err(|e| e.to_string())?;
    Ok(counts
        .into_iter()
        .enumerate()
        .filter(|(_, n)| *n > 0)
        .map(|(t, count)| SliceInfo { id: Slice::Topic(t as u8).id(), count, name: None })
        .collect())
}

/// Bir öğeyle "related" bağlı öğeler (OQ-89).
#[tauri::command]
fn related_items(id: i64, state: tauri::State<'_, StoreState>) -> Result<Vec<ClipSummary>, String> {
    let store = lock(&state)?;
    let rows = store.related(id).map_err(|e| e.to_string())?;
    Ok(rows.into_iter().map(ClipSummary::from).collect())
}

/// Bağlı bir öğe ve bağın türü (relate.rs). `shared` ortak değerin türüdür; değer gönderilmez.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RelatedSummary {
    #[serde(flatten)]
    pub item: ClipSummary,
    pub link: &'static str,
    pub shared: Option<String>,
}

/// Birçok öğenin "related" bağları tek seferde; bağı olmayan öğe listede yer almaz.
#[tauri::command]
fn related_map(
    ids: Vec<i64>,
    state: tauri::State<'_, StoreState>,
) -> Result<std::collections::HashMap<i64, Vec<RelatedSummary>>, String> {
    let store = lock(&state)?;
    let mut map = std::collections::HashMap::new();
    for id in ids {
        let rows = store.related_with_kinds(id).map_err(|e| e.to_string())?;
        if !rows.is_empty() {
            let rows = rows
                .into_iter()
                .map(|r| RelatedSummary { item: ClipSummary::from(r.row), link: r.kind.as_str(), shared: r.shared })
                .collect();
            map.insert(id, rows);
        }
    }
    Ok(map)
}

/// İki öğeyi elle bağlar ya da bağı çözer.
#[tauri::command]
fn set_related(a: i64, b: i64, linked: bool, state: tauri::State<'_, StoreState>) -> Result<(), String> {
    let store = lock(&state)?;
    if linked { store.link_items(a, b, true) } else { store.unlink_items(a, b) }.map_err(|e| e.to_string())?;
    Ok(())
}

#[tauri::command]
fn recent_items(state: tauri::State<'_, StoreState>) -> Result<Vec<ClipSummary>, String> {
    let store = state.0.lock().map_err(|_| "store lock poisoned".to_string())?;
    let rows = store.recent(INITIAL_ITEMS).map_err(|e| e.to_string())?;
    Ok(rows.into_iter().map(ClipSummary::from).collect())
}

/// Çemberdeki bir dilim: kimliği ve içindeki öğe sayısı.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct SliceInfo {
    pub id: String,
    pub count: usize,
    /// Kullanıcı kategorisinin adı; diğer dilimlerin adını arayüz bilir.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
}

/// Dilimleri kullanım sırasıyla, öğe sayılarıyla birlikte verir.
fn slices_in_order(store: &Store) -> Result<Vec<SliceInfo>, String> {
    let counts: std::collections::HashMap<_, _> = store.slice_counts().map_err(|e| e.to_string())?.into_iter().collect();
    let order = store.slice_order().map_err(|e| e.to_string())?;
    let names: std::collections::HashMap<i64, String> =
        store.user_categories().map_err(|e| e.to_string())?.into_iter().map(|c| (c.id, c.name)).collect();
    Ok(order
        .into_iter()
        .map(|s| SliceInfo {
            id: s.id(),
            count: counts.get(&s).copied().unwrap_or(0),
            name: match s {
                Slice::User(id) => names.get(&id).cloned(),
                _ => None,
            },
        })
        .collect())
}

/// Hariç tutulacak uygulamayı seçmek için: kurulu uygulamalar ve geçmişte görülenler.
#[cfg(windows)]
#[tauri::command]
async fn app_list(state: tauri::State<'_, StoreState>) -> Result<Vec<apps::AppEntry>, String> {
    let history = lock(&state)?.source_apps().map_err(|e| e.to_string())?;
    // COM kendi iş parçacığında başlatılır; arayüz beklerken donmaz.
    let shortcuts = tauri::async_runtime::spawn_blocking(apps::start_menu_shortcuts)
        .await
        .map_err(|e| e.to_string())?;
    Ok(apps::merge(shortcuts, history))
}

/// Resim öğesinin önizlemesi; ham JPEG baytları (yoksa boş).
#[tauri::command]
fn item_thumbnail(id: i64, state: tauri::State<'_, StoreState>) -> Result<tauri::ipc::Response, String> {
    let jpeg = lock(&state)?.thumbnail(id).map_err(|e| e.to_string())?;
    Ok(tauri::ipc::Response::new(jpeg.unwrap_or_default()))
}

/// Kullanıcı kategorileri (OQ-82 – OQ-87).
#[tauri::command]
fn user_categories(state: tauri::State<'_, StoreState>) -> Result<Vec<user_category::UserCategory>, String> {
    lock(&state)?.user_categories().map_err(|e| e.to_string())
}

/// Oluşturur ya da günceller; bütün kopyalar yeniden taranır.
#[tauri::command]
fn save_user_category(
    category: user_category::UserCategory,
    state: tauri::State<'_, StoreState>,
) -> Result<user_category::UserCategory, String> {
    lock(&state)?.save_user_category(category).map_err(|e| e.to_string())
}

#[tauri::command]
fn delete_user_category(id: i64, state: tauri::State<'_, StoreState>) -> Result<(), String> {
    lock(&state)?.delete_user_category(id).map_err(|e| e.to_string())
}

/// Elle ekleme/çıkarma; öneriyi kabul ya da reddetme de budur.
#[tauri::command]
fn set_in_user_category(item: i64, category: i64, on: bool, state: tauri::State<'_, StoreState>) -> Result<(), String> {
    lock(&state)?.set_in_user_category(item, category, on).map_err(|e| e.to_string())
}

#[tauri::command]
fn item_user_categories(item: i64, state: tauri::State<'_, StoreState>) -> Result<Vec<i64>, String> {
    lock(&state)?.item_user_categories(item).map_err(|e| e.to_string())
}

#[tauri::command]
fn user_category_suggestions(category: i64, state: tauri::State<'_, StoreState>) -> Result<Vec<ClipSummary>, String> {
    let rows = lock(&state)?.user_category_suggestions(category, SLICE_ITEMS).map_err(|e| e.to_string())?;
    Ok(rows.into_iter().map(ClipSummary::from).collect())
}

/// Menüdeki kasa diliminin kimliği; öğe kimlikleri burada kasa kayıtlarıdır.
const VAULT_SLICE: &str = "vault";

/// Kasa kayıtlarını menü satırı olarak verir; değerin kendisi yok.
fn vault_rows(store: &Store, query: Option<&str>) -> Result<Vec<ClipSummary>, String> {
    let q = query.map(|q| q.trim().to_lowercase()).unwrap_or_default();
    Ok(store
        .vault_entries()
        .map_err(|e| e.to_string())?
        .into_iter()
        .map(|e| {
            let preview = vault::token_label(&e.name, e.source_app.as_deref());
            ClipSummary {
                id: e.id,
                kind: "text".into(),
                size_bytes: preview.len(),
                preview,
                source_app: e.source_app,
                last_used_at_ms: e.created_at_ms,
                pinned: false,
                category: None,
                sensitive: false,
                vault: true,
                note: None,
            }
        })
        .filter(|s| q.is_empty() || s.preview.to_lowercase().contains(&q))
        .collect())
}

/// Menüdeki snippet diliminin kimliği; öğe kimlikleri burada snippet kimlikleridir.
const SNIPPETS_SLICE: &str = "snippets";

/// Snippetleri menü satırı olarak verir: önizleme "ad · metin".
fn snippet_rows(store: &Store, query: Option<&str>) -> Result<Vec<ClipSummary>, String> {
    let q = query.map(|q| q.trim().to_lowercase()).unwrap_or_default();
    Ok(store
        .snippets()
        .map_err(|e| e.to_string())?
        .into_iter()
        .filter(|s| q.is_empty() || s.name.to_lowercase().contains(&q) || s.body.to_lowercase().contains(&q))
        .map(|s| {
            let body: String = s.body.split_whitespace().collect::<Vec<_>>().join(" ");
            let preview: String = format!("{} · {body}", s.name).chars().take(200).collect();
            ClipSummary {
                id: s.id,
                kind: "text".into(),
                size_bytes: s.body.len(),
                preview,
                source_app: None,
                last_used_at_ms: s.last_used_at_ms.max(0) as u64,
                pinned: false,
                category: None,
                sensitive: false,
                vault: false,
                note: None,
            }
        })
        .collect())
}

#[tauri::command]
fn list_snippets(state: tauri::State<'_, StoreState>) -> Result<Vec<snippet::Snippet>, String> {
    lock(&state)?.snippets().map_err(|e| e.to_string())
}

/// Snippeti kaydeder (`id` yoksa yeni). Hata metni arayüzde çevrilir.
#[tauri::command]
fn save_snippet(
    id: Option<i64>,
    name: String,
    body: String,
    state: tauri::State<'_, StoreState>,
) -> Result<snippet::Snippet, String> {
    lock(&state)?.save_snippet(id, &name, &body).map_err(|e| e.to_string())
}

#[tauri::command]
fn delete_snippet(id: i64, state: tauri::State<'_, StoreState>) -> Result<(), String> {
    lock(&state)?.delete_snippet(id).map_err(|e| e.to_string())?;
    Ok(())
}

/// Snippet yapıştırılmadan önce menüde sorulacak `{input:Ad}` adları.
#[tauri::command]
fn snippet_inputs(id: i64, state: tauri::State<'_, StoreState>) -> Result<Vec<String>, String> {
    let body = lock(&state)?.snippet(id).map_err(|e| e.to_string())?.ok_or("snippet not found")?.body;
    Ok(snippet::input_names(&body))
}

/// Menü aramasına uyan snippetler (adı tam yazılınca ya da ">" ile).
#[tauri::command]
fn find_snippets(query: String, state: tauri::State<'_, StoreState>) -> Result<Vec<snippet::Snippet>, String> {
    let all = lock(&state)?.snippets().map_err(|e| e.to_string())?;
    Ok(snippet::matching(&all, &query))
}

/// Snippetin yapıştırılacak metni: değişkenler şimdi doldurulur.
#[cfg(windows)]
fn snippet_text(body: &str, counter: u64, inputs: HashMap<String, String>) -> snippet::Expanded {
    let mut vars = snippet::local_vars();
    vars.counter = Some(counter);
    vars.inputs = inputs.into_iter().map(|(k, v)| (k.to_lowercase(), v)).collect();
    vars.clipboard = if snippet::wants_clipboard(body) {
        match watcher::read_snapshot().ok().and_then(|s| s.content) {
            Some(watcher::ClipContent::Text { plain, .. }) => plain,
            _ => String::new(),
        }
    } else {
        String::new()
    };
    snippet::expand(body, &vars)
}

fn parse_slice(id: &str) -> Result<Slice, String> {
    Slice::from_id(id).ok_or_else(|| format!("unknown slice: {id}"))
}

/// Arayüze giden proje bilgisi.
#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ProjectInfo {
    pub id: i64,
    pub name: String,
    pub color: String,
    pub is_default: bool,
    pub items: usize,
    pub active: bool,
    pub icon: String,
    pub apps: Vec<String>,
}

fn project_info(p: Project, active_id: i64) -> ProjectInfo {
    ProjectInfo {
        active: p.id == active_id,
        id: p.id,
        name: p.name,
        color: p.color,
        is_default: p.is_default,
        items: p.items,
        icon: p.icon,
        apps: p.apps,
    }
}

/// Menü açılırken gereken her şey: dilimler ve etkin proje.
#[derive(Debug, Clone, Serialize)]
pub struct MenuInfo {
    pub slices: Vec<SliceInfo>,
    pub project: ProjectInfo,
    /// Çember mi, son kopyalar listesi mi (OQ-78).
    pub view: settings::MenuView,
}

fn lock(state: &StoreState) -> Result<std::sync::MutexGuard<'_, Store>, String> {
    state.0.lock().map_err(|_| "store lock poisoned".to_string())
}

#[tauri::command]
fn menu_slices(state: tauri::State<'_, StoreState>) -> Result<MenuInfo, String> {
    let store = lock(&state)?;
    let active = store.active_project().map_err(|e| e.to_string())?;
    let id = active.id;
    let prefs = settings::load(&store).map_err(|e| e.to_string())?;
    let mut slices = slices_in_order(&store)?;
    // Kasa açıksa menüde ayrı "Vault" dilimi (OQ-96); seçilen değer doğrulamadan sonra yapıştırılır.
    if prefs.vault_enabled {
        let count = store.vault_entries().map_err(|e| e.to_string())?.len();
        slices.push(SliceInfo { id: VAULT_SLICE.into(), count, name: None });
    }
    // Snippet varsa menüde ayrı "Snippets" dilimi (OQ-100).
    let snippets = store.snippets().map_err(|e| e.to_string())?.len();
    if snippets > 0 {
        slices.push(SliceInfo { id: SNIPPETS_SLICE.into(), count: snippets, name: None });
    }
    Ok(MenuInfo { slices, project: project_info(active, id), view: prefs.menu_view })
}

fn projects_with_active(store: &Store) -> Result<Vec<ProjectInfo>, String> {
    let active = store.active_project().map_err(|e| e.to_string())?.id;
    let projects = store.projects().map_err(|e| e.to_string())?;
    Ok(projects.into_iter().map(|p| project_info(p, active)).collect())
}

#[tauri::command]
fn list_projects(state: tauri::State<'_, StoreState>) -> Result<Vec<ProjectInfo>, String> {
    projects_with_active(&*lock(&state)?)
}

/// Yeni projeyi oluşturur ve etkin yapar.
#[tauri::command]
fn create_project(name: String, app: tauri::AppHandle, state: tauri::State<'_, StoreState>) -> Result<Vec<ProjectInfo>, String> {
    let store = lock(&state)?;
    let project = store.create_project(&name).map_err(|e| e.to_string())?;
    store.set_active_project(project.id).map_err(|e| e.to_string())?;
    project_changed(&app);
    projects_with_active(&store)
}

/// Etkin proje değişti: dilimler artık başka projenin kopyalarını gösterir.
fn project_changed(app: &tauri::AppHandle) {
    use tauri::Emitter;
    let _ = app.emit(EVENT_ITEMS_CHANGED, ());
}

#[tauri::command]
fn rename_project(id: i64, name: String, state: tauri::State<'_, StoreState>) -> Result<Vec<ProjectInfo>, String> {
    let store = lock(&state)?;
    store.rename_project(id, &name).map_err(|e| e.to_string())?;
    projects_with_active(&store)
}

/// Ana penceredeki Projeler bölümü (OQ-103): renk, simge ve uygulama kuralları.
#[tauri::command]
fn style_project(
    id: i64,
    color: String,
    icon: String,
    apps: Vec<String>,
    app: tauri::AppHandle,
    state: tauri::State<'_, StoreState>,
) -> Result<Vec<ProjectInfo>, String> {
    let store = lock(&state)?;
    store.set_project_color(id, &color).map_err(|e| e.to_string())?;
    store.set_project_icon(id, &icon).map_err(|e| e.to_string())?;
    store.set_project_apps(id, &apps).map_err(|e| e.to_string())?;
    project_changed(&app);
    projects_with_active(&store)
}

#[tauri::command]
fn delete_project(id: i64, app: tauri::AppHandle, state: tauri::State<'_, StoreState>) -> Result<Vec<ProjectInfo>, String> {
    let store = lock(&state)?;
    store.delete_project(id).map_err(|e| e.to_string())?;
    project_changed(&app);
    projects_with_active(&store)
}

#[tauri::command]
fn set_active_project(id: i64, app: tauri::AppHandle, state: tauri::State<'_, StoreState>) -> Result<Vec<ProjectInfo>, String> {
    let store = lock(&state)?;
    store.set_active_project(id).map_err(|e| e.to_string())?;
    project_changed(&app);
    projects_with_active(&store)
}

#[tauri::command]
fn slice_items(slice: String, state: tauri::State<'_, StoreState>) -> Result<Vec<ClipSummary>, String> {
    if slice == VAULT_SLICE {
        return vault_rows(&*lock(&state)?, None);
    }
    if slice == SNIPPETS_SLICE {
        return snippet_rows(&*lock(&state)?, None);
    }
    let slice = parse_slice(&slice)?;
    let store = state.0.lock().map_err(|_| "store lock poisoned".to_string())?;
    let rows = store.by_slice(slice, SLICE_ITEMS).map_err(|e| e.to_string())?;
    Ok(rows.into_iter().map(ClipSummary::from).collect())
}

#[tauri::command]
fn search_items(
    query: String,
    slice: Option<String>,
    // Bugünün yerel gece yarısı (ms); "today", "dün" filtreleri için arayüzden gelir.
    day_start_ms: Option<i64>,
    state: tauri::State<'_, StoreState>,
) -> Result<Vec<ClipSummary>, String> {
    if slice.as_deref() == Some(VAULT_SLICE) {
        return vault_rows(&*lock(&state)?, Some(&query));
    }
    if slice.as_deref() == Some(SNIPPETS_SLICE) {
        return snippet_rows(&*lock(&state)?, Some(&query));
    }
    let within = slice.as_deref().map(parse_slice).transpose()?;
    // ">" ile başlayan yazı yalnızca kısayol arar (OQ-72).
    if within.is_none() && shortcuts::shortcuts_only(&query) {
        return Ok(Vec::new());
    }
    let store = lock(&state)?;
    let fuzzy = settings::fuzzy_search(&store).unwrap_or(true);
    let now = now_ms();
    let (rest, filter) = search_filter::parse(&query, day_start_ms.unwrap_or(now - now % 86_400_000), now);
    let rows = store.search_filtered(&rest, &filter, within, SLICE_ITEMS, fuzzy).map_err(|e| e.to_string())?;
    Ok(rows.into_iter().map(ClipSummary::from).collect())
}

fn now_ms() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64)
}

/// Ayar açıksa tek bir linkten ibaret metnin izleme parametreleri atılır. Geçmişteki
/// kopya değişmez; yalnızca panoya giden hali temizdir.
fn tidy_link(store: &Store, content: watcher::ClipContent) -> watcher::ClipContent {
    match &content {
        watcher::ClipContent::Text { plain, .. }
            if category::classify_on_disk(plain) == Some(category::Category::Link)
                && settings::clean_links(store).unwrap_or(true) =>
        {
            match convert::clean_link(plain) {
                Some(plain) => watcher::ClipContent::Text { plain, html: None, rtf: None },
                None => content,
            }
        }
        _ => content,
    }
}

/// Arama yazısına uyan açık kısayollar; dilim içi aramada çağrılmaz.
#[tauri::command]
fn find_shortcuts(query: String, state: tauri::State<'_, StoreState>) -> Result<Vec<shortcuts::Shortcut>, String> {
    let all = settings::shortcuts(&*lock(&state)?).map_err(|e| e.to_string())?;
    Ok(shortcuts::matching(&all, &query))
}

/// Kısayolu açar ve menüyü gizler. Hedefler sırayla denenir (ör. Windows
/// Terminal yoksa cmd). Yalnızca açar; komut satırı çalıştırmaz.
#[tauri::command]
fn run_shortcut(
    name: String,
    window: tauri::WebviewWindow,
    state: tauri::State<'_, StoreState>,
) -> Result<(), String> {
    use tauri_plugin_opener::OpenerExt;
    let all = settings::shortcuts(&*lock(&state)?).map_err(|e| e.to_string())?;
    let shortcut = shortcuts::find(&all, &name).ok_or("unknown shortcut")?;
    // Açılan pencere halkanın ekranına taşınır: halkanın ekranı gizlemeden önce alınır;
    // izlenirken önceden öndeki pencere ve Tuckler'in kendi pencereleri yok sayılır.
    #[cfg(windows)]
    let follow = window.hwnd().ok().map(|menu| {
        use tauri::Manager;
        let mut ignore: Vec<isize> = ["main", "menu", "toast"]
            .iter()
            .filter_map(|l| window.get_webview_window(l))
            .filter_map(|w| w.hwnd().ok())
            .map(|h| h.0 as isize)
            .collect();
        if let Some(prev) = window.state::<MenuState>().0.lock().ok().and_then(|p| *p) {
            ignore.push(prev.raw());
        }
        (place::monitor_of(menu.0 as isize), ignore)
    });
    window.hide().map_err(|e| e.to_string())?;
    let mut last = String::new();
    for target in &shortcut.targets {
        match window.opener().open_url(target, None::<&str>) {
            Ok(()) => {
                #[cfg(windows)]
                if let Some((monitor, ignore)) = follow {
                    place::follow_new_window(monitor, ignore);
                }
                return Ok(());
            }
            Err(e) => last = e.to_string(),
        }
    }
    Err(format!("could not open {}: {last}", shortcut.title))
}

/// Bildirimden proje değiştirme (OQ-70): etkin proje değişir, az önce
/// kaydedilen kopya yeni projeye taşınır. Yeni etkin projeyi döndürür.
#[tauri::command]
fn toast_switch_project(
    item_id: i64,
    project_id: i64,
    app: tauri::AppHandle,
    state: tauri::State<'_, StoreState>,
) -> Result<ProjectInfo, String> {
    let store = lock(&state)?;
    let p = store.switch_project_for(item_id, project_id).map_err(|e| e.to_string())?;
    project_changed(&app);
    let id = p.id;
    Ok(project_info(p, id))
}

/// Ana pencerenin etiketi: kopyalar kategori kategori ve ayarlar (OQ-76).
pub const MAIN_WINDOW: &str = "main";
/// Ana pencereye "şu sekmeyi göster" olayı; yük "history", "settings", "projects" ya da "snippets".
pub const EVENT_SHOW_TAB: &str = "show-tab";
/// Ayarlar değişti; menü liste/çember görünümünü gizliyken hazırlasın diye.
pub const EVENT_SETTINGS_CHANGED: &str = "settings-changed";

/// Ana pencerenin sekmesi.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum MainTab {
    History,
    Settings,
    Projects,
    Snippets,
}

/// Ayarlar ekranının bütün durumu.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SettingsInfo {
    #[serde(flatten)]
    pub settings: settings::Settings,
    /// Windows açılışında başlat; kayıt defterindeki autostart girdisinden okunur.
    pub autostart: bool,
    pub shortcuts: Vec<shortcuts::Shortcut>,
    /// Silinmiş varsayılan kısayolların özgün adları ("Varsayılanları geri getir" için).
    pub removed_shortcuts: Vec<String>,
    /// Kayıtlı kopyaların toplam boyutu (bayt); kota satırında gösterilir.
    pub used_bytes: u64,
    /// Gösterilen arayüz dili ("auto" ise Windows dilinden çözülmüş hali).
    pub ui_language: &'static str,
    pub menu_hotkey: HotkeyInfo,
    pub incognito_hotkey: HotkeyInfo,
    /// Ctrl+Alt+1…9 açık mı (kısayollarla birlikte saklanır).
    pub paste_nth: bool,
    /// Windows vurgu rengi (`#rrggbb`); okunamazsa yok, arayüz kendi rengini kullanır.
    pub accent: Option<String>,
}

/// Bir kısayolun saklanan kodu ve gösterilen adı.
#[derive(Debug, Clone, serde::Serialize)]
pub struct HotkeyInfo {
    pub code: String,
    pub label: String,
}

fn hotkey_info(b: hotkey::Binding) -> HotkeyInfo {
    #[cfg(windows)]
    let label = b.label(hotkey::key_name);
    #[cfg(not(windows))]
    let label = b.label(|_| None);
    HotkeyInfo { code: b.encode(), label }
}

/// "Özel…" kaydının sonucu; ayarlar penceresine `hotkey-recorded` olayıyla gider.
#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct RecordedHotkey {
    /// Esc ile iptal edildi.
    cancelled: bool,
    hotkey: Option<HotkeyInfo>,
    /// Kullanılamazsa nedeni (arayüzde çevrilen İngilizce metin).
    error: Option<String>,
}

const EVENT_HOTKEY_RECORDED: &str = "hotkey-recorded";

fn settings_info(app: &tauri::AppHandle, store: &Store) -> Result<SettingsInfo, String> {
    use tauri_plugin_autostart::ManagerExt;
    let settings = settings::load(store).map_err(|e| e.to_string())?;
    Ok(SettingsInfo {
        ui_language: i18n::current(&settings.language),
        accent: accent::accent_color(),
        menu_hotkey: hotkey_info(settings.hotkeys.menu),
        incognito_hotkey: hotkey_info(settings.hotkeys.incognito),
        paste_nth: settings.hotkeys.paste_nth,
        settings,
        autostart: app.autolaunch().is_enabled().unwrap_or(false),
        shortcuts: settings::shortcuts(store).map_err(|e| e.to_string())?,
        removed_shortcuts: settings::shortcut_config(store).map_err(|e| e.to_string())?.removed,
        used_bytes: store.total_size().map_err(|e| e.to_string())?,
    })
}

#[tauri::command]
fn get_settings(app: tauri::AppHandle, state: tauri::State<'_, StoreState>) -> Result<SettingsInfo, String> {
    settings_info(&app, &*lock(&state)?)
}

/// Görünüm ve Windows vurgu rengi; her pencere öne gelince okunur, o yüzden hafif tutulur
/// (`get_settings` disk kullanımını da hesaplar).
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct LookInfo {
    look: settings::Look,
    motion: settings::Motion,
    accent: Option<String>,
    transparency: bool,
    ring_decor: bool,
    look_colors: std::collections::BTreeMap<String, String>,
}

#[tauri::command]
fn get_look(app: tauri::AppHandle, state: tauri::State<'_, StoreState>) -> Result<LookInfo, String> {
    let s = settings::load(&*lock(&state)?).unwrap_or_default();
    let transparency = accent::transparency_enabled();
    // Saydamlık Windows'ta değişmiş olabilir; değişmediyse pencerelere dokunulmaz.
    glass::apply(&app, s.look, transparency);
    // Pencere öne gelince de: Windows'un açık/koyu teması değişmiş olabilir.
    frame::apply(&app, s.look, settings::tint(&s));
    Ok(LookInfo {
        look: s.look,
        motion: s.motion,
        accent: accent::accent_color(),
        transparency,
        ring_decor: s.ring_decor,
        look_colors: s.look_colors.clone(),
    })
}

/// Tek bir ayarı hemen uygular; Kaydet düğmesi yok (OQ-81).
#[tauri::command]
fn change_setting(
    change: settings::Change,
    app: tauri::AppHandle,
    state: tauri::State<'_, StoreState>,
) -> Result<SettingsInfo, String> {
    use tauri::Emitter;
    let store = lock(&state)?;
    let quota = matches!(change, settings::Change::DiskQuotaMb(_));
    let capture = match change {
        settings::Change::HideFromCapture(b) => Some(b),
        _ => None,
    };
    let language = matches!(change, settings::Change::Language(_));
    let look = match change {
        settings::Change::Look(l) => Some(l),
        _ => None,
    };
    let hotkeys = matches!(
        change,
        settings::Change::MenuHotkey(_) | settings::Change::IncognitoHotkey(_) | settings::Change::PasteNth(_)
    );
    let reframe = matches!(change, settings::Change::Look(_) | settings::Change::LookColor(_));
    settings::check_change(&store, &change)?;
    settings::apply(&store, change).map_err(|e| e.to_string())?;
    #[cfg(windows)]
    if hotkeys {
        use tauri::Manager;
        let bindings = settings::load(&store).map_err(|e| e.to_string())?.hotkeys;
        if let Some(handle) = app.try_state::<HotkeyState>()
            && let Ok(h) = handle.0.lock()
            && let Some(h) = h.as_ref()
        {
            h.set_bindings(bindings);
        }
    }
    #[cfg(not(windows))]
    let _ = hotkeys;
    #[cfg(windows)]
    if let Some(hide) = capture {
        apply_capture_privacy(&app, hide);
    }
    if let Some(l) = look {
        glass::apply(&app, l, accent::transparency_enabled());
    }
    if reframe && let Ok(s) = settings::load(&store) {
        frame::apply(&app, s.look, settings::tint(&s));
    }
    if quota && enforce_quota(&store) > 0 {
        let _ = app.emit(EVENT_ITEMS_CHANGED, ());
    }
    let info = settings_info(&app, &store)?;
    if language {
        retitle_tray(&app, info.ui_language);
    }
    app.emit(EVENT_SETTINGS_CHANGED, &info).map_err(|e| e.to_string())?;
    Ok(info)
}

/// Tuckler pencerelerini ekran görüntüsü, kayıt ve ekran paylaşımından gizler
/// (Windows 10 2004+; yakalamada pencerenin yeri boş görünür) ya da geri açar.
#[cfg(windows)]
fn apply_capture_privacy(app: &tauri::AppHandle, hide: bool) {
    use tauri::Manager;
    use windows::Win32::Foundation::HWND;
    use windows::Win32::UI::WindowsAndMessaging::{SetWindowDisplayAffinity, WDA_EXCLUDEFROMCAPTURE, WDA_NONE};
    let affinity = if hide { WDA_EXCLUDEFROMCAPTURE } else { WDA_NONE };
    for window in app.webview_windows().values() {
        if let Ok(handle) = window.hwnd()
            && let Err(e) = unsafe { SetWindowDisplayAffinity(HWND(handle.0 as *mut _), affinity) }
        {
            eprintln!("tuckler: could not change capture privacy for {}: {e}", window.label());
        }
    }
}

#[tauri::command]
fn set_autostart(
    enabled: bool,
    app: tauri::AppHandle,
    state: tauri::State<'_, StoreState>,
) -> Result<SettingsInfo, String> {
    use tauri_plugin_autostart::ManagerExt;
    let launcher = app.autolaunch();
    if enabled { launcher.enable() } else { launcher.disable() }.map_err(|e| e.to_string())?;
    settings_info(&app, &*lock(&state)?)
}

/// Kısayol listesini denetleyip kaydeder; bir hata varsa hiçbir şey değişmez.
#[tauri::command]
fn save_shortcuts(
    config: shortcuts::Config,
    app: tauri::AppHandle,
    state: tauri::State<'_, StoreState>,
) -> Result<SettingsInfo, String> {
    let clean = shortcuts::validate(config, |p| std::path::Path::new(p).exists()).map_err(|e| e.to_string())?;
    let store = lock(&state)?;
    settings::save_shortcut_config(&store, &clean).map_err(|e| e.to_string())?;
    settings_info(&app, &store)
}

/// Ana pencereyi öne getirir ve istenen sekmeyi gösterir.
fn show_main(app: &tauri::AppHandle, tab: MainTab) -> Result<(), String> {
    use tauri::{Emitter, Manager};
    if let Some(menu) = app.get_webview_window(MENU_WINDOW) {
        let _ = menu.hide();
    }
    let main = app.get_webview_window(MAIN_WINDOW).ok_or("main window missing")?;
    main.emit(EVENT_SHOW_TAB, tab).map_err(|e| e.to_string())?;
    if let Err(e) = move_to_cursor_monitor(app, &main) {
        eprintln!("tuckler: could not move the window to the cursor's screen: {e}");
    }
    main.show().map_err(|e| e.to_string())?;
    main.unminimize().map_err(|e| e.to_string())?;
    main.set_focus().map_err(|e| e.to_string())
}

/// Pencere imlecin olduğu ekranda değilse o ekranın ortasına taşınır;
/// zaten oradaysa kullanıcının koyduğu yer korunur.
fn move_to_cursor_monitor(app: &tauri::AppHandle, window: &tauri::WebviewWindow) -> tauri::Result<()> {
    let cursor = app.cursor_position()?;
    let Some(target) = app.monitor_from_point(cursor.x, cursor.y)? else { return Ok(()) };
    let current = window.current_monitor()?;
    let same = current.is_some_and(|m| m.position() == target.position() && m.size() == target.size());
    if same {
        return Ok(());
    }
    let maximized = window.is_maximized()?;
    if maximized {
        window.unmaximize()?;
    }
    // Boyut mantıksal birimde korunur; hedef ekranın ölçeğine çevrilir.
    let logical = window.outer_size()?.to_logical::<f64>(window.scale_factor()?);
    let scale = target.scale_factor();
    let area = target.work_area();
    let w = ((logical.width * scale).round() as u32).min(area.size.width);
    let h = ((logical.height * scale).round() as u32).min(area.size.height);
    let x = area.position.x + (area.size.width - w) as i32 / 2;
    let y = area.position.y + (area.size.height - h) as i32 / 2;
    window.set_position(tauri::PhysicalPosition::new(x, y))?;
    window.set_size(tauri::PhysicalSize::new(w, h))?;
    if maximized {
        window.maximize()?;
    }
    Ok(())
}

/// Menüden: Tab uygulama penceresini (kopyalar), Ctrl+W ayarları açar.
#[tauri::command]
fn open_main(tab: MainTab, app: tauri::AppHandle) -> Result<(), String> {
    show_main(&app, tab)
}

/// Ekran görüntüsü aracının penceresi (`/snip`).
pub const SNIP_WINDOW: &str = "snip";

/// Menüden Ctrl+S: ayara göre Tuckler'ın aracı ya da Windows'un Ekran Alıntısı Aracı.
/// Tuckler'da menü gizlenir, imlecin monitörü yakalanır ve araç o monitörü kaplar.
#[tauri::command]
async fn start_snip(
    app: tauri::AppHandle,
    state: tauri::State<'_, StoreState>,
    snip: tauri::State<'_, snip::SnipState>,
) -> Result<(), String> {
    use tauri::{Emitter, Manager};
    let tool = settings::load(&*lock(&state)?).map(|s| s.screenshot_tool).unwrap_or_default();
    if let Some(menu) = app.get_webview_window(MENU_WINDOW) {
        menu.hide().map_err(|e| e.to_string())?;
    }
    // Menünün kaybolma kareleri görüntüye girmesin.
    std::thread::sleep(std::time::Duration::from_millis(150));
    if tool == settings::ScreenshotTool::Windows {
        use tauri_plugin_opener::OpenerExt;
        return app.opener().open_url("ms-screenclip:", None::<&str>).map_err(|e| e.to_string());
    }
    #[cfg(windows)]
    {
        let shot = snip::capture_cursor_monitor().map_err(|e| e.to_string())?;
        let window = app.get_webview_window(SNIP_WINDOW).ok_or("snip window missing")?;
        let size = serde_json::json!({ "width": shot.width, "height": shot.height });
        window.set_position(tauri::PhysicalPosition::new(shot.x, shot.y)).map_err(|e| e.to_string())?;
        window.set_size(tauri::PhysicalSize::new(shot.width, shot.height)).map_err(|e| e.to_string())?;
        *snip.0.lock().map_err(|_| "snip lock poisoned")? = Some(shot);
        window.show().map_err(|e| e.to_string())?;
        window.set_focus().map_err(|e| e.to_string())?;
        app.emit_to(SNIP_WINDOW, "snip-ready", size).map_err(|e| e.to_string())?;
    }
    Ok(())
}

/// Açık yakalamanın boyutu; yakalama yoksa boş. Araç sayfası görüntüyü almadan önce sorar.
#[tauri::command]
fn snip_size(snip: tauri::State<'_, snip::SnipState>) -> Option<serde_json::Value> {
    let guard = snip.0.lock().ok()?;
    let shot = guard.as_ref()?;
    Some(serde_json::json!({ "width": shot.width, "height": shot.height }))
}

/// Yakalanan görüntünün RGBA pikselleri (yalnızca araç penceresine, bellekten).
#[tauri::command]
fn snip_image(snip: tauri::State<'_, snip::SnipState>) -> Result<tauri::ipc::Response, String> {
    let guard = snip.0.lock().map_err(|_| "snip lock poisoned")?;
    let shot = guard.as_ref().ok_or("no capture")?;
    Ok(tauri::ipc::Response::new(shot.rgba.clone()))
}

/// Araçta Bitir: gövde seçimin RGBA pikselleri, `x-width`/`x-height` başlıkları boyutu,
/// `x-censor` sansür kutuları (JSON, seçime göre).
/// Görüntü panoya (Tuckler işaretiyle, izleyici atlar) ve etkin projeye kaydedilir;
/// sansürsüz orijinal bellekten silinir.
// Async ve ağır iş `spawn_blocking`'te: eşzamanlı komut ana iş parçacığında çalışır ve
// sansür + BMP + pano + kayıt bitene kadar bütün uygulamayı dondururdu.
#[tauri::command]
async fn finish_snip(request: tauri::ipc::Request<'_>, app: tauri::AppHandle) -> Result<(), String> {
    use tauri::Manager;
    let shot = app.state::<snip::SnipState>().take();
    if let Some(w) = app.get_webview_window(SNIP_WINDOW) {
        let _ = w.hide();
    }
    let tauri::ipc::InvokeBody::Raw(rgba) = request.body() else {
        return Err("expected raw pixels".into());
    };
    let header = |name: &str| -> Result<u32, String> {
        request.headers().get(name).and_then(|v| v.to_str().ok()?.parse().ok()).ok_or(format!("missing {name}"))
    };
    let (width, height) = (header("x-width")?, header("x-height")?);
    let (left, top) = (header("x-left").unwrap_or(0), header("x-top").unwrap_or(0));
    // Görüntünün alındığı pencere: seçimin ortasındaki en üstteki; etiket ve bağlar ona göre.
    let window = shot.as_ref().and_then(|s| {
        snip::window_at(&s.windows, (s.x, s.y), (left as i32, top as i32, width as i32, height as i32))
    });
    drop(shot);
    // Sansür burada, son piksellere kesin olarak işlenir; arayüzdeki yalnızca önizleme.
    let boxes: Vec<snip::Censor> = match request.headers().get("x-censor") {
        Some(v) => serde_json::from_str(v.to_str().map_err(|e| e.to_string())?).map_err(|e| e.to_string())?,
        None => Vec::new(),
    };
    let mut rgba = rgba.clone();
    tauri::async_runtime::spawn_blocking(move || {
        snip::apply_censor(width, height, &mut rgba, &boxes);
        let bmp = snip::bmp_from_rgba(width, height, &rgba).ok_or("pixel size mismatch")?;
        drop(rgba);
        let content = watcher::ClipContent::Image { bmp };
        paste::write_clipboard(&content).map_err(|e| e.to_string())?;
        let saved_toast = settings::load(&*lock(&app.state::<StoreState>())?).map(|s| s.saved_toast).unwrap_or(true);
        #[cfg(windows)]
        let (source_app, origin) = match window {
            Some(w) => {
                let app_name = watcher::window_app(w);
                (app_name.clone(), watcher::window_origin(w, app_name.as_deref()))
            }
            None => (None, watcher::Origin::default()),
        };
        #[cfg(not(windows))]
        let (source_app, origin): (Option<String>, watcher::Origin) = (None, watcher::Origin::default());
        let item = watcher::ClipItem {
            hash: content.content_hash(),
            content,
            source_app: source_app.or(Some("tuckler.exe".into())),
            captured_at: std::time::SystemTime::now(),
            origin: watcher::Origin { screenshot: true, ..origin },
        };
        on_recorded(&app, Decision::Record(item), saved_toast).map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Araçta Esc ya da odak kaybı: orijinal silinir, pano değişmez.
#[tauri::command]
fn cancel_snip(app: tauri::AppHandle) {
    use tauri::Manager;
    app.state::<snip::SnipState>().clear();
    if let Some(w) = app.get_webview_window(SNIP_WINDOW) {
        let _ = w.hide();
    }
}

/// Öğeyi yalnızca panoya kopyalar (ana pencereden); yapıştırmaz.
#[cfg(windows)]
#[tauri::command]
async fn copy_item(
    id: i64,
    pin: Option<String>,
    window: tauri::WebviewWindow,
    state: tauri::State<'_, StoreState>,
    vault: tauri::State<'_, vault_cmd::VaultState>,
) -> Result<(), String> {
    let (content, vault_id) = {
        let store = lock(&state)?;
        let content = store.content(id).map_err(|e| e.to_string())?.ok_or("item not found")?;
        (tidy_link(&store, content), store.item_vault(id).map_err(|e| e.to_string())?)
    };
    match vault_id {
        // Kasa token'ı: doğrulamadan sonra gerçek değer kopyalanır.
        Some(vault_id) => {
            let owner = window.hwnd().map_err(|e| e.to_string())?.0 as isize;
            vault_cmd::verify(&state, &vault, pin.as_deref(), owner, &|| {})?;
            let text = vault_cmd::secret(&*lock(&state)?, vault_id)?;
            paste::write_secret(&text).map_err(|e| e.to_string())
        }
        None => {
            paste::write_clipboard(&content).map_err(|e| e.to_string())?;
            relate::set_clipboard_item(Some(id));
            Ok(())
        }
    }
}

/// Bir kopyanın tam metni (önizleme 200 karakterde kesilir): metin ya da
/// dosya yolları alt alta. Kasadaki değerler ve görseller için `None`.
#[tauri::command]
fn item_text(id: i64, state: tauri::State<'_, StoreState>) -> Result<Option<String>, String> {
    let store = lock(&state)?;
    if store.item_vault(id).map_err(|e| e.to_string())?.is_some() {
        return Ok(None);
    }
    Ok(match store.content(id).map_err(|e| e.to_string())? {
        Some(watcher::ClipContent::Text { plain, .. }) => Some(plain),
        Some(watcher::ClipContent::Files(paths)) => {
            Some(paths.iter().map(|p| p.display().to_string()).collect::<Vec<_>>().join("\n"))
        }
        _ => None,
    })
}

/// Kasada olmayan bir metin ya da dosya kopyasının metni; değilse hata.
fn plain_of(store: &Store, id: i64) -> Result<String, String> {
    if store.item_vault(id).map_err(|e| e.to_string())?.is_some() {
        return Err("vault items cannot be changed".into());
    }
    match store.content(id).map_err(|e| e.to_string())?.ok_or("item not found")? {
        watcher::ClipContent::Text { plain, .. } => Ok(plain),
        watcher::ClipContent::Files(paths) => {
            Ok(paths.iter().map(|p| p.display().to_string()).collect::<Vec<_>>().join("\n"))
        }
        watcher::ClipContent::Image { .. } => Err("not text".into()),
    }
}

/// Sağ tık › Copy as: metni dönüştürüp yalnızca panoya koyar (Tuckler işaretiyle,
/// geçmişe yeni kopya eklenmez; asıl kopya değişmez).
#[tauri::command]
async fn copy_transformed(
    id: i64,
    transform: transform::Transform,
    state: tauri::State<'_, StoreState>,
) -> Result<(), String> {
    let (text, html, lang) = {
        let store = lock(&state)?;
        let lang = settings::load(&store).map(|p| i18n::current(&p.language)).unwrap_or("en");
        let html = match store.content(id).map_err(|e| e.to_string())? {
            Some(watcher::ClipContent::Text { html, .. }) => html,
            _ => None,
        };
        (plain_of(&store, id)?, html, lang)
    };
    let plain = transform::apply_html(transform, &text, html.as_deref(), matches!(lang, "tr" | "az")).map_err(|e| e.to_string())?;
    paste::write_clipboard(&watcher::ClipContent::Text { plain, html: None, rtf: None }).map_err(|e| e.to_string())
}

/// Sağ tık › Copy text in image: OCR'ın okuduğu yazı panoya gider.
#[tauri::command]
async fn copy_image_text(id: i64, state: tauri::State<'_, StoreState>) -> Result<(), String> {
    let plain = lock(&state)?.image_text(id).map_err(|e| e.to_string())?.ok_or("no text found in this image")?;
    paste::write_clipboard(&watcher::ClipContent::Text { plain, html: None, rtf: None }).map_err(|e| e.to_string())
}

/// Sağ tık › Combine with another copy: ikisi alt alta yeni bir kopya olur, panoya
/// da gider. İlişkiler yeni kopyaya her kopyadaki gibi kurulur.
#[tauri::command]
async fn combine_items(first: i64, second: i64, app: tauri::AppHandle, state: tauri::State<'_, StoreState>) -> Result<(), String> {
    if first == second {
        return Err("pick another copy".into());
    }
    let (plain, saved_toast) = {
        let store = lock(&state)?;
        let plain = transform::join(&plain_of(&store, first)?, &plain_of(&store, second)?);
        (plain, settings::load(&store).map(|s| s.saved_toast).unwrap_or(true))
    };
    let content = watcher::ClipContent::Text { plain, html: None, rtf: None };
    paste::write_clipboard(&content).map_err(|e| e.to_string())?;
    let item = watcher::ClipItem {
        hash: content.content_hash(),
        content,
        source_app: Some("tuckler.exe".into()),
        captured_at: std::time::SystemTime::now(),
        origin: watcher::Origin::default(),
    };
    on_recorded(&app, Decision::Record(item), saved_toast).map_err(|e| e.to_string())
}

/// Gizli mod: açıkken hiçbir kopya kaydedilmez.
#[derive(Default)]
struct IncognitoState(std::sync::atomic::AtomicBool);

/// Tepsi menüsündeki "Incognito mode" onay kutusu; kısayolla değişince güncellenir.
struct TrayIncognito(tauri::menu::CheckMenuItem<tauri::Wry>);

/// Tepsi menüsünün diğer satırları; dil değişince yazıları yenilenir.
struct TrayItems {
    open: tauri::menu::MenuItem<tauri::Wry>,
    settings: tauri::menu::MenuItem<tauri::Wry>,
    projects: tauri::menu::MenuItem<tauri::Wry>,
    snippets: tauri::menu::MenuItem<tauri::Wry>,
    quit: tauri::menu::MenuItem<tauri::Wry>,
}

/// Tepsi menüsünü verilen dilde yazar.
fn retitle_tray(app: &tauri::AppHandle, lang: &str) {
    use i18n::Text;
    use tauri::Manager;
    if let Some(items) = app.try_state::<TrayItems>() {
        let _ = items.open.set_text(i18n::text(lang, Text::Open));
        let _ = items.settings.set_text(i18n::text(lang, Text::Settings));
        let _ = items.projects.set_text(i18n::text(lang, Text::Projects));
        let _ = items.snippets.set_text(i18n::text(lang, Text::Snippets));
        let _ = items.quit.set_text(i18n::text(lang, Text::Quit));
    }
    if let Some(item) = app.try_state::<TrayIncognito>() {
        let _ = item.0.set_text(i18n::text(lang, Text::Incognito));
    }
}

/// Gizli modu açar/kapatır: durum, tepsi onay kutusu ve ipucu birlikte değişir.
fn set_incognito(app: &tauri::AppHandle, on: bool) {
    use tauri::Manager;
    app.state::<IncognitoState>().0.store(on, std::sync::atomic::Ordering::SeqCst);
    if let Some(item) = app.try_state::<TrayIncognito>() {
        let _ = item.0.set_checked(on);
    }
    let tip = if on { "Tuckler (incognito: not saving)" } else { "Tuckler" };
    if let Some(tray) = app.tray_by_id("tuckler") {
        let _ = tray.set_tooltip(Some(tip));
    }
}

/// Gizli mod kısayolu (varsayılan Ctrl+Alt+Z): gizli modu değiştirir ve imlecin yanında kısa bir bildirim gösterir.
#[cfg(windows)]
fn toggle_incognito(app: &tauri::AppHandle) {
    use tauri::Manager;
    let on = !app.state::<IncognitoState>().0.load(std::sync::atomic::Ordering::SeqCst);
    set_incognito(app, on);
    let info = ToastInfo {
        kind: "notice",
        id: None,
        pinned: false,
        label: if on { "Incognito on: not saving" } else { "Incognito off: saving again" },
        color: String::new(),
        project: String::new(),
        related: 0,
        vault: false,
        topic_ask: Vec::new(),
    };
    if let Err(e) = show_toast(app, info) {
        eprintln!("tuckler: could not show toast: {e}");
    }
}

/// Bildirim genişliği için dil çarpanı.
fn toast_width_factor(app: &tauri::AppHandle) -> f64 {
    use tauri::Manager;
    let lang = app
        .try_state::<StoreState>()
        .and_then(|state| lock(&state).ok().and_then(|store| settings::load(&store).ok()))
        .map_or("en", |s| i18n::current(&s.language));
    match lang {
        "en" | "zh" | "ja" => 1.0,
        _ => 1.35,
    }
}

/// Sistem tepsisi simgesi ve menüsü: Open, Snippets, Projects, Settings, Incognito mode, Quit (OQ-76).
fn build_tray(app: &tauri::App) -> tauri::Result<()> {
    use tauri::menu::{CheckMenuItem, Menu, MenuItem, PredefinedMenuItem};
    use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
    use tauri::Manager;

    use i18n::Text;

    let lang = {
        let state = app.state::<StoreState>();
        lock(&state)
            .ok()
            .and_then(|store| settings::load(&store).ok())
            .map_or("en", |s| i18n::current(&s.language))
    };
    let open_item = MenuItem::with_id(app, "open", i18n::text(lang, Text::Open), true, None::<&str>)?;
    let settings_item = MenuItem::with_id(app, "settings", i18n::text(lang, Text::Settings), true, None::<&str>)?;
    let projects_item = MenuItem::with_id(app, "projects", i18n::text(lang, Text::Projects), true, None::<&str>)?;
    let snippets_item = MenuItem::with_id(app, "snippets", i18n::text(lang, Text::Snippets), true, None::<&str>)?;
    let incognito =
        CheckMenuItem::with_id(app, "incognito", i18n::text(lang, Text::Incognito), true, false, None::<&str>)?;
    let quit = MenuItem::with_id(app, "quit", i18n::text(lang, Text::Quit), true, None::<&str>)?;
    let menu = Menu::with_items(
        app,
        &[
            // Ana penceredeki sekmelerle aynı sıra: Kopyalar, Snippetler, Projeler, Ayarlar.
            &open_item,
            &snippets_item,
            &projects_item,
            &settings_item,
            &incognito,
            &PredefinedMenuItem::separator(app)?,
            &quit,
        ],
    )?;
    let incognito_item = incognito.clone();
    app.manage(TrayIncognito(incognito.clone()));
    app.manage(TrayItems {
        open: open_item.clone(),
        settings: settings_item.clone(),
        projects: projects_item.clone(),
        snippets: snippets_item.clone(),
        quit: quit.clone(),
    });

    let mut tray = TrayIconBuilder::with_id("tuckler")
        .tooltip("Tuckler")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(move |app, event| match event.id().as_ref() {
            id @ ("open" | "settings" | "projects" | "snippets") => {
                let tab = match id {
                    "settings" => MainTab::Settings,
                    "projects" => MainTab::Projects,
                    "snippets" => MainTab::Snippets,
                    _ => MainTab::History,
                };
                if let Err(e) = show_main(app, tab) {
                    eprintln!("tuckler: could not open the window: {e}");
                }
            }
            "incognito" => set_incognito(app, incognito_item.is_checked().unwrap_or(false)),
            "quit" => app.exit(0),
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            // Sol tık uygulama penceresini açar.
            if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } = event
                && let Err(e) = show_main(tray.app_handle(), MainTab::History)
            {
                eprintln!("tuckler: could not open the window: {e}");
            }
        });
    if let Some(icon) = app.default_window_icon() {
        tray = tray.icon(icon.clone());
    }
    tray.build(app)?;
    Ok(())
}

/// İmlecin yanındaki bildirimde gösterilen bilgi.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct ToastInfo {
    /// "saved" ya da "skipped" (şifre algılandı, kaydedilmedi).
    pub kind: &'static str,
    /// Kaydedilen öğe; Pin düğmesi bunu sabitler. "skipped" için yok.
    pub id: Option<i64>,
    /// Öğe zaten sabitlenmiş mi (aynı içerik yeniden kopyalandıysa olabilir).
    pub pinned: bool,
    /// Kopyanın kaydedildiği kategori, ör. "Links" veya "Text".
    pub label: &'static str,
    /// Etkin projenin rengi; logo bu renkte yanıp söner.
    pub color: String,
    /// Etkin projenin adı; Pin'in yanında görünür ve tıklanınca proje listesi açılır.
    pub project: String,
    /// Kopyanın "related" bağlı olduğu öğe sayısı; 0'dan büyükse bildirimde 🔗 görünür.
    pub related: usize,
    /// Uyarıda "Save to vault" düğmesi gösterilsin mi (kasa açık).
    pub vault: bool,
    /// Model konuda emin değilse en olası iki konu; bildirimde düğme olarak sorulur.
    pub topic_ask: Vec<&'static str>,
}

/// Kayıt bildirimi için etkin proje ve related sayısı.
fn saved_toast_info(store: &Store, summary: &ClipSummary) -> ToastInfo {
    let (color, project) = store
        .active_project()
        .ok()
        .map(|p| (p.color, p.name))
        .unwrap_or_else(|| ("#0a64d8".into(), String::new()));
    ToastInfo {
        kind: "saved",
        id: Some(summary.id),
        pinned: summary.pinned,
        label: toast_label(summary),
        color,
        project,
        related: store.related(summary.id).map(|r| r.len()).unwrap_or(0),
        vault: false,
        topic_ask: topic_ask(store, summary.id),
    }
}

/// Model emin olamadıysa sorulacak konular.
fn topic_ask(store: &Store, id: i64) -> Vec<&'static str> {
    if !store.topic_unsure(id).unwrap_or(false) {
        return Vec::new();
    }
    let Ok(Some(text)) = store.text_for_topic(id) else {
        return Vec::new();
    };
    topic::decide(&topic::predict(&text)).ask.into_iter().map(|t| topic::LABELS[t]).collect()
}

/// Bildirimde gösterilecek kategori adı: akıllı kategori varsa o, yoksa tür.
pub fn toast_label(summary: &ClipSummary) -> &'static str {
    match summary.category {
        Some("link") => "Links",
        Some("email") => "Email",
        Some("phone") => "Phones",
        Some("iban") => "IBAN",
        Some("color") => "Colors",
        Some("json") => "JSON",
        Some("path") => "Paths",
        Some("number") => "Numbers",
        Some("date") => "Dates",
        Some("ip") => "IP addresses",
        _ => match summary.kind.as_str() {
            "image" => "Images",
            "files" => "Files",
            _ => "Text",
        },
    }
}

/// Bildirimin son gösterimi; eski zamanlayıcılar yeni bildirimi gizlemesin diye.
#[cfg(windows)]
#[derive(Default)]
struct ToastState(std::sync::atomic::AtomicU64);

/// Biçimsiz mi yapıştırılır: ayar düzse ya da seçerken Shift basılıysa.
fn paste_plain(setting: bool, shift: bool) -> bool {
    setting || shift
}

/// Kaydedilmeyen kopya için bildirim türü ve yazısı; yazı yoksa bildirim çıkmaz.
/// Gizli sekme kendi bildirimini alır: kilit uyarısı değil, ama "Yine de kaydet" var.
fn skip_toast(reason: &SkipReason) -> (&'static str, Option<&'static str>) {
    match reason {
        SkipReason::PasswordManager => ("skipped", Some("Password")),
        SkipReason::PrivateBrowsing => ("private", Some("Copying is disabled in private tabs")),
        SkipReason::Secret(kind) => ("skipped", Some(kind.label())),
        _ => ("skipped", None),
    }
}

/// Düğmeli bildirimler (şifre, gizli sekme) seçim için daha uzun açık kalır.
fn toast_waits_for_a_choice(kind: &str) -> bool {
    matches!(kind, "skipped" | "private")
}

/// Bildirimi imlecin sağ altında, odağı almadan gösterir ve süre dolunca gizler.
/// Ana iş parçacığında çağrılmalıdır.
#[cfg(windows)]
fn show_toast(app: &tauri::AppHandle, info: ToastInfo) -> Result<(), Box<dyn std::error::Error>> {
    use tauri::{Emitter, Manager};
    use windows::Win32::Foundation::HWND;
    use windows::Win32::UI::WindowsAndMessaging::{SetWindowPos, HWND_TOPMOST, SWP_NOACTIVATE, SWP_SHOWWINDOW};

    let window = app.get_webview_window(TOAST_WINDOW).ok_or("toast window missing")?;
    // "skipped" ve "notice" aynı dar boyutta.
    let skipped = info.kind != "saved";
    // Konu soruluyorsa kullanıcıya seçecek zaman kalsın.
    let warning = toast_waits_for_a_choice(info.kind) || !info.topic_ask.is_empty();
    // Menü açıksa bildirim gereksiz; kullanıcı zaten Tuckler'e bakıyor.
    if app.get_webview_window(MENU_WINDOW).map(|m| m.is_visible().unwrap_or(false)).unwrap_or(false) {
        return Ok(());
    }

    const OFFSET: i32 = 18;
    let cursor = app.cursor_position()?;
    let (mut lw, lh) = if skipped { TOAST_SKIPPED_SIZE } else { TOAST_SAVED_SIZE };
    if info.related > 0 {
        // 🔗 göstergesi için yer.
        lw += 48.0;
    }
    if info.kind == "private" {
        // Uzun yazı ve "Save anyway" düğmesi için yer.
        lw += 130.0;
    }
    if info.vault {
        // "Save to vault" düğmesi için yer.
        lw += 104.0;
    }
    if !info.topic_ask.is_empty() {
        // Konu düğmeleri için yer.
        lw += 190.0;
    }
    // Çeviriler İngilizceden uzun olabilir; düğmeler taşmasın diye pencere genişler.
    lw *= toast_width_factor(app);
    let scale = window.scale_factor()?;
    let size = tauri::PhysicalSize::new((lw * scale).round() as u32, (lh * scale).round() as u32);
    let (cx, cy) = (cursor.x as i32, cursor.y as i32);
    let (mut x, mut y) = (cx + OFFSET, cy + OFFSET);
    if let Some(monitor) = app.monitor_from_point(cursor.x, cursor.y)? {
        let a = monitor.work_area();
        let work = radial::Rect { x: a.position.x, y: a.position.y, width: a.size.width, height: a.size.height };
        // place() ortalar; sol üst köşe imlecin sağ altına gelsin diye merkezi kaydır.
        let center = (x + size.width as i32 / 2, y + size.height as i32 / 2);
        (x, y) = radial::place(center, (size.width, size.height), work);
    }

    window.emit(EVENT_TOAST, info)?;
    let hwnd = HWND(window.hwnd()?.0 as *mut _);
    // Tauri'nin show() çağrısı pencereyi etkinleştirebilir; yazılan yerden odak kaçmasın.
    unsafe {
        SetWindowPos(
            hwnd,
            Some(HWND_TOPMOST),
            x,
            y,
            size.width as i32,
            size.height as i32,
            SWP_NOACTIVATE | SWP_SHOWWINDOW,
        )?
    };
    // Yalnızca "kaydedilmedi" uyarısı uzun kalır (düğmeye basmaya vakit olsun);
    // gizli mod gibi kısa notlar "kaydedildi" kadar kalır.
    let duration = if warning { TOAST_SKIPPED_DURATION } else { TOAST_SAVED_DURATION };
    schedule_toast_hide(app, duration);
    Ok(())
}

/// Bildirimi `after` sonra gizler; arada yeni bir gösterim ya da fare girişi olursa iptal olur.
#[cfg(windows)]
fn schedule_toast_hide(app: &tauri::AppHandle, after: std::time::Duration) {
    use std::sync::atomic::Ordering;
    use tauri::Manager;
    let generation = app.state::<ToastState>().0.fetch_add(1, Ordering::SeqCst) + 1;
    let duration = after;
    let handle = app.clone();
    std::thread::spawn(move || {
        std::thread::sleep(duration);
        let app = handle.clone();
        let _ = handle.run_on_main_thread(move || {
            if app.state::<ToastState>().0.load(Ordering::SeqCst) == generation {
                hide_toast(&app);
            }
        });
    });
}

/// Bildirimi gizler. Gösterim SetWindowPos ile yapıldığı için Tauri pencereyi
/// hâlâ gizli sanır ve kendi hide() çağrısı hiçbir şey yapmaz; bu yüzden
/// gizleme de doğrudan Win32 ile yapılır.
#[cfg(windows)]
fn hide_toast(app: &tauri::AppHandle) {
    use tauri::Manager;
    use windows::Win32::Foundation::HWND;
    use windows::Win32::UI::WindowsAndMessaging::{ShowWindow, SW_HIDE};
    let Some(window) = app.get_webview_window(TOAST_WINDOW) else { return };
    if let Ok(handle) = window.hwnd() {
        unsafe {
            let _ = ShowWindow(HWND(handle.0 as *mut _), SW_HIDE);
        }
    }
}

/// Bildirimin yüksekliğini değiştirir (proje listesi açılıp kapanınca).
/// Pencere ekranın altına taşarsa yukarı kaydırılır; odak alınmaz.
#[cfg(windows)]
#[tauri::command]
fn toast_resize(app: tauri::AppHandle, height: f64) -> Result<(), String> {
    use tauri::Manager;
    use windows::Win32::Foundation::HWND;
    use windows::Win32::UI::WindowsAndMessaging::{SetWindowPos, SWP_NOACTIVATE, SWP_NOZORDER};
    let window = app.get_webview_window(TOAST_WINDOW).ok_or("toast window missing")?;
    let scale = window.scale_factor().map_err(|e| e.to_string())?;
    let pos = window.outer_position().map_err(|e| e.to_string())?;
    let size = window.outer_size().map_err(|e| e.to_string())?;
    let h = (height.clamp(TOAST_SAVED_SIZE.1, 400.0) * scale).round() as i32;
    let mut y = pos.y;
    if let Ok(Some(monitor)) = window.current_monitor() {
        let a = monitor.work_area();
        let bottom = a.position.y + a.size.height as i32;
        if y + h > bottom {
            y = (bottom - h).max(a.position.y);
        }
    }
    let hwnd = HWND(window.hwnd().map_err(|e| e.to_string())?.0 as *mut _);
    unsafe {
        SetWindowPos(hwnd, None, pos.x, y, size.width as i32, h, SWP_NOACTIVATE | SWP_NOZORDER)
            .map_err(|e| e.to_string())
    }
}

/// Fare bildirimin üzerindeyken kaybolmasın; çıkınca kısa süre sonra gizlensin.
#[cfg(windows)]
#[tauri::command]
fn toast_hover(app: tauri::AppHandle, hovering: bool) {
    use std::sync::atomic::Ordering;
    use tauri::Manager;
    if hovering {
        // Bekleyen gizleme zamanlayıcısını geçersiz kıl.
        app.state::<ToastState>().0.fetch_add(1, Ordering::SeqCst);
    } else {
        schedule_toast_hide(&app, TOAST_LEAVE_DURATION);
    }
}

/// Pencere tıklanınca etkinleşmesin: bildirimdeki düğmeye basmak yazılan
/// pencereden odağı almaz.
#[cfg(windows)]
fn make_no_activate(window: &tauri::WebviewWindow) -> Result<(), Box<dyn std::error::Error>> {
    use windows::Win32::Foundation::HWND;
    use windows::Win32::UI::WindowsAndMessaging::{GetWindowLongPtrW, SetWindowLongPtrW, GWL_EXSTYLE, WS_EX_NOACTIVATE};
    let hwnd = HWND(window.hwnd()?.0 as *mut _);
    unsafe {
        let style = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
        SetWindowLongPtrW(hwnd, GWL_EXSTYLE, style | WS_EX_NOACTIVATE.0 as isize);
    }
    Ok(())
}

/// Menü açılmadan önce öndeki pencere; yapıştırma oraya yapılır.
#[cfg(windows)]
#[derive(Default)]
struct MenuState(Mutex<Option<paste::WindowId>>);

/// Modern görünümde menü kapanırken kısa bir süre solar; pencere o sırada hâlâ görünür.
/// Bu sürede kısayola basılırsa menü yeniden açılmalı, yok sayılmamalı.
static MENU_FADING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Menü zaten açık mı (kısayol yok sayılır)? Solmakta olan menü açık sayılmaz.
fn menu_already_open(visible: bool, fading: bool) -> bool {
    visible && !fading
}

/// Menü halka ile liste arasında geçti; Cam'da pencere halkada daireye, listede panele kırpılır.
#[tauri::command]
fn menu_round(app: tauri::AppHandle, round: bool) {
    glass::set_ring_view(&app, round);
}

/// Menü solmaya başladı; `close_menu` ya da yeni bir açılış bunu siler.
#[tauri::command]
fn menu_fading() {
    MENU_FADING.store(true, std::sync::atomic::Ordering::SeqCst);
}

/// Windows 11'in çerçevesiz pencerelere çizdiği ince kenarlığı ve köşe
/// yuvarlamasını kapatır; yoksa saydam çemberin etrafında açık bir çizgi görünür.
#[cfg(windows)]
fn remove_window_border(window: &tauri::WebviewWindow) -> Result<(), Box<dyn std::error::Error>> {
    use windows::Win32::Foundation::HWND;
    use windows::Win32::Graphics::Dwm::{
        DwmSetWindowAttribute, DWMWA_BORDER_COLOR, DWMWA_COLOR_NONE, DWMWA_WINDOW_CORNER_PREFERENCE,
        DWMWCP_DONOTROUND,
    };
    // Tauri'nin kullandığı windows sürümü farklı olabilir; ham tanıtıcı üzerinden geçilir.
    let hwnd = HWND(window.hwnd()?.0 as *mut _);
    unsafe {
        let none = DWMWA_COLOR_NONE;
        DwmSetWindowAttribute(hwnd, DWMWA_BORDER_COLOR, &none as *const _ as _, std::mem::size_of_val(&none) as u32)?;
        let corner = DWMWCP_DONOTROUND;
        DwmSetWindowAttribute(
            hwnd,
            DWMWA_WINDOW_CORNER_PREFERENCE,
            &corner as *const _ as _,
            std::mem::size_of_val(&corner) as u32,
        )?;
    }
    Ok(())
}


/// Menüyü imlecin yanında açar. Ana iş parçacığında çağrılmalıdır.
#[cfg(windows)]
fn open_menu(app: &tauri::AppHandle) -> Result<(), Box<dyn std::error::Error>> {
    use tauri::{Emitter, LogicalSize, Manager, PhysicalPosition};

    let window = app.get_webview_window(MENU_WINDOW).ok_or("menu window missing")?;
    let fading = MENU_FADING.swap(false, std::sync::atomic::Ordering::SeqCst);
    if menu_already_open(window.is_visible()?, fading) {
        return Ok(());
    }
    *app.state::<MenuState>().0.lock().map_err(|_| "menu lock poisoned")? = paste::foreground_window();

    let position = {
        let store = app.state::<StoreState>();
        let store = store.0.lock().map_err(|_| "store lock poisoned")?;
        settings::load(&store).map(|s| s.menu_position).unwrap_or_default()
    };
    // Eski sürümün genişlettiği Anime penceresi kalmasın: menü her görünümde kare.
    window.set_size(LogicalSize::new(420.0, 420.0))?;
    let cursor = app.cursor_position()?;
    let size = window.outer_size()?;
    if let Some(monitor) = app.monitor_from_point(cursor.x, cursor.y)? {
        let area = monitor.work_area();
        let work = radial::Rect {
            x: area.position.x,
            y: area.position.y,
            width: area.size.width,
            height: area.size.height,
        };
        // "Center": imlecin olduğu ekranın ortası.
        let anchor = match position {
            settings::MenuPosition::Cursor => (cursor.x as i32, cursor.y as i32),
            settings::MenuPosition::Center => (work.x + work.width as i32 / 2, work.y + work.height as i32 / 2),
        };
        let (x, y) = radial::place(anchor, (size.width, size.height), work);
        window.set_position(PhysicalPosition::new(x, y))?;
    }
    window.show()?;
    window.set_focus()?;
    window.emit(EVENT_MENU_OPENED, ())?;
    Ok(())
}

#[cfg(windows)]
#[tauri::command]
fn close_menu(window: tauri::WebviewWindow) -> Result<(), String> {
    MENU_FADING.store(false, std::sync::atomic::Ordering::SeqCst);
    window.hide().map_err(|e| e.to_string())
}

/// "Yine de kaydet": panoyu şimdi yeniden okur ve şifre işaretini yok sayarak kaydeder.
/// Şifre, kullanıcı bu düğmeye basmadıkça Tuckler'in belleğinde de tutulmaz.
#[cfg(windows)]
#[tauri::command]
async fn save_anyway(
    app: tauri::AppHandle,
    state: tauri::State<'_, StoreState>,
) -> Result<(), String> {
    use tauri::Emitter;
    let snapshot = watcher::read_snapshot().map_err(|e| e.to_string())?;
    let mut summary = record_decision(&state.0, watcher::decide_with_consent(snapshot))?
        .ok_or("clipboard no longer holds anything to save")?;
    // Uyarıya rağmen kaydedilen içerik hassastır ve süresi dolunca silinir.
    {
        let store = lock(&state)?;
        store.mark_sensitive(summary.id).map_err(|e| e.to_string())?;
        // Aynı uygulamada ±2 dakika içinde kopyalananlarla "related" bağı.
        store.auto_link(summary.id).map_err(|e| e.to_string())?;
    }
    summary.sensitive = true;
    // Başka kopyalarla bağlandıysa uyarı, 🔗 sayısıyla "Saved" bildirimine döner;
    // yoksa kapanır. Başarısızlıkta bildirim açık kalır ve "Could not save" yazar.
    let info = saved_toast_info(&*lock(&state)?, &summary);
    if info.related > 0 {
        let handle = app.clone();
        let _ = app.run_on_main_thread(move || {
            if let Err(e) = show_toast(&handle, info) {
                eprintln!("tuckler: could not show toast: {e}");
            }
        });
    } else {
        hide_toast(&app);
    }
    app.emit(EVENT_RECORDED, summary).map_err(|e| e.to_string())
}

/// Öğeyi geçmişten kalıcı olarak siler (proje etiketleri de gider).
#[tauri::command]
fn delete_item(id: i64, state: tauri::State<'_, StoreState>) -> Result<(), String> {
    if lock(&state)?.delete(id).map_err(|e| e.to_string())? {
        Ok(())
    } else {
        Err("item not found".into())
    }
}

/// Seçilen kopyaları birlikte siler; silinen sayısını döndürür.
/// Sağ tık › Not ekle: kopyaya kısa bir not; boş not silinir. Aramada notlar da bulunur.
#[tauri::command]
fn set_note(id: i64, note: String, app: tauri::AppHandle, state: tauri::State<'_, StoreState>) -> Result<(), String> {
    lock(&state)?.set_note(id, &note).map_err(|e| e.to_string())?;
    use tauri::Emitter;
    let _ = app.emit(EVENT_ITEMS_CHANGED, ());
    Ok(())
}

#[tauri::command]
fn delete_items(ids: Vec<i64>, state: tauri::State<'_, StoreState>) -> Result<usize, String> {
    lock(&state)?.delete_many(&ids).map_err(|e| e.to_string())
}

/// Sabitlenmemiş bütün kopyaları siler (kasa kayıtları kalır).
#[tauri::command]
fn clear_unpinned(state: tauri::State<'_, StoreState>) -> Result<usize, String> {
    lock(&state)?.clear_unpinned().map_err(|e| e.to_string())
}

/// Metin kopyasının içeriğini değiştirir; konusu yeniden belirlenir.
#[tauri::command]
async fn edit_item(id: i64, text: String, app: tauri::AppHandle) -> Result<(), String> {
    use tauri::{Emitter, Manager};
    if text.trim().is_empty() {
        return Err("The text is empty".into());
    }
    let state = app.state::<StoreState>();
    let mut store = lock(&state)?;
    match store.edit_text(id, &text).map_err(|e| e.to_string())? {
        storage::Edited::Done => {}
        storage::Edited::NotText => return Err("Only text copies can be edited".into()),
        storage::Edited::Duplicate(_) => return Err("The same text is already in your history".into()),
    }
    label_topics(&store, id);
    drop(store);
    let _ = app.emit(EVENT_ITEMS_CHANGED, ());
    Ok(())
}

/// Sırayla yapıştırma: kopyalar verilen sırayla, her Ctrl+V'de bir sonraki.
/// Kasa kayıtları sıraya alınmaz.
#[tauri::command]
fn start_paste_queue(ids: Vec<i64>, state: tauri::State<'_, StoreState>) -> Result<usize, String> {
    let items = {
        let store = lock(&state)?;
        let mut items = Vec::new();
        for id in ids {
            if store.item_vault(id).map_err(|e| e.to_string())?.is_some() {
                continue;
            }
            if let Some(content) = store.content(id).map_err(|e| e.to_string())? {
                items.push(tidy_link(&store, content));
            }
        }
        items
    };
    let n = items.len();
    paste_queue::start(items).map_err(|e| e.to_string())?;
    Ok(n)
}

#[tauri::command]
fn stop_paste_queue() {
    paste_queue::stop();
}

/// Dosya kopyasını ya da kopyalanmış dosya yolunu Gezgin'de seçili gösterir.
#[tauri::command]
fn reveal_item(id: i64, app: tauri::AppHandle, state: tauri::State<'_, StoreState>) -> Result<(), String> {
    use tauri_plugin_opener::OpenerExt;
    let path = {
        let store = lock(&state)?;
        if store.item_vault(id).map_err(|e| e.to_string())?.is_some() {
            return Err("item not found".into());
        }
        match store.content(id).map_err(|e| e.to_string())? {
            Some(watcher::ClipContent::Files(paths)) => paths.into_iter().next(),
            Some(watcher::ClipContent::Text { plain, .. }) => {
                Some(std::path::PathBuf::from(plain.trim().trim_matches('"')))
            }
            _ => None,
        }
    };
    let path = path.filter(|p| p.is_absolute() && p.exists()).ok_or("That file or folder no longer exists")?;
    app.opener().reveal_item_in_dir(path).map_err(|e| e.to_string())
}

/// Görsel kopyayı her zaman üstte duran küçük bir pencerede ekrana sabitler.
#[tauri::command]
async fn pin_to_screen(id: i64, app: tauri::AppHandle) -> Result<(), String> {
    use tauri::Manager;
    static NEXT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(1);
    let (w, h) = {
        let state = app.state::<StoreState>();
        let store = lock(&state)?;
        match store.content(id).map_err(|e| e.to_string())? {
            Some(watcher::ClipContent::Image { bmp }) => category::bmp_size(&bmp).ok_or("not an image")?,
            _ => return Err("Only images can be pinned".into()),
        }
    };
    // Büyük görüntüler oranı korunarak küçültülür; pencere sonra elle boyutlanabilir.
    let scale = app.primary_monitor().ok().flatten().map_or(1.0, |m| m.scale_factor());
    let (mut lw, mut lh) = (f64::from(w) / scale, f64::from(h) / scale);
    let fit = (900.0 / lw).min(700.0 / lh).min(1.0);
    lw = (lw * fit).max(80.0);
    lh = (lh * fit).max(60.0);
    let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    let window = tauri::WebviewWindowBuilder::new(
        &app,
        format!("pin-{n}"),
        tauri::WebviewUrl::App(format!("pin?id={id}").into()),
    )
    .title("Tuckler pin")
    .inner_size(lw, lh)
    .decorations(false)
    .always_on_top(true)
    .skip_taskbar(true)
    .resizable(true)
    .shadow(true)
    .build()
    .map_err(|e| e.to_string())?;
    if settings::load(&*lock(&app.state::<StoreState>())?).is_ok_and(|s| s.hide_from_capture) {
        let _ = window.set_content_protected(true);
    }
    Ok(())
}

/// Sabitlenen pencerenin görüntüsü (BMP dosyası).
#[tauri::command]
fn pin_image(id: i64, state: tauri::State<'_, StoreState>) -> Result<tauri::ipc::Response, String> {
    match lock(&state)?.content(id).map_err(|e| e.to_string())? {
        Some(watcher::ClipContent::Image { bmp }) => Ok(tauri::ipc::Response::new(bmp)),
        _ => Err("not an image".into()),
    }
}

fn image_bmp(store: &Store, id: i64) -> Result<Vec<u8>, String> {
    match store.content(id).map_err(|e| e.to_string())? {
        Some(watcher::ClipContent::Image { bmp }) => Ok(bmp),
        _ => Err("not an image".into()),
    }
}

/// Önizleme › QR kod: metin ya da dosya yolu kopyasının QR kodu (SVG). Kasa kayıtları gösterilmez.
#[tauri::command]
fn item_qr(id: i64, state: tauri::State<'_, StoreState>) -> Result<String, String> {
    let text = item_text(id, state)?.ok_or("this copy has no text")?;
    qr::svg(&text)
}

/// Önizleme › QR kodu kaydet: PNG ya da JPG (biçim uzantıdan).
#[tauri::command]
fn save_qr(id: i64, path: String, state: tauri::State<'_, StoreState>) -> Result<(), String> {
    let format = match image_export::Format::from_path(&path).ok_or("Choose a .png or .jpg file name")? {
        image_export::Format::Png => image::ImageFormat::Png,
        image_export::Format::Jpg => image::ImageFormat::Jpeg,
    };
    let text = item_text(id, state)?.ok_or("this copy has no text")?;
    std::fs::write(&path, qr::encode(&text, format)?).map_err(|e| e.to_string())
}

/// Önizleme › QR kodu görsel olarak kopyala: yalnızca panoya gider, geçmişe eklenmez.
#[tauri::command]
fn copy_qr(id: i64, state: tauri::State<'_, StoreState>) -> Result<(), String> {
    let text = item_text(id, state)?.ok_or("this copy has no text")?;
    let bmp = qr::encode(&text, image::ImageFormat::Bmp)?;
    paste::write_clipboard(&watcher::ClipContent::Image { bmp }).map_err(|e| e.to_string())
}

/// Sağ tık › QR kodu oku: görseldeki QR kodların metni panoya gider (birden çoksa alt alta).
#[tauri::command]
async fn read_qr(id: i64, state: tauri::State<'_, StoreState>) -> Result<String, String> {
    let bmp = image_bmp(&*lock(&state)?, id)?;
    let found = qr::read(&bmp);
    if found.is_empty() {
        return Err("no QR code found".into());
    }
    let text = found.join("\n");
    paste::write_clipboard(&watcher::ClipContent::Text { plain: text.clone(), html: None, rtf: None })
        .map_err(|e| e.to_string())?;
    Ok(text)
}

/// Önizleme › Kaydet: görsel PNG ya da JPG dosyası olur (biçim uzantıdan), isteğe bağlı küçültülür.
#[tauri::command]
async fn save_image(id: i64, path: String, percent: u32, state: tauri::State<'_, StoreState>) -> Result<(), String> {
    let format = image_export::Format::from_path(&path).ok_or("Choose a .png or .jpg file name")?;
    let bmp = image_bmp(&*lock(&state)?, id)?;
    let bytes = image_export::encode(&bmp, format, percent)?;
    std::fs::write(&path, bytes).map_err(|e| e.to_string())
}

/// Önizleme › Küçültüp kopyala: yalnızca panoya gider, geçmişteki görsel değişmez.
#[tauri::command]
async fn copy_image_resized(id: i64, percent: u32, state: tauri::State<'_, StoreState>) -> Result<(), String> {
    let bmp = image_bmp(&*lock(&state)?, id)?;
    let bmp = image_export::resized_bmp(&bmp, percent)?;
    paste::write_clipboard(&watcher::ClipContent::Image { bmp }).map_err(|e| e.to_string())
}

/// Satırı sürükleyip başka bir uygulamaya bırakmak. Ana iş parçacığında çalışır
/// (OLE sürükle-bırak); bırakılana kadar döner. Kasa kayıtları sürüklenmez.
#[tauri::command]
fn drag_item(id: i64, state: tauri::State<'_, StoreState>) -> Result<bool, String> {
    let content = {
        let store = lock(&state)?;
        if store.item_vault(id).map_err(|e| e.to_string())?.is_some() {
            return Err("vault items cannot be dragged".into());
        }
        tidy_link(&store, store.content(id).map_err(|e| e.to_string())?.ok_or("item not found")?)
    };
    drag::clear_temp();
    #[cfg(windows)]
    {
        let png = match &content {
            watcher::ClipContent::Image { bmp } => Some(image_export::encode(bmp, image_export::Format::Png, 100)?),
            _ => None,
        };
        let path = drag::temp_dir().join(format!("tuckler-{id}.png"));
        let dropped = drag::drag_out(&content, png.as_deref().map(|b| (path.as_path(), b)))?;
        if png.is_some() {
            // Bırakılan uygulama dosyayı okuyabilsin diye bir dakika beklenir.
            std::thread::spawn(|| {
                std::thread::sleep(std::time::Duration::from_secs(60));
                drag::clear_temp();
            });
        }
        Ok(dropped)
    }
    #[cfg(not(windows))]
    {
        let _ = content;
        Err("not supported".into())
    }
}

/// Geri yükleme dosyası: bir sonraki açılışta geçmişin yerine geçer.
const RESTORE_FILE: &str = "history-restore.db";
/// Geri yüklenen yedeğin anahtarı, açılışta asıl anahtarın yerine yazılana kadar.
const RESTORE_KEY_TARGET: &str = "Tuckler/restore-key";

/// Geçmişin şifreli yedeği. Başka bir bilgisayarda açmak için kurtarma anahtarı gerekir.
#[tauri::command]
async fn backup_history(path: String, app: tauri::AppHandle) -> Result<(), String> {
    use tauri::Manager;
    let path = std::path::PathBuf::from(path);
    if !path.extension().is_some_and(|e| e.eq_ignore_ascii_case("tuckler")) {
        return Err("Backups are saved as .tuckler files".into());
    }
    #[cfg(windows)]
    {
        let key = keystore::read(keystore::DEFAULT_TARGET).map_err(|e| e.to_string())?.ok_or("Key not found")?;
        let state = app.state::<StoreState>();
        let store = lock(&state)?;
        store.backup_to(&path, &key).map_err(|e| e.to_string())
    }
    #[cfg(not(windows))]
    {
        let _ = (path, app);
        Err("Not supported".into())
    }
}

/// Yedeği doğrular ve bir sonraki açılış için hazırlar, sonra yeniden başlar. Anahtar
/// boşsa bu bilgisayardaki anahtar denenir. Şimdiki geçmiş silinmez, yanına konur.
#[tauri::command]
async fn restore_history(path: String, key: Option<String>, app: tauri::AppHandle) -> Result<(), String> {
    #[cfg(windows)]
    {
        use tauri::Manager;
        let key = match key.as_deref().map(str::trim).filter(|k| !k.is_empty()) {
            Some(k) => keystore::decode_recovery(k).ok_or("That is not a valid recovery key")?,
            None => keystore::read(keystore::DEFAULT_TARGET).map_err(|e| e.to_string())?.ok_or("Key not found")?,
        };
        let path = std::path::PathBuf::from(path);
        match Store::open(&path, &key) {
            Ok(store) => drop(store),
            Err(storage::StoreError::WrongKeyOrNotADatabase) => {
                return Err("This recovery key does not open that backup".into())
            }
            Err(e) => return Err(e.to_string()),
        }
        let dir = app.path().app_local_data_dir().map_err(|e| e.to_string())?;
        std::fs::copy(&path, dir.join(RESTORE_FILE)).map_err(|e| e.to_string())?;
        keystore::write(RESTORE_KEY_TARGET, &key).map_err(|e| e.to_string())?;
        app.restart();
    }
    #[cfg(not(windows))]
    {
        let _ = (path, key, app);
        Err("Not supported".into())
    }
}

/// Açılışta, hazırlanmış bir geri yükleme varsa onu geçmiş yapar. Eski geçmiş
/// `history-before-restore-<zaman>.db` adıyla kalır.
#[cfg(windows)]
fn apply_pending_restore(dir: &std::path::Path) -> Result<(), Box<dyn std::error::Error>> {
    let pending = dir.join(RESTORE_FILE);
    let Some(key) = keystore::read(RESTORE_KEY_TARGET)? else {
        if pending.exists() {
            std::fs::remove_file(&pending)?;
        }
        return Ok(());
    };
    if pending.is_file() {
        let current = dir.join(DB_FILE);
        if current.exists() {
            let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
            std::fs::rename(&current, dir.join(format!("history-before-restore-{stamp}.db")))?;
        }
        std::fs::rename(&pending, &current)?;
        keystore::write(keystore::DEFAULT_TARGET, &key)?;
    }
    keystore::delete(RESTORE_KEY_TARGET)?;
    Ok(())
}

/// Öğeyi sabitler ya da sabitlemeyi kaldırır. Sabitlenmiş öğeler 3 aylık silmeden muaftır.
#[tauri::command]
fn set_pinned(id: i64, pinned: bool, state: tauri::State<'_, StoreState>) -> Result<(), String> {
    if lock(&state)?.set_pinned(id, pinned).map_err(|e| e.to_string())? {
        Ok(())
    } else {
        Err("item not found".into())
    }
}

/// Bağlantı öğesini varsayılan tarayıcıda açar ve menüyü gizler.
/// Adres içerikten yeniden okunup denetlenir; yalnızca http(s) açılır.
#[tauri::command]
fn open_link(
    id: i64,
    window: tauri::WebviewWindow,
    state: tauri::State<'_, StoreState>,
) -> Result<(), String> {
    use tauri_plugin_opener::OpenerExt;
    let content = lock(&state)?.content(id).map_err(|e| e.to_string())?.ok_or("item not found")?;
    let watcher::ClipContent::Text { plain, .. } = content else {
        return Err("item is not a link".into());
    };
    let url = category::link_url(&plain).ok_or("item is not a link")?;
    {
        let store = lock(&state)?;
        let _ = store.note_slice_use(Slice::Category(category::Category::Link));
    }
    window.hide().map_err(|e| e.to_string())?;
    window.opener().open_url(url, None::<&str>).map_err(|e| e.to_string())
}

/// Öğeyi panoya yazar, menüyü gizler ve önceki pencereye yapıştırır.
#[cfg(windows)]
#[tauri::command]
#[allow(clippy::too_many_arguments)] // Tauri komutu: durumlar ayrı parametre olarak gelir.
async fn paste_item(
    id: i64,
    slice: String,
    // Shift basılıysa ayar ne olursa olsun biçimsiz (düz metin).
    alternate: Option<bool>,
    // Kasa token'ı için, Windows Hello yoksa menüde girilen Tuckler PIN'i.
    pin: Option<String>,
    // Snippetteki `{input:Ad}` değerleri; menü yapıştırmadan önce sorar.
    inputs: Option<HashMap<String, String>>,
    window: tauri::WebviewWindow,
    store: tauri::State<'_, StoreState>,
    menu: tauri::State<'_, MenuState>,
    vault: tauri::State<'_, vault_cmd::VaultState>,
) -> Result<(), String> {
    // Snippetteki `{cursor}`: yapıştırmadan sonra imleç bu kadar sola gider.
    let mut cursor_back: Option<usize> = None;
    let (content, prefs, vault_id) = {
        let store = store.0.lock().map_err(|_| "store lock poisoned".to_string())?;
        let prefs = settings::load(&store).unwrap_or_default();
        if slice == VAULT_SLICE {
            // Menüdeki Vault dilimi: kimlik doğrudan kasa kaydıdır.
            (None, prefs, Some(id))
        } else if slice == SNIPPETS_SLICE {
            // Snippet: değişkenler doldurulur, düz metin olarak yapıştırılır.
            let body = store.snippet(id).map_err(|e| e.to_string())?.ok_or("snippet not found")?.body;
            let counter = store.touch_snippet(id).map_err(|e| e.to_string())?;
            drop(store);
            let expanded = snippet_text(&body, counter, inputs.unwrap_or_default());
            cursor_back = expanded.cursor_back;
            let plain = expanded.text;
            (Some(watcher::ClipContent::Text { plain, html: None, rtf: None }), prefs, None)
        } else {
            let content = tidy_link(&store, store.content(id).map_err(|e| e.to_string())?.ok_or("item not found")?);
            store.note_slice_use(parse_slice(&slice)?).map_err(|e| e.to_string())?;
            (Some(content), prefs, store.item_vault(id).map_err(|e| e.to_string())?)
        }
    };
    // Kasa değeri yapıştırıldıktan sonra pano eski içeriğine döner (OQ-97).
    let mut restore: Option<Option<watcher::ClipContent>> = None;
    if let Some(vault_id) = vault_id {
        // Token: doğrulamadan sonra gerçek değer yapıştırılır. Hello penceresi
        // hedef uygulamanın üstünde açılır; menü önce gizlenir (odak kaybı onu zaten kapatır).
        let owner = menu.0.lock().map_err(|_| "menu lock poisoned".to_string())?.map(|w| w.raw());
        let owner = match owner {
            Some(o) => o,
            None => window.hwnd().map_err(|e| e.to_string())?.0 as isize,
        };
        vault_cmd::verify(&store, &vault, pin.as_deref(), owner, &|| {
            let _ = window.hide();
        })?;
        let text = vault_cmd::secret(&*lock(&store)?, vault_id)?;
        restore = Some(watcher::read_snapshot().ok().and_then(|s| s.content));
        paste::write_secret(&text).map_err(|e| e.to_string())?;
    } else if let Some(content) = content {
        // Uygulamaya göre düz metin: hedef pencerenin uygulaması listedeyse.
        let target_app = menu
            .0
            .lock()
            .ok()
            .and_then(|t| *t)
            .and_then(|t| watcher::window_app(t.raw()));
        let per_app = settings::plain_for(&prefs, target_app.as_deref());
        let plain = paste_plain(prefs.plain_paste || per_app, alternate.unwrap_or(false));
        let content = if plain { paste::plain_only(content) } else { content };
        paste::write_clipboard(&content).map_err(|e| e.to_string())?;
        // Kopya öğesiyse panoda o var; snippet geçmişte değil.
        relate::set_clipboard_item((slice != SNIPPETS_SLICE).then_some(id));
    }
    let target = menu.0.lock().map_err(|_| "menu lock poisoned".to_string())?.take();
    window.hide().map_err(|e| e.to_string())?;
    match target {
        // Otomatik yapıştırma kapalıysa içerik yalnızca panoya gider.
        Some(target) if prefs.auto_paste => {
            paste::paste_to(target).map_err(|e| e.to_string())?;
            // Yapıştır → kopyala bağı için (kasa değeri ve snippet hariç).
            if vault_id.is_none() && slice != SNIPPETS_SLICE {
                relate::note_paste(target.raw(), Some(id));
            }
            if let Some(n) = cursor_back {
                // Hedef yapıştırmayı bitirsin; sonra imleç `{cursor}` noktasına.
                std::thread::sleep(std::time::Duration::from_millis(80));
                paste::press_left(n).map_err(|e| e.to_string())?;
            }
            if let Some(previous) = restore {
                // Hedef uygulama panoyu Ctrl+V'den biraz sonra okur; ondan sonra geri yükle.
                std::thread::sleep(std::time::Duration::from_millis(400));
                match previous {
                    Some(previous) => paste::write_clipboard(&previous),
                    None => paste::clear_clipboard(),
                }
                .map_err(|e| e.to_string())?;
            }
            Ok(())
        }
        Some(_) => Ok(()),
        // Hedef yoksa içerik panoda kalır; kullanıcı kendisi yapıştırabilir.
        None => Ok(()),
    }
}

/// Depoyu açar: anahtar Credential Manager'dan, dosya yerel veri klasöründen.
/// Açılışta saklama süresi dolan öğeler silinir. Geçmiş var ama anahtar yok ya da
/// açmıyorsa (ör. Windows yeniden kuruldu) `None`: yeni anahtar üretilmez, uygulama
/// kurtarma anahtarı sorarak açılır.
#[cfg(windows)]
fn open_store(app: &tauri::App) -> Result<Option<Store>, Box<dyn std::error::Error>> {
    use tauri::Manager;
    let dir = app.path().app_local_data_dir()?;
    // Eski adla (Tucklet) kalan geçmiş ve anahtar yeni yere taşınır.
    if let Some(parent) = dir.parent() {
        let moved = rename::move_data(&parent.join(rename::OLD_IDENTIFIER), &dir)?;
        if moved > 0 {
            eprintln!("tuckler: moved {moved} files from the old Tucklet folder");
        }
    }
    let old_key = keystore::read(rename::OLD_KEY_TARGET)?;
    if let Some(old) = &old_key
        && keystore::read(keystore::DEFAULT_TARGET)?.is_none()
    {
        keystore::write(keystore::DEFAULT_TARGET, old)?;
    }
    std::fs::create_dir_all(&dir)?;
    apply_pending_restore(&dir)?;
    let path = dir.join(DB_FILE);
    let has_history = std::fs::metadata(&path).is_ok_and(|m| m.len() > 0);
    let store = match keystore::read(keystore::DEFAULT_TARGET)? {
        Some(key) => match Store::open(&path, &key) {
            Err(storage::StoreError::WrongKeyOrNotADatabase) if has_history => return Ok(None),
            other => other?,
        },
        None if has_history => return Ok(None),
        None => {
            let key = keystore::generate_key()?;
            keystore::write(keystore::DEFAULT_TARGET, &key)?;
            Store::open(&path, &key)?
        }
    };
    // Geçmiş yeni anahtarla açıldı; eski kayıt artık gereksiz.
    if old_key.is_some() && keystore::read(keystore::DEFAULT_TARGET)? == old_key {
        keystore::delete(rename::OLD_KEY_TARGET)?;
    }
    let purged = store.purge_expired(std::time::SystemTime::now())?;
    if purged > 0 {
        eprintln!("tuckler: {purged} expired items removed");
    }
    enforce_quota(&store);
    Ok(Some(store))
}

/// Pencereleri config'ten oluşturur (tauri.conf.json'da hepsi `"create": false`).
/// Geçmiş açıldıktan sonra çağrılır: pencerelerin ilk komutları (kurtarma durumu,
/// görünüm) depoyu hazır bulur. Bilgisayar yeni açılmışken depo yavaş açılır ve
/// önceden yüklenen pencereler varsayılanlarda kalıyordu.
fn create_windows(app: &tauri::App) -> tauri::Result<()> {
    for config in app.config().app.windows.iter() {
        tauri::WebviewWindowBuilder::from_config(app.handle(), config)?.build()?;
    }
    Ok(())
}

/// Geçmiş açılamadı; uygulama yalnızca kurtarma ekranıyla çalışıyor.
struct RecoveryState(bool);

/// Kurtarma anahtarının kaydedildiğini kullanıcı onayladı mı (ayar anahtarı).
const RECOVERY_SAVED: &str = "recovery_key_saved";

/// Ana pencerenin açılışta bilmesi gerekenler: geçmiş kilitli mi, kurtarma
/// anahtarı henüz gösterilmeli mi.
#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct RecoveryStatus {
    locked: bool,
    show_key: bool,
}

#[tauri::command]
fn recovery_status(app: tauri::AppHandle) -> RecoveryStatus {
    use tauri::Manager;
    let locked = app.try_state::<RecoveryState>().is_some_and(|r| r.0);
    let saved = locked
        || app
            .try_state::<StoreState>()
            .and_then(|s| s.0.lock().ok().and_then(|s| s.setting(RECOVERY_SAVED).ok().flatten()))
            .is_some_and(|v| v == "1");
    RecoveryStatus { locked, show_key: !saved }
}

/// Kurtarma anahtarı (veritabanı anahtarı, okunur biçimde).
#[tauri::command]
fn recovery_key(app: tauri::AppHandle) -> Result<String, String> {
    use tauri::Manager;
    if app.try_state::<RecoveryState>().is_some_and(|r| r.0) {
        return Err("History is locked".into());
    }
    #[cfg(windows)]
    {
        let key = keystore::read(keystore::DEFAULT_TARGET).map_err(|e| e.to_string())?.ok_or("Key not found")?;
        Ok(keystore::encode_recovery(&key))
    }
    #[cfg(not(windows))]
    Err("Not supported".into())
}

/// Kullanıcı kurtarma anahtarını kaydettiğini onayladı; bir daha kendiliğinden gösterilmez.
#[tauri::command]
fn recovery_key_saved(state: tauri::State<'_, StoreState>) -> Result<(), String> {
    state.0.lock().map_err(|e| e.to_string())?.set_setting(RECOVERY_SAVED, "1").map_err(|e| e.to_string())
}

/// Kurtarma anahtarını panoya koyar; geçmişe, Win+V'ye ve diğer pano yöneticilerine girmez.
#[tauri::command]
fn copy_recovery_key(app: tauri::AppHandle) -> Result<(), String> {
    let text = recovery_key(app)?;
    #[cfg(windows)]
    return paste::write_secret(&text).map_err(|e| e.to_string());
    #[cfg(not(windows))]
    {
        let _ = text;
        Err("Not supported".into())
    }
}

fn is_text_file(path: &str) -> bool {
    std::path::Path::new(path).extension().is_some_and(|e| e.eq_ignore_ascii_case("txt"))
}

/// Kurtarma anahtarını kullanıcının seçtiği metin dosyasına yazar.
#[tauri::command]
fn save_recovery_key(path: String, app: tauri::AppHandle) -> Result<(), String> {
    // Yalnızca kaydetme penceresinin önerdiği türde bir dosyaya yazılır; arayüz
    // ele geçirilse bile anahtar başka bir dosyanın üzerine yazılamaz.
    if !is_text_file(&path) {
        return Err("the recovery key can only be saved as a .txt file".into());
    }
    let text = recovery_key(app)?;
    let body = format!(
        "Tuckler recovery key\r\n\r\n{text}\r\n\r\nKeep this somewhere safe, away from this computer. \
         If Windows is reinstalled, Tuckler asks for it to open your history.\r\n"
    );
    std::fs::write(path, body).map_err(|e| e.to_string())
}

/// Kilitli geçmişi kurtarma anahtarıyla açar: anahtar doğruysa Credential Manager'a
/// yazılır ve uygulama yeniden başlar.
#[tauri::command]
fn unlock_with_recovery_key(key: String, app: tauri::AppHandle) -> Result<(), String> {
    #[cfg(windows)]
    {
        use tauri::Manager;
        let key = keystore::decode_recovery(&key).ok_or("That is not a valid recovery key")?;
        let path = app.path().app_local_data_dir().map_err(|e| e.to_string())?.join(DB_FILE);
        match Store::open(&path, &key) {
            Ok(store) => drop(store),
            Err(storage::StoreError::WrongKeyOrNotADatabase) => return Err("This recovery key does not open your history".into()),
            Err(e) => return Err(e.to_string()),
        }
        keystore::write(keystore::DEFAULT_TARGET, &key).map_err(|e| e.to_string())?;
        app.restart();
    }
    #[cfg(not(windows))]
    {
        let _ = (key, app);
        Err("Not supported".into())
    }
}

/// Kilitli geçmişi bırakıp yeniden başlar. Eski dosya silinmez, yanına adı
/// değiştirilerek konur; anahtar sonradan bulunursa geri getirilebilir.
#[tauri::command]
fn start_over_without_history(app: tauri::AppHandle) -> Result<(), String> {
    #[cfg(windows)]
    {
        use tauri::Manager;
        if !app.try_state::<RecoveryState>().is_some_and(|r| r.0) {
            return Err("History is not locked".into());
        }
        let dir = app.path().app_local_data_dir().map_err(|e| e.to_string())?;
        let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
        std::fs::rename(dir.join(DB_FILE), dir.join(format!("history-locked-{stamp}.db"))).map_err(|e| e.to_string())?;
        keystore::delete(keystore::DEFAULT_TARGET).map_err(|e| e.to_string())?;
        app.restart();
    }
    #[cfg(not(windows))]
    {
        let _ = app;
        Err("Not supported".into())
    }
}

/// Hassas öğelerin süresi dolunca silinmesi: açılışta ve sonra 10 dakikada bir.
fn spawn_sensitive_purge(app: tauri::AppHandle) {
    use tauri::{Emitter, Manager};
    std::thread::spawn(move || loop {
        let purged = app.state::<StoreState>().0.lock().ok().and_then(|s| {
            let lifetime = settings::load(&s).ok()?.sensitive_lifetime.duration()?;
            s.purge_sensitive(std::time::SystemTime::now(), lifetime).ok()
        });
        if purged.is_some_and(|n| n > 0) {
            // Açık listeler yenilensin.
            let _ = app.emit(EVENT_ITEMS_CHANGED, ());
        }
        std::thread::sleep(std::time::Duration::from_secs(600));
    });
}

/// Uygulama açık kaldığı sürece izleyiciyi yaşatır; kapanınca Drop durdurur.
#[cfg(windows)]
struct WatcherState(#[allow(dead_code)] Mutex<Option<watcher::WatcherHandle>>);

/// Kısayol kancasını uygulama boyunca yaşatır.
#[cfg(windows)]
struct HotkeyState(Mutex<Option<hotkey::HotkeyHandle>>);

/// Tuckler penceresi öndeyken tuşlar klavye kancasına ulaşmaz; pencere tuşlarını
/// buraya iletir ve kısayollar kancadakiyle aynı durum makinesiyle tanınır.
#[cfg(windows)]
#[derive(Default)]
struct WindowKeys(Mutex<hotkey::Engine>);

/// Pencereden gelen bir tuş olayı. `vk` Windows sanal tuş kodu (sol/sağ değiştiriciler ayrı).
#[tauri::command]
fn window_key(vk: u32, down: bool, time: u32, app: tauri::AppHandle) {
    #[cfg(windows)]
    {
        use tauri::Manager;
        let Some(state) = app.try_state::<HotkeyState>() else { return };
        let Some((bindings, recording)) = state.0.lock().ok().and_then(|g| g.as_ref().and_then(|h| h.bindings())) else {
            return;
        };
        if recording {
            return;
        }
        let Some(keys) = app.try_state::<WindowKeys>() else { return };
        let trigger = match keys.0.lock() {
            Ok(mut engine) => engine.on_key(vk, down, time, &bindings).trigger,
            Err(_) => return,
        };
        if let Some(t) = trigger {
            fire_trigger(&app, t);
        }
    }
    #[cfg(not(windows))]
    let _ = (vk, down, time, app);
}

/// Pencere odağı kaybedince basılı sanılan tuşlar unutulur.
#[tauri::command]
fn window_keys_reset(app: tauri::AppHandle) {
    #[cfg(windows)]
    {
        use tauri::Manager;
        if let Some(keys) = app.try_state::<WindowKeys>()
            && let Ok(mut engine) = keys.0.lock()
        {
            *engine = hotkey::Engine::default();
        }
    }
    #[cfg(not(windows))]
    let _ = app;
}

/// Kancadan ya da pencereden gelen kısayolu çalıştırır. Aynı basış iki yoldan
/// gelirse (ör. gizli mod iki kez değişmesin) 300 ms içindeki tekrarı yok sayılır.
#[cfg(windows)]
fn fire_trigger(app: &tauri::AppHandle, trigger: hotkey::Trigger) {
    use std::time::{Duration, Instant};
    static LAST: Mutex<Option<(hotkey::Trigger, Instant)>> = Mutex::new(None);
    if matches!(trigger, hotkey::Trigger::Menu | hotkey::Trigger::Incognito)
        && let Ok(mut last) = LAST.lock()
    {
        let now = Instant::now();
        if last.is_some_and(|(t, at)| t == trigger && now.duration_since(at) < Duration::from_millis(300)) {
            return;
        }
        *last = Some((trigger, now));
    }
    match trigger {
        hotkey::Trigger::Menu => {
            if let Err(e) = open_menu(app) {
                eprintln!("tuckler: could not open menu: {e}");
            }
        }
        hotkey::Trigger::Incognito => toggle_incognito(app),
        hotkey::Trigger::PasteNth(n) => {
            // Kancanın iş parçacığı bekletilmez.
            let app = app.clone();
            std::thread::spawn(move || {
                if let Err(e) = paste_recent(&app, n as usize) {
                    eprintln!("tuckler: could not paste copy {n}: {e}");
                }
            });
        }
        hotkey::Trigger::Recorded(b) => report_recorded(app, Some(b)),
        hotkey::Trigger::RecordCancelled => report_recorded(app, None),
    }
}

/// Ctrl+Alt+n: etkin projedeki son n. kopya (kasa kayıtları sayılmaz) öndeki pencereye
/// yapıştırılır. Düz metin ayarı ve uygulamaya göre düz metin listesi geçerlidir.
#[cfg(windows)]
fn paste_recent(app: &tauri::AppHandle, n: usize) -> Result<(), String> {
    use tauri::Manager;
    let target = paste::foreground_window().ok_or("no window in front")?;
    let state = app.state::<StoreState>();
    let (id, content, plain, auto) = {
        let store = lock(&state)?;
        let prefs = settings::load(&store).unwrap_or_default();
        let row = store
            .by_slice(Slice::Recent, n + 20)
            .map_err(|e| e.to_string())?
            .into_iter()
            .filter(|r| !r.vault)
            .nth(n.saturating_sub(1))
            .ok_or("there is no such copy")?;
        let content = tidy_link(&store, store.content(row.id).map_err(|e| e.to_string())?.ok_or("item not found")?);
        let plain = paste_plain(prefs.plain_paste, false) || settings::plain_for(&prefs, watcher::window_app(target.raw()).as_deref());
        (row.id, content, plain, prefs.auto_paste)
    };
    let content = if plain { paste::plain_only(content) } else { content };
    paste::write_clipboard(&content).map_err(|e| e.to_string())?;
    relate::set_clipboard_item(Some(id));
    // Kısayolun tuşları hâlâ basılıyken Ctrl+V gönderilmez; bırakılmazsa yalnızca panoda kalır.
    if auto && paste::wait_for_modifiers_up(1500) {
        paste::paste_to(target).map_err(|e| e.to_string())?;
        relate::note_paste(target.raw(), Some(id));
    }
    Ok(())
}

#[cfg(not(windows))]
fn paste_recent(_app: &tauri::AppHandle, _n: usize) -> Result<(), String> {
    Err("not supported".into())
}

/// "Özel…" kaydını başlatır (`true`) ya da bırakır. Kayıt sürerken kısayollar
/// çalışmaz; sonuç `hotkey-recorded` olayıyla gelir.
#[tauri::command]
fn record_hotkey(on: bool, app: tauri::AppHandle) -> Result<(), String> {
    #[cfg(windows)]
    {
        use tauri::Manager;
        let state = app.try_state::<HotkeyState>().ok_or("hotkey hook is not running")?;
        let guard = state.0.lock().map_err(|e| e.to_string())?;
        guard.as_ref().ok_or("hotkey hook is not running")?.set_recording(on);
    }
    #[cfg(not(windows))]
    let _ = (on, app);
    Ok(())
}

/// Kayıtta basılan birleşimi denetler ve ayarlar penceresine bildirir.
#[cfg(windows)]
fn report_recorded(app: &tauri::AppHandle, recorded: Option<hotkey::Binding>) {
    use tauri::Emitter;
    let payload = match recorded {
        None => RecordedHotkey { cancelled: true, hotkey: None, error: None },
        Some(b) => RecordedHotkey { cancelled: false, hotkey: Some(hotkey_info(b)), error: b.check().err().map(String::from) },
    };
    let _ = app.emit(EVENT_HOTKEY_RECORDED, payload);
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_autostart::init(tauri_plugin_autostart::MacosLauncher::LaunchAgent, None))
        .manage(IncognitoState::default())
        .manage(vault_cmd::VaultState::default())
        .invoke_handler(tauri::generate_handler![
            recovery_status,
            recovery_key,
            recovery_key_saved,
            copy_recovery_key,
            save_recovery_key,
            unlock_with_recovery_key,
            start_over_without_history,
            window_key,
            window_keys_reset,
            get_settings,
            change_setting,
            record_hotkey,
            item_text,
            set_autostart,
            save_shortcuts,
            open_main,
            start_snip,
            snip_image,
            snip_size,
            finish_snip,
            cancel_snip,
            user_categories,
            item_thumbnail,
            app_list,
            save_user_category,
            delete_user_category,
            list_snippets,
            save_snippet,
            delete_snippet,
            find_snippets,
            snippet_inputs,
            set_in_user_category,
            item_user_categories,
            user_category_suggestions,
            recent_items,
            related_items,
            related_map,
            set_item_topic,
            topic_map,
            topic_slices,
            set_related,
            menu_slices,
            slice_items,
            search_items,
            open_link,
            delete_item,
            delete_items,
            set_note,
            save_image,
            copy_image_resized,
            drag_item,
            item_qr,
            read_qr,
            save_qr,
            copy_qr,
            clear_unpinned,
            edit_item,
            start_paste_queue,
            stop_paste_queue,
            reveal_item,
            pin_to_screen,
            pin_image,
            backup_history,
            restore_history,
            find_shortcuts,
            run_shortcut,
            vault_cmd::vault_status,
            vault_cmd::vault_set_pin,
            vault_cmd::move_to_vault,
            vault_cmd::save_to_vault,
            vault_cmd::vault_copy,
            vault_cmd::vault_delete,
            vault_cmd::vault_rename,
            vault_cmd::vault_lock,
            toast_switch_project,
            set_pinned,
            list_projects,
            create_project,
            rename_project,
            style_project,
            delete_project,
            set_active_project,
            #[cfg(windows)]
            close_menu,
            menu_fading,
            menu_round,
            get_look,
            #[cfg(windows)]
            paste_item,
            copy_transformed,
            copy_image_text,
            combine_items,
            #[cfg(windows)]
            copy_item,
            #[cfg(windows)]
            save_anyway,
            #[cfg(windows)]
            toast_hover,
            #[cfg(windows)]
            toast_resize
        ])
        .setup(|app| {
            #[cfg(windows)]
            {
                use tauri::{Emitter, Manager};

                // Geçmiş açılamazsa (anahtar kayıp) yalnızca kurtarma ekranı açılır. Komutlar
                // çökmesin diye boş, bellek içi bir depo kullanılır; hiçbir şey diske yazılmaz.
                let opened = open_store(app)?;
                // Eski adla "Windows ile başlat" açıksa yeni adla açık kalır.
                if rename::take_old_autostart() {
                    use tauri_plugin_autostart::ManagerExt;
                    if let Err(e) = app.autolaunch().enable() {
                        eprintln!("tuckler: could not move start with Windows: {e}");
                    }
                }
                let locked = opened.is_none();
                app.manage(RecoveryState(locked));
                let store = match opened {
                    Some(store) => store,
                    None => Store::open_in_memory(&keystore::generate_key()?)?,
                };
                app.manage(StoreState(Mutex::new(store)));
                create_windows(app)?;
                if locked {
                    if let Some(main) = app.get_webview_window(MAIN_WINDOW) {
                        let _ = main.show();
                        let _ = main.set_focus();
                        // Tepsi simgesi yok; pencere kapanınca uygulama da kapanır.
                        let handle = app.handle().clone();
                        main.on_window_event(move |event| {
                            if let tauri::WindowEvent::CloseRequested { .. } = event {
                                handle.exit(0);
                            }
                        });
                    }
                    return Ok(());
                }
                spawn_sensitive_purge(app.handle().clone());
                // Kullanıcı etiketlerinden öğrenilenler modele eklenir, sonra eski kopyalar etiketlenir.
                let delta = app.state::<StoreState>().0.lock().ok().and_then(|s| s.model_delta().ok().flatten());
                if let (Some(delta), Ok(mut m)) = (delta, topic::shared().lock()) {
                    m.load_delta(&delta);
                }
                spawn_topic_backfill(app.handle().clone());
                // Sırayla yapıştırma: arayüz kaçıncı kopyada olunduğunu gösterir.
                let queue_handle = app.handle().clone();
                paste_queue::set_notifier(move |at| {
                    use tauri::Emitter;
                    let _ = queue_handle.emit("paste-queue", at);
                });
                let ocr_handle = app.handle().clone();
                app.manage(ocr::spawn(move |f| ocr::locked(&ocr_handle.state::<StoreState>().0, f)));

                let handle = app.handle().clone();
                let watcher = watcher::spawn(move |decision| {
                    // Yeni bir dış kopya sırayla yapıştırmayı bitirir (kendi yazdıklarımız değil).
                    if !matches!(decision, Decision::Skip(watcher::SkipReason::OwnWrite)) {
                        paste_queue::stop();
                    }
                    // Gizli modda hiçbir kopya kaydedilmez ve bildirim çıkmaz.
                    if handle.state::<IncognitoState>().0.load(std::sync::atomic::Ordering::SeqCst) {
                        relate::set_clipboard_item(None);
                        return;
                    }
                    let prefs = handle
                        .state::<StoreState>()
                        .0
                        .lock()
                        .ok()
                        .and_then(|s| settings::load(&s).ok())
                        .unwrap_or_default();
                    let toasts = (prefs.saved_toast, prefs.skipped_toast);
                    // Hariç tutulan uygulamaların kopyaları sessizce atlanır.
                    if let Decision::Record(item) = &decision
                        && settings::is_excluded(&prefs, item.source_app.as_deref())
                    {
                        relate::set_clipboard_item(None);
                        return;
                    }
                    let decision =
                        watcher::screen_secrets(decision, prefs.secret_sensitivity, prefs.personal_secrets);
                    // Panoda artık kayıtlı bir öğe yok (Tuckler'in kendi yazdığı hariç); sonraki
                    // Ctrl+V bir öğeyle bağ kurmasın.
                    if let Decision::Skip(reason) = &decision
                        && *reason != SkipReason::OwnWrite
                    {
                        relate::set_clipboard_item(None);
                    }
                    let result = match &decision {
                        Decision::Skip(SkipReason::OwnWrite) => Ok(()),
                        Decision::Skip(reason) => {
                            let (kind, label) = skip_toast(reason);
                            if let (Some(label), true) = (label, toasts.1) {
                                let info = ToastInfo {
                                    kind,
                                    id: None,
                                    pinned: false,
                                    label,
                                    color: String::new(),
                                    project: String::new(),
                                    related: 0,
                                    // Kasa açıksa uyarıda "Save to vault" da görünür.
                                    vault: prefs.vault_enabled,
                                    topic_ask: Vec::new(),
                                };
                                let app = handle.clone();
                                let _ = handle.run_on_main_thread(move || {
                                    if let Err(e) = show_toast(&app, info) {
                                        eprintln!("tuckler: could not show toast: {e}");
                                    }
                                });
                            }
                            handle.emit(EVENT_SKIPPED, skip_reason_code(reason))
                        }
                        Decision::Record(_) => on_recorded(&handle, decision, toasts.0),
                    };
                    if let Err(e) = result {
                        eprintln!("tuckler: could not emit event: {e}");
                    }
                })?;
                app.manage(WatcherState(Mutex::new(Some(watcher))));
                app.manage(snip::SnipState::default());

                build_tray(app)?;
                if let Some(main) = app.get_webview_window(MAIN_WINDOW) {
                    // Kapatma düğmesi pencereyi gizler; uygulama tepside çalışmaya devam eder.
                    let w = main.clone();
                    main.on_window_event(move |event| {
                        if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                            api.prevent_close();
                            let _ = w.hide();
                        }
                    });
                }

                if let Some(snip_window) = app.get_webview_window(SNIP_WINDOW) {
                    // Alt+F4 aracı yok etmez, vazgeçmek gibidir: orijinal silinir, pencere gizlenir.
                    let (w, handle) = (snip_window.clone(), app.handle().clone());
                    snip_window.on_window_event(move |event| {
                        if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                            api.prevent_close();
                            handle.state::<snip::SnipState>().clear();
                            let _ = w.hide();
                        }
                    });
                }
                app.manage(MenuState::default());
                app.manage(ToastState::default());
                if let Some(toast) = app.get_webview_window(TOAST_WINDOW) {
                    // Bildirimdeki düğmeler tıklanabilir ama pencere odağı almaz.
                    if let Err(e) = make_no_activate(&toast) {
                        eprintln!("tuckler: could not make toast non-activating: {e}");
                    }
                    if let Err(e) = remove_window_border(&toast) {
                        eprintln!("tuckler: could not remove toast border: {e}");
                    }
                }
                if let Some(menu) = app.get_webview_window(MENU_WINDOW) {
                    if let Err(e) = remove_window_border(&menu) {
                        eprintln!("tuckler: could not remove menu border: {e}");
                    }
                }
                let handle = app.handle().clone();
                // Kanca iş parçacığı bekletilmemeli; pencere işi ana iş parçacığına bırakılır.
                let bindings = app.state::<StoreState>().0.lock().ok().and_then(|s| settings::load(&s).ok()).map(|s| s.hotkeys).unwrap_or_default();
                let hotkey = hotkey::spawn(bindings, move |trigger| {
                    let app = handle.clone();
                    let _ = handle.run_on_main_thread(move || fire_trigger(&app, trigger));
                })?;
                app.manage(HotkeyState(Mutex::new(Some(hotkey))));
                app.manage(WindowKeys::default());
                // Pencereler ekran kaydında ve paylaşımında görünmesin (varsayılan açık).
                let hide = app.state::<StoreState>().0.lock().ok().and_then(|s| settings::load(&s).ok()).is_none_or(|p| p.hide_from_capture);
                apply_capture_privacy(app.handle(), hide);
                // Cam görünümü: pencerelerin arkasında Windows bulanıklığı.
                let saved = app.state::<StoreState>().0.lock().ok().and_then(|s| settings::load(&s).ok()).unwrap_or_default();
                glass::apply(app.handle(), saved.look, accent::transparency_enabled());
                frame::apply(app.handle(), saved.look, settings::tint(&saved));
            }
            #[cfg(not(windows))]
            create_windows(app)?;
            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}

#[cfg(test)]
mod tests {
    /// Pencereler geçmiş açılmadan yüklenirse ilk komutları depo olmadan çalışır: kurtarma
    /// anahtarı "kaydedilmedi" sanılıp yeniden gösterilir, bildirim penceresi varsayılan
    /// görünümde kalır. Bu yüzden Tauri hiçbir pencereyi kendiliğinden oluşturmaz;
    /// `create_windows` depo hazır olunca hepsini oluşturur.
    #[test]
    fn windows_are_created_only_after_the_store_opens() {
        let conf: serde_json::Value = serde_json::from_str(include_str!("../tauri.conf.json")).unwrap();
        let windows = conf["app"]["windows"].as_array().unwrap();
        assert!(!windows.is_empty());
        for w in windows {
            assert_eq!(w["create"], serde_json::Value::Bool(false), "window {} is created before setup", w["label"]);
        }
    }

    #[test]
    fn recovery_key_goes_only_to_text_files() {
        use super::is_text_file;
        assert!(is_text_file(r"C:\Users\a\Desktop\Tuckler recovery key.txt"));
        assert!(is_text_file("D:/key.TXT"));
        assert!(!is_text_file(r"C:\Windows\System32\drivers\etc\hosts"));
        assert!(!is_text_file("key.txt.exe"));
        assert!(!is_text_file("txt"));
    }

    #[test]
    fn a_fading_menu_opens_again() {
        assert!(menu_already_open(true, false));
        assert!(!menu_already_open(true, true));
        assert!(!menu_already_open(false, false));
    }

    use super::*;
    use std::time::{Duration, UNIX_EPOCH};
    use watcher::{ClipContent, ClipItem};

    fn text(s: &str, ms: u64) -> Decision {
        let content = ClipContent::Text { plain: s.into(), html: None, rtf: None };
        Decision::Record(ClipItem {
            hash: content.content_hash(),
            content,
            source_app: Some("notepad.exe".into()),
            captured_at: UNIX_EPOCH + Duration::from_millis(ms),
            origin: Default::default(),
        })
    }

    fn store() -> Mutex<Store> {
        Mutex::new(Store::open_in_memory(&[1; 32]).unwrap())
    }

    #[test]
    fn recorded_copy_becomes_a_summary_with_db_id() {
        let s = store();
        let summary = record_decision(&s, text("  merhaba ", 1_234)).unwrap().unwrap();
        assert!(summary.id > 0);
        assert_eq!(summary.kind, "text");
        assert_eq!(summary.preview, "merhaba");
        assert_eq!(summary.last_used_at_ms, 1_234);
        assert!(!summary.pinned);
    }

    #[test]
    fn repeated_copy_keeps_its_id() {
        let s = store();
        let a = record_decision(&s, text("x", 1)).unwrap().unwrap();
        let b = record_decision(&s, text("x", 2)).unwrap().unwrap();
        assert_eq!(a.id, b.id);
        assert_eq!(b.last_used_at_ms, 2);
    }

    #[test]
    fn skipped_copy_is_not_stored() {
        let s = store();
        let r = record_decision(&s, Decision::Skip(SkipReason::PasswordManager)).unwrap();
        assert_eq!(r, None);
        assert_eq!(s.lock().unwrap().count().unwrap(), 0);
    }

    #[test]
    fn summary_serializes_camel_case() {
        let s = store();
        let summary = record_decision(&s, text("x", 1)).unwrap().unwrap();
        let json = serde_json::to_value(summary).unwrap();
        for key in ["sourceApp", "lastUsedAtMs", "sizeBytes", "pinned"] {
            assert!(json.get(key).is_some(), "missing {key}");
        }
    }

    #[test]
    fn slices_come_in_usage_order_with_counts() {
        let s = store();
        record_decision(&s, text("https://tuckler.app", 1)).unwrap();
        record_decision(&s, text("not", 2)).unwrap();
        let store = s.lock().unwrap();
        store.note_slice_use(Slice::Category(category::Category::Link)).unwrap();
        let slices = slices_in_order(&store).unwrap();
        let si = |id: &str, count| SliceInfo { id: id.into(), count, name: None };
        assert_eq!(slices[0], si("recent", 2));
        assert_eq!(slices[1], si("topics", 0));
        assert_eq!(slices[2], si("link", 1));
        assert!(!slices.iter().any(|s| s.id == "project"));
        assert!(slices.iter().any(|s| *s == si("files", 0)));
        assert!(parse_slice("nope").is_err());
    }

    #[test]
    fn new_project_becomes_active_and_only_one_is_marked() {
        let s = store();
        let store = s.lock().unwrap();
        let p = store.create_project("Tez").unwrap();
        store.set_active_project(p.id).unwrap();
        let list = projects_with_active(&store).unwrap();
        assert_eq!(list.iter().filter(|p| p.active).count(), 1);
        assert!(list.iter().any(|x| x.active && x.name == "Tez"));
        let json = serde_json::to_value(&list[0]).unwrap();
        assert!(json.get("isDefault").is_some());
    }

    #[test]
    fn shift_always_pastes_plain() {
        // (ayar düz mü, Shift) -> düz yapıştır
        assert!(!paste_plain(false, false));
        assert!(paste_plain(true, false));
        assert!(paste_plain(false, true));
        assert!(paste_plain(true, true));
    }

    #[test]
    fn a_private_tab_copy_gets_its_own_toast_with_save_anyway() {
        assert_eq!(skip_toast(&SkipReason::PrivateBrowsing), ("private", Some("Copying is disabled in private tabs")));
        assert_eq!(skip_toast(&SkipReason::PasswordManager), ("skipped", Some("Password")));
        assert_eq!(skip_toast(&SkipReason::Empty), ("skipped", None));
        assert!(toast_waits_for_a_choice("private"));
        assert!(toast_waits_for_a_choice("skipped"));
        assert!(!toast_waits_for_a_choice("notice"));
    }

    #[test]
    fn toast_label_prefers_category_then_kind() {
        let s = store();
        let link = record_decision(&s, text("https://tuckler.app", 1)).unwrap().unwrap();
        let plain = record_decision(&s, text("merhaba", 2)).unwrap().unwrap();
        assert_eq!(toast_label(&link), "Links");
        assert_eq!(toast_label(&plain), "Text");
        let mut image = plain.clone();
        image.kind = "image".into();
        assert_eq!(toast_label(&image), "Images");
    }

    #[test]
    fn skip_codes_never_leak_content() {
        assert_eq!(skip_reason_code(&SkipReason::PasswordManager), "password-manager");
        assert_eq!(skip_reason_code(&SkipReason::PrivateBrowsing), "private-browsing");
        assert_eq!(skip_reason_code(&SkipReason::TooLarge { bytes: 99 }), "too-large");
    }
}
