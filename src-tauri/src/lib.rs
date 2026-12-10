pub mod watcher;

use std::time::UNIX_EPOCH;

use serde::Serialize;
use watcher::{ClipContent, ClipItem, Decision, SkipReason};

/// Arayüze gönderilen olayların adları.
pub const EVENT_RECORDED: &str = "clip-recorded";
pub const EVENT_SKIPPED: &str = "clip-skipped";

/// Önizleme metninin en fazla kaç karakter olacağı.
const PREVIEW_CHARS: usize = 200;

/// Kaydedilen bir öğenin arayüze giden özeti. Tam içerik depolama
/// modülü gelene kadar Rust tarafında kalır; arayüz yalnızca önizleme görür.
#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ClipSummary {
    pub id: String,
    pub kind: &'static str,
    pub preview: String,
    pub size_bytes: usize,
    pub source_app: Option<String>,
    pub captured_at_ms: u64,
}

impl ClipSummary {
    pub fn from_item(item: &ClipItem) -> Self {
        let preview = match &item.content {
            ClipContent::Text { plain, .. } => truncate_chars(plain.trim(), PREVIEW_CHARS),
            ClipContent::Files(paths) => {
                let names: Vec<String> = paths
                    .iter()
                    .map(|p| {
                        p.file_name()
                            .map(|n| n.to_string_lossy().into_owned())
                            .unwrap_or_else(|| p.display().to_string())
                    })
                    .collect();
                truncate_chars(&names.join(", "), PREVIEW_CHARS)
            }
            ClipContent::Image { bmp } => format!("Image ({} KB)", bmp.len().div_ceil(1024)),
        };
        let kind = match &item.content {
            ClipContent::Text { .. } => "text",
            ClipContent::Files(_) => "files",
            ClipContent::Image { .. } => "image",
        };
        Self {
            id: item.hash.iter().map(|b| format!("{b:02x}")).collect(),
            kind,
            preview,
            size_bytes: item.content.size_bytes(),
            source_app: item.source_app.clone(),
            captured_at_ms: item
                .captured_at
                .duration_since(UNIX_EPOCH)
                .map(|d| d.as_millis() as u64)
                .unwrap_or(0),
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

fn truncate_chars(s: &str, max: usize) -> String {
    match s.char_indices().nth(max) {
        Some((idx, _)) => format!("{}…", &s[..idx]),
        None => s.to_string(),
    }
}

/// İzleyicinin verdiği kararı arayüze olay olarak iletir.
#[cfg(windows)]
fn forward_decision(app: &tauri::AppHandle, decision: Decision) {
    use tauri::Emitter;
    let result = match &decision {
        Decision::Record(item) => app.emit(EVENT_RECORDED, ClipSummary::from_item(item)),
        // Kendi yazdığımız kopyalar sessizce atlanır.
        Decision::Skip(SkipReason::OwnWrite) => Ok(()),
        Decision::Skip(reason) => app.emit(EVENT_SKIPPED, skip_reason_code(reason)),
    };
    if let Err(e) = result {
        eprintln!("tucklet: olay gönderilemedi: {e}");
    }
}

/// Uygulama açık kaldığı sürece izleyiciyi yaşatır; kapanınca Drop durdurur.
#[cfg(windows)]
struct WatcherState(#[allow(dead_code)] std::sync::Mutex<Option<watcher::WatcherHandle>>);

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .setup(|app| {
            #[cfg(windows)]
            {
                use tauri::Manager;
                let handle = app.handle().clone();
                let watcher = watcher::spawn(move |decision| forward_decision(&handle, decision))?;
                app.manage(WatcherState(std::sync::Mutex::new(Some(watcher))));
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
    use std::path::PathBuf;
    use std::time::{Duration, SystemTime};

    fn item(content: ClipContent) -> ClipItem {
        ClipItem {
            hash: content.content_hash(),
            content,
            source_app: Some("notepad.exe".into()),
            captured_at: UNIX_EPOCH + Duration::from_millis(1_700_000_000_123),
        }
    }

    #[test]
    fn text_summary_has_trimmed_preview_and_hex_id() {
        let s = ClipSummary::from_item(&item(ClipContent::Text {
            plain: "  merhaba  ".into(),
            html: None,
            rtf: None,
        }));
        assert_eq!(s.kind, "text");
        assert_eq!(s.preview, "merhaba");
        assert_eq!(s.id.len(), 64);
        assert!(s.id.chars().all(|c| c.is_ascii_hexdigit()));
        assert_eq!(s.source_app.as_deref(), Some("notepad.exe"));
        assert_eq!(s.captured_at_ms, 1_700_000_000_123);
    }

    #[test]
    fn long_text_preview_is_cut_on_char_boundary() {
        let s = ClipSummary::from_item(&item(ClipContent::Text {
            plain: "ğ".repeat(500),
            html: None,
            rtf: None,
        }));
        assert_eq!(s.preview.chars().count(), PREVIEW_CHARS + 1);
        assert!(s.preview.ends_with('…'));
    }

    #[test]
    fn files_preview_lists_names() {
        let s = ClipSummary::from_item(&item(ClipContent::Files(vec![
            PathBuf::from(r"C:\a\rapor.pdf"),
            PathBuf::from(r"C:\b\foto.png"),
        ])));
        assert_eq!(s.kind, "files");
        assert_eq!(s.preview, "rapor.pdf, foto.png");
    }

    #[test]
    fn image_preview_shows_size() {
        let s = ClipSummary::from_item(&item(ClipContent::Image { bmp: vec![0; 2048] }));
        assert_eq!(s.kind, "image");
        assert_eq!(s.preview, "Image (2 KB)");
    }

    #[test]
    fn summary_serializes_camel_case() {
        let mut it = item(ClipContent::Text { plain: "x".into(), html: None, rtf: None });
        it.captured_at = SystemTime::UNIX_EPOCH;
        let json = serde_json::to_value(ClipSummary::from_item(&it)).unwrap();
        assert!(json.get("sourceApp").is_some());
        assert!(json.get("capturedAtMs").is_some());
        assert!(json.get("sizeBytes").is_some());
    }

    #[test]
    fn skip_codes_never_leak_content() {
        assert_eq!(skip_reason_code(&SkipReason::PasswordManager), "password-manager");
        assert_eq!(skip_reason_code(&SkipReason::TooLarge { bytes: 99 }), "too-large");
    }
}
