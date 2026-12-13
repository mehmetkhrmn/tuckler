//! Kasa komutları (OQ-90 – OQ-93). Değer yalnızca Windows Hello ya da Tuckler
//! PIN'i ile doğrulandıktan sonra açılır; arayüze hiçbir zaman gönderilmez,
//! doğrudan panoya (pano geçmişine girmeyecek biçimde) yazılır.

use std::sync::Mutex;
use std::time::{Instant, SystemTime};

use serde::Serialize;
use tauri::Emitter;

use super::{lock, settings, StoreState, EVENT_ITEMS_CHANGED};
use crate::storage::{Store, VaultEntry};
use crate::vault::{self, Unlock, VaultForm};
use crate::watcher::ClipContent;

/// Son doğrulama ve yanlış PIN sayacı.
#[derive(Default)]
pub struct VaultState(pub Mutex<Unlock>);

fn unlock_lock(state: &VaultState) -> Result<std::sync::MutexGuard<'_, Unlock>, String> {
    state.0.lock().map_err(|_| "vault lock poisoned".to_string())
}

/// Değeri kullanmadan önce doğrular. Hata kodları arayüzde karşılanır:
/// `pin-required`, `wrong-pin`, `pin-locked`, `cancelled`, `no-verifier`.
/// `before_hello` Hello penceresi açılmadan hemen önce çağrılır (ör. menüyü gizlemek için).
pub fn verify(
    store: &StoreState,
    state: &VaultState,
    pin: Option<&str>,
    owner: isize,
    before_hello: &dyn Fn(),
) -> Result<(), String> {
    let (unlock_for, stored_pin, lang) = {
        let store = lock(store)?;
        let prefs = settings::load(&store).map_err(|e| e.to_string())?;
        (
            prefs.vault_unlock,
            store.setting(settings::VAULT_PIN).map_err(|e| e.to_string())?,
            crate::i18n::current(&prefs.language),
        )
    };
    let now = Instant::now();
    if unlock_lock(state)?.is_open(unlock_for, now) {
        return Ok(());
    }
    if let Some(pin) = pin {
        let mut unlock = unlock_lock(state)?;
        if unlock.pin_locked(now) {
            return Err("pin-locked".into());
        }
        return match stored_pin {
            Some(stored) if vault::check_pin(pin, &stored) => {
                unlock.verified(now);
                Ok(())
            }
            _ => {
                unlock.wrong_pin(now);
                Err("wrong-pin".into())
            }
        };
    }
    if vault::hello_available() {
        before_hello();
        return if vault::verify_hello(owner, crate::i18n::text(lang, crate::i18n::Text::Unlock)).map_err(|e| e.to_string())? {
            unlock_lock(state)?.verified(Instant::now());
            Ok(())
        } else {
            Err("cancelled".into())
        };
    }
    Err(if stored_pin.is_some() { "pin-required" } else { "no-verifier" }.into())
}

