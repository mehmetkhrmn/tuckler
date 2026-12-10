pub mod keystore;
pub mod storage;
pub mod watcher;

use std::sync::Mutex;

use serde::Serialize;
use storage::{Row, Store};
use watcher::{Decision, SkipReason};

/// Arayüze gönderilen olayların adları.
pub const EVENT_RECORDED: &str = "clip-recorded";
pub const EVENT_SKIPPED: &str = "clip-skipped";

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

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .invoke_handler(tauri::generate_handler![recent_items])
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
    fn skip_codes_never_leak_content() {
        assert_eq!(skip_reason_code(&SkipReason::PasswordManager), "password-manager");
        assert_eq!(skip_reason_code(&SkipReason::TooLarge { bytes: 99 }), "too-large");
    }
}
