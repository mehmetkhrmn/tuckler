pub mod category;
pub mod hotkey;
pub mod keystore;
pub mod paste;
pub mod radial;
pub mod storage;
pub mod watcher;

use std::sync::Mutex;

use serde::Serialize;
use storage::{Row, Slice, Store};
use watcher::{Decision, SkipReason};

/// Arayüze gönderilen olayların adları.
pub const EVENT_RECORDED: &str = "clip-recorded";
pub const EVENT_SKIPPED: &str = "clip-skipped";

/// Menü açıldığında menü penceresine gönderilen olay.
pub const EVENT_MENU_OPENED: &str = "menu-opened";

/// Dairesel menü penceresinin etiketi (tauri.conf.json).
pub const MENU_WINDOW: &str = "menu";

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
        }
    }
}

/// Atlanan kopyanın nedeni. İçerik asla gönderilmez.
pub fn skip_reason_code(reason: &SkipReason) -> &'static str {
    match reason {
        SkipReason::OwnWrite => "own-write",
        SkipReason::PasswordManager => "password-manager",
        SkipReason::Empty => "empty",
        SkipReason::TooLarge { .. } => "too-large",
    }
}

/// Uygulama boyunca paylaşılan depo.
struct StoreState(Mutex<Store>);

/// Kaydı depoya yazar ve arayüze bildirilecek özeti döndürür.
fn record_decision(store: &Mutex<Store>, decision: Decision) -> Result<Option<ClipSummary>, String> {
    let Decision::Record(item) = decision else {
        return Ok(None);
    };
    let mut store = store.lock().map_err(|_| "store lock poisoned".to_string())?;
    let id = store.record(&item).map_err(|e| e.to_string())?.id();
    Ok(store.row(id).map_err(|e| e.to_string())?.map(ClipSummary::from))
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
    pub id: &'static str,
    pub count: usize,
}

/// Dilimleri kullanım sırasıyla, öğe sayılarıyla birlikte verir.
fn slices_in_order(store: &Store) -> Result<Vec<SliceInfo>, String> {
    let counts: std::collections::HashMap<_, _> = store.slice_counts().map_err(|e| e.to_string())?.into_iter().collect();
    let order = store.slice_order().map_err(|e| e.to_string())?;
    Ok(order
        .into_iter()
        .map(|s| SliceInfo { id: s.id(), count: counts.get(&s).copied().unwrap_or(0) })
        .collect())
}

fn parse_slice(id: &str) -> Result<Slice, String> {
    Slice::from_id(id).ok_or_else(|| format!("unknown slice: {id}"))
}

#[tauri::command]
fn menu_slices(state: tauri::State<'_, StoreState>) -> Result<Vec<SliceInfo>, String> {
    let store = state.0.lock().map_err(|_| "store lock poisoned".to_string())?;
    slices_in_order(&store)
}

#[tauri::command]
fn slice_items(slice: String, state: tauri::State<'_, StoreState>) -> Result<Vec<ClipSummary>, String> {
    let slice = parse_slice(&slice)?;
    let store = state.0.lock().map_err(|_| "store lock poisoned".to_string())?;
    let rows = store.by_slice(slice, SLICE_ITEMS).map_err(|e| e.to_string())?;
    Ok(rows.into_iter().map(ClipSummary::from).collect())
}

#[tauri::command]
fn search_items(query: String, state: tauri::State<'_, StoreState>) -> Result<Vec<ClipSummary>, String> {
    let store = state.0.lock().map_err(|_| "store lock poisoned".to_string())?;
    let rows = store.search(&query, SLICE_ITEMS).map_err(|e| e.to_string())?;
    Ok(rows.into_iter().map(ClipSummary::from).collect())
}

/// Menü açılmadan önce öndeki pencere; yapıştırma oraya yapılır.
#[cfg(windows)]
#[derive(Default)]
struct MenuState(Mutex<Option<paste::WindowId>>);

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
    use tauri::{Emitter, Manager, PhysicalPosition};

    let window = app.get_webview_window(MENU_WINDOW).ok_or("menu window missing")?;
    if window.is_visible()? {
        return Ok(());
    }
    *app.state::<MenuState>().0.lock().map_err(|_| "menu lock poisoned")? = paste::foreground_window();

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
        let (x, y) = radial::place((cursor.x as i32, cursor.y as i32), (size.width, size.height), work);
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
    window.hide().map_err(|e| e.to_string())
}