/// Kasadaki değeri açar (doğrulamadan sonra çağrılmalı).
pub fn secret(store: &Store, vault_id: i64) -> Result<String, String> {
    let sealed = store.vault_sealed(vault_id).map_err(|e| e.to_string())?.ok_or("vault entry not found")?;
    let bytes = vault::unprotect(&sealed).map_err(|e| e.to_string())?;
    String::from_utf8(bytes).map_err(|e| e.to_string())
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VaultStatus {
    hello: bool,
    pin_set: bool,
    entries: Vec<VaultEntry>,
}

#[tauri::command]
pub async fn vault_status(state: tauri::State<'_, StoreState>) -> Result<VaultStatus, String> {
    let hello = vault::hello_available();
    let store = lock(&state)?;
    Ok(VaultStatus {
        hello,
        pin_set: store.setting(settings::VAULT_PIN).map_err(|e| e.to_string())?.is_some(),
        entries: store.vault_entries().map_err(|e| e.to_string())?,
    })
}

/// Tuckler PIN'ini koyar ya da değiştirir; değiştirmek için eskisi gerekir.
#[tauri::command]
pub fn vault_set_pin(
    pin: String,
    current: Option<String>,
    state: tauri::State<'_, StoreState>,
    vault: tauri::State<'_, VaultState>,
) -> Result<(), String> {
    if !vault::valid_pin(&pin) {
        return Err("PIN must be 4 to 12 digits".into());
    }
    let store = lock(&state)?;
    if let Some(stored) = store.setting(settings::VAULT_PIN).map_err(|e| e.to_string())? {
        let now = Instant::now();
        let mut unlock = unlock_lock(&vault)?;
        if unlock.pin_locked(now) {
            return Err("pin-locked".into());
        }
        if !current.is_some_and(|c| vault::check_pin(&c, &stored)) {
            unlock.wrong_pin(now);
            return Err("wrong-pin".into());
        }
    }
    let hashed = vault::hash_pin(&pin).map_err(|e| e.to_string())?;
    store.set_setting(settings::VAULT_PIN, &hashed).map_err(|e| e.to_string())
}

/// Değeri kasaya koyar; Token biçiminde geçmişte maskeli satır kalır.
fn store_secret(
    store: &Store,
    text: &str,
    name: &str,
    source_app: Option<&str>,
    existing_item: Option<i64>,
) -> Result<i64, String> {
    let prefs = settings::load(store).map_err(|e| e.to_string())?;
    if !prefs.vault_enabled {
        return Err("vault-disabled".into());
    }
    let sealed = vault::protect(text.as_bytes()).map_err(|e| e.to_string())?;
    let id = store.vault_add(name, &sealed, source_app, SystemTime::now()).map_err(|e| e.to_string())?;
    let label = vault::token_label(name, source_app);
    match (prefs.vault_form, existing_item) {
        (VaultForm::Token, Some(item)) => store.make_token(item, id, &label).map(|_| ()),
        (VaultForm::Token, None) => store.add_token(id, &label, source_app, SystemTime::now()).map(|_| ()),
        (VaultForm::Encrypted, Some(item)) => store.delete(item).map(|_| ()),
        (VaultForm::Encrypted, None) => Ok(()),
    }
    .map_err(|e| e.to_string())?;
    Ok(id)
}

/// Geçmişteki bir metni kasaya taşır (sağ tık "Move to vault…").
#[tauri::command]
pub fn move_to_vault(
    id: i64,
    name: String,
    app: tauri::AppHandle,
    state: tauri::State<'_, StoreState>,
) -> Result<(), String> {
    {
        let store = lock(&state)?;
        if store.item_vault(id).map_err(|e| e.to_string())?.is_some() {
            return Err("already in the vault".into());
        }
        let Some(ClipContent::Text { plain, .. }) = store.content(id).map_err(|e| e.to_string())? else {
            return Err("only text can go in the vault".into());
        };
        let source_app = store.row(id).map_err(|e| e.to_string())?.and_then(|r| r.source_app);
        store_secret(&store, &plain, &name, source_app.as_deref(), Some(id))?;
    }
    app.emit(EVENT_ITEMS_CHANGED, ()).map_err(|e| e.to_string())
}

/// Uyarı bildirimindeki "Save to vault": panodaki metni (kaydedilmemişti) kasaya koyar.
#[tauri::command]
pub async fn save_to_vault(app: tauri::AppHandle, state: tauri::State<'_, StoreState>) -> Result<(), String> {
    let snapshot = crate::watcher::read_snapshot().map_err(|e| e.to_string())?;
    let Some(ClipContent::Text { plain, .. }) = snapshot.content else {
        return Err("clipboard no longer holds text".into());
    };
    store_secret(&*lock(&state)?, plain.trim(), "", snapshot.source_app.as_deref(), None)?;
    super::hide_toast(&app);
    app.emit(EVENT_ITEMS_CHANGED, ()).map_err(|e| e.to_string())
}

/// Kasadaki değeri doğruladıktan sonra panoya kopyalar (ana pencereden).
#[tauri::command]
pub async fn vault_copy(
    id: i64,
    pin: Option<String>,
    window: tauri::WebviewWindow,
    state: tauri::State<'_, StoreState>,
    vault: tauri::State<'_, VaultState>,
) -> Result<(), String> {
    let owner = window.hwnd().map_err(|e| e.to_string())?.0 as isize;
    verify(&state, &vault, pin.as_deref(), owner, &|| {})?;
    let text = secret(&*lock(&state)?, id)?;
    crate::paste::write_secret(&text).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn vault_delete(id: i64, app: tauri::AppHandle, state: tauri::State<'_, StoreState>) -> Result<(), String> {
    if !lock(&state)?.vault_delete(id).map_err(|e| e.to_string())? {
        return Err("vault entry not found".into());
    }
    app.emit(EVENT_ITEMS_CHANGED, ()).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn vault_rename(id: i64, name: String, app: tauri::AppHandle, state: tauri::State<'_, StoreState>) -> Result<(), String> {
    {
        let store = lock(&state)?;
        let entry = store.vault_entry(id).map_err(|e| e.to_string())?.ok_or("vault entry not found")?;
        let label = vault::token_label(&name, entry.source_app.as_deref());
        store.vault_rename(id, &name, &label).map_err(|e| e.to_string())?;
    }
    app.emit(EVENT_ITEMS_CHANGED, ()).map_err(|e| e.to_string())
}

/// Kasayı hemen kilitler (bir sonraki kullanımda yeniden doğrulama).
#[tauri::command]
pub fn vault_lock(vault: tauri::State<'_, VaultState>) -> Result<(), String> {
    unlock_lock(&vault)?.lock();
    Ok(())
}
