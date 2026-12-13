//! Gerçek Windows panosuyla entegrasyon testleri.
//!
//! Bu testler kullanıcının panosunu değiştirir; bu yüzden varsayılan olarak
//! çalışmaz. Çalıştırmak için:
//!
//! ```text
//! cargo test --test watcher_windows -- --ignored --test-threads=1
//! ```
//!
//! Her test başlamadan önce panodaki metni saklar ve bitince geri yazar.

#![cfg(windows)]

use std::sync::mpsc;
use std::time::Duration;

use clipboard_win::{formats, raw, Clipboard, Setter};
use tuckler_lib::watcher::{
    self, ClipContent, Decision, SkipReason, EXCLUDE_FORMAT, HISTORY_FORMAT, OWN_MARKER_FORMAT,
};

/// Test bitince önceki pano metnini geri yazar.
struct RestoreClipboard(Option<String>);

impl RestoreClipboard {
    fn save() -> Self {
        Self(clipboard_win::get_clipboard_string().ok())
    }
}

impl Drop for RestoreClipboard {
    fn drop(&mut self) {
        if let Some(text) = &self.0 {
            let _ = clipboard_win::set_clipboard_string(text);
        }
    }
}

/// Panoya metin ve isteğe bağlı bir özel format yazar.
fn write_text_with_marker(text: &str, marker: Option<(&str, &[u8])>) {
    let _clip = Clipboard::new_attempts(10).expect("open clipboard");
    raw::empty().expect("empty clipboard");
    formats::Unicode.write_clipboard(&text).expect("write text");
    if let Some((name, data)) = marker {
        let format = raw::register_format(name).expect("register format").get();
        raw::set_without_clear(format, data).expect("write marker");
    }
}

#[test]
#[ignore = "kullanıcının panosunu değiştirir"]
fn snapshot_reads_plain_text() {
    let _restore = RestoreClipboard::save();
    write_text_with_marker("tuckler entegrasyon testi", None);

    let snapshot = watcher::read_snapshot().expect("read snapshot");
    assert!(!snapshot.markers.set_by_password_manager());
    match snapshot.content {
        Some(ClipContent::Text { plain, .. }) => assert_eq!(plain, "tuckler entegrasyon testi"),
        other => panic!("expected text, got {other:?}"),
    }
}

#[test]
#[ignore = "kullanıcının panosunu değiştirir"]
fn password_manager_marker_hides_content() {
    let _restore = RestoreClipboard::save();
    write_text_with_marker("S3cr3t!pass", Some((EXCLUDE_FORMAT, &[0])));

    let snapshot = watcher::read_snapshot().expect("read snapshot");
    assert!(snapshot.markers.exclude_from_monitor);
    assert!(snapshot.content.is_none(), "işaretli şifre okunmamalı");
    assert_eq!(watcher::decide(snapshot), Decision::Skip(SkipReason::PasswordManager));
}

#[test]
#[ignore = "kullanıcının panosunu değiştirir"]
fn history_dword_zero_is_detected() {
    let _restore = RestoreClipboard::save();
    write_text_with_marker("S3cr3t!pass", Some((HISTORY_FORMAT, &0u32.to_le_bytes())));

    let snapshot = watcher::read_snapshot().expect("read snapshot");
    assert!(snapshot.markers.history_disallowed);
    assert_eq!(watcher::decide(snapshot), Decision::Skip(SkipReason::PasswordManager));
}

#[test]
#[ignore = "kullanıcının panosunu değiştirir"]
fn own_marker_is_skipped() {
    let _restore = RestoreClipboard::save();
    write_text_with_marker("Tuckler yapıştırdı", Some((OWN_MARKER_FORMAT, &[1])));

    let snapshot = watcher::read_snapshot().expect("read snapshot");
    assert_eq!(watcher::decide(snapshot), Decision::Skip(SkipReason::OwnWrite));
}

#[test]
#[ignore = "kullanıcının panosunu değiştirir"]
fn spawned_watcher_reports_a_copy() {
    let _restore = RestoreClipboard::save();
    let (tx, rx) = mpsc::channel();
    let handle = watcher::spawn(move |decision| {
        let _ = tx.send(decision);
    })
    .expect("spawn watcher");

    write_text_with_marker("izleyici olayı", None);

    let decision = rx
        .recv_timeout(Duration::from_secs(5))
        .expect("izleyici 5 saniye içinde olay bildirmeli");
    match decision {
        Decision::Record(item) => assert_eq!(
            item.content,
            ClipContent::Text { plain: "izleyici olayı".into(), html: None, rtf: None }
        ),
        other => panic!("expected Record, got {other:?}"),
    }
    handle.stop().expect("stop watcher");
}