/// Öğeyi panoya yazar, menüyü gizler ve önceki pencereye yapıştırır.
#[cfg(windows)]
#[tauri::command]
async fn paste_item(
    id: i64,
    slice: String,
    window: tauri::WebviewWindow,
    store: tauri::State<'_, StoreState>,
    menu: tauri::State<'_, MenuState>,
) -> Result<(), String> {
    let slice = parse_slice(&slice)?;
    let content = {
        let store = store.0.lock().map_err(|_| "store lock poisoned".to_string())?;
        let content = store.content(id).map_err(|e| e.to_string())?.ok_or("item not found")?;
        store.note_slice_use(slice).map_err(|e| e.to_string())?;
        content
    };
    paste::write_clipboard(&content).map_err(|e| e.to_string())?;
    let target = menu.0.lock().map_err(|_| "menu lock poisoned".to_string())?.take();
    window.hide().map_err(|e| e.to_string())?;
    match target {
        Some(target) => paste::paste_to(target).map_err(|e| e.to_string()),
        // Hedef yoksa içerik panoda kalır; kullanıcı kendisi yapıştırabilir.
        None => Ok(()),
    }
}

/// Depoyu açar: anahtar Credential Manager'dan, dosya yerel veri klasöründen.
/// Açılışta saklama süresi dolan öğeler silinir.
#[cfg(windows)]
fn open_store(app: &tauri::App) -> Result<Store, Box<dyn std::error::Error>> {
    use tauri::Manager;
    let dir = app.path().app_local_data_dir()?;
    std::fs::create_dir_all(&dir)?;
    let (key, _created) = keystore::load_or_create(keystore::DEFAULT_TARGET)?;
    let store = Store::open(&dir.join(DB_FILE), &key)?;
    let purged = store.purge_expired(std::time::SystemTime::now())?;
    if purged > 0 {
        eprintln!("tucklet: {purged} expired items removed");
    }
    Ok(store)
}

/// Uygulama açık kaldığı sürece izleyiciyi yaşatır; kapanınca Drop durdurur.
#[cfg(windows)]
struct WatcherState(#[allow(dead_code)] Mutex<Option<watcher::WatcherHandle>>);

/// Kısayol kancasını uygulama boyunca yaşatır.
#[cfg(windows)]
struct HotkeyState(#[allow(dead_code)] Mutex<Option<hotkey::HotkeyHandle>>);

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .invoke_handler(tauri::generate_handler![
            recent_items,
            menu_slices,
            slice_items,
            search_items,
            #[cfg(windows)]
            close_menu,
            #[cfg(windows)]
            paste_item
        ])
        .setup(|app| {
            #[cfg(windows)]
            {
                use tauri::{Emitter, Manager};

                app.manage(StoreState(Mutex::new(open_store(app)?)));

                let handle = app.handle().clone();
                let watcher = watcher::spawn(move |decision| {
                    let result = match &decision {
                        Decision::Skip(SkipReason::OwnWrite) => Ok(()),
                        Decision::Skip(reason) => handle.emit(EVENT_SKIPPED, skip_reason_code(reason)),
                        Decision::Record(_) => {
                            let state = handle.state::<StoreState>();
                            match record_decision(&state.0, decision) {
                                Ok(Some(summary)) => handle.emit(EVENT_RECORDED, summary),
                                Ok(None) => Ok(()),
                                Err(e) => {
                                    eprintln!("tucklet: could not save item: {e}");
                                    Ok(())
                                }
                            }
                        }
                    };
                    if let Err(e) = result {
                        eprintln!("tucklet: could not emit event: {e}");
                    }
                })?;
                app.manage(WatcherState(Mutex::new(Some(watcher))));

                app.manage(MenuState::default());
                if let Some(menu) = app.get_webview_window(MENU_WINDOW) {
                    if let Err(e) = remove_window_border(&menu) {
                        eprintln!("tucklet: could not remove menu border: {e}");
                    }
                }
                let handle = app.handle().clone();
                // Kanca iş parçacığı bekletilmemeli; pencere işi ana iş parçacığına bırakılır.
                let hotkey = hotkey::spawn(move || {
                    let app = handle.clone();
                    let _ = handle.run_on_main_thread(move || {
                        if let Err(e) = open_menu(&app) {
                            eprintln!("tucklet: could not open menu: {e}");
                        }
                    });
                })?;
                app.manage(HotkeyState(Mutex::new(Some(hotkey))));
            }
            #[cfg(not(windows))]
            let _ = app;
            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}

#[cfg(test)]
mod tests {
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
        record_decision(&s, text("https://tucklet.app", 1)).unwrap();
        record_decision(&s, text("not", 2)).unwrap();
        let store = s.lock().unwrap();
        store.note_slice_use(Slice::Category(category::Category::Link)).unwrap();
        let slices = slices_in_order(&store).unwrap();
        assert_eq!(slices[0], SliceInfo { id: "recent", count: 2 });
        assert_eq!(slices[1], SliceInfo { id: "link", count: 1 });
        assert!(slices.iter().any(|s| *s == SliceInfo { id: "files", count: 0 }));
        assert!(parse_slice("nope").is_err());
    }

    #[test]
    fn skip_codes_never_leak_content() {
        assert_eq!(skip_reason_code(&SkipReason::PasswordManager), "password-manager");
        assert_eq!(skip_reason_code(&SkipReason::TooLarge { bytes: 99 }), "too-large");
    }
}
