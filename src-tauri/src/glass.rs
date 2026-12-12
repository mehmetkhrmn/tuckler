//! Cam görünümü: Windows bulanıklığı (menüde ve ana pencerede blur)
//! ve halka görünümünde menü penceresinin daireye kırpılması. Klasik görünümde ya da
//! Windows saydamlık efektleri kapalıyken hepsi kaldırılır.

use crate::settings::Look;

/// Halkanın dış çemberi (mantıksal piksel): merkez 210, yarıçap 200; menü penceresi 420.
const RING_RADIUS: f64 = 200.0;

/// `CreateEllipticRgn` için daire sınırları (fiziksel piksel; sağ/alt hariç).
/// Kenar yumuşatılmadığı için çember her yönde 1 px geniş tutulur.
pub fn ring_region(width: u32, scale: f64) -> (i32, i32, i32, i32) {
    let c = f64::from(width) / 2.0;
    let r = RING_RADIUS * scale;
    let lo = (c - r).floor() as i32 - 1;
    let hi = (c + r).ceil() as i32 + 2;
    (lo, lo, hi, hi)
}

/// Liste paneli (mantıksal 380 px, köşe yarıçapı 18) için `CreateRoundRectRgn` sınırları
/// ve köşe çapı (fiziksel piksel; sağ/alt hariç).
pub fn panel_region(width: u32, scale: f64) -> (i32, i32, i32, i32, i32) {
    let w = f64::from(width);
    let inset = (w - 380.0 * scale) / 2.0;
    let lo = inset.floor() as i32;
    let hi = (w - inset).ceil() as i32 + 1;
    (lo, lo, hi, hi, (36.0 * scale).round() as i32)
}

/// Cam açık mı: görünüm Cam ve Windows saydamlık efektleri açık.
pub fn active(look: Look, transparency: bool) -> bool {
    look == Look::Glass && transparency
}

#[cfg(windows)]
mod imp {
    use super::*;
    use std::sync::Mutex;
    use tauri::Manager;
    use tauri::utils::config::WindowEffectsConfig;
    use tauri::window::Effect;
    use windows::Win32::Foundation::HWND;
    use windows::Win32::Graphics::Gdi::{CreateEllipticRgn, CreateRoundRectRgn, HRGN, SetWindowRgn};

    /// Son uygulanan durum; aynıysa pencerelere yeniden dokunulmaz.
    static APPLIED: Mutex<Option<bool>> = Mutex::new(None);
    /// Menü şu an halka görünümünde mi (kırpma bunu izler).
    static RING_VIEW: Mutex<bool> = Mutex::new(true);

    fn effects(effect: Effect) -> WindowEffectsConfig {
        WindowEffectsConfig { effects: vec![effect], ..Default::default() }
    }

    /// Pencerelere cam efektlerini uygular ya da kaldırır.
    pub fn apply(app: &tauri::AppHandle, look: Look, transparency: bool) {
        let on = active(look, transparency);
        {
            let Ok(mut last) = APPLIED.lock() else { return };
            if *last == Some(on) {
                return;
            }
            *last = Some(on);
        }
        // Bildirim pencereye göre dar bir hap; pencerenin tamamı buzlanırsa hapın etrafında
        // buzlu bir dikdörtgen kalırdı, o yüzden bildirimde cam yalnızca CSS ile.
        // Buzlu cam: blur (SetWindowCompositionAttribute); Acrylic'in Windows 11'deki
        // sistem arka planı çerçevesiz pencerede çizilmiyor. Lacivert katmanı CSS verir.
        for (label, effect) in [("menu", Some(Effect::Blur)), ("main", Some(Effect::Blur))] {
            if let Some(w) = app.get_webview_window(label) {
                let result = match effect {
                    Some(effect) if on => w.set_effects(effects(effect)),
                    _ => w.set_effects(None),
                };
                if let Err(e) = result {
                    eprintln!("tucklet: window effect on {label} failed: {e}");
                }
            }
        }
        shape_menu(app);
    }

    /// Menü halka görünümüne geçti ya da çıktı.
    pub fn set_ring_view(app: &tauri::AppHandle, ring: bool) {
        if let Ok(mut v) = RING_VIEW.lock() {
            *v = ring;
        }
        shape_menu(app);
    }

    /// Cam açıkken menü penceresi halkada daireye, listede panelin yuvarlak köşeli
    /// dikdörtgenine kırpılır; böylece bulanıklık yalnızca görünen yüzeyin arkasında olur.
    fn shape_menu(app: &tauri::AppHandle) {
        let Some(w) = app.get_webview_window("menu") else { return };
        let Ok(handle) = w.hwnd() else { return };
        let hwnd = HWND(handle.0 as *mut _);
        let on = APPLIED.lock().ok().and_then(|a| *a).unwrap_or(false);
        let ring = RING_VIEW.lock().map(|v| *v).unwrap_or(true);
        let width = w.inner_size().map(|s| s.width).unwrap_or(420);
        let scale = w.scale_factor().unwrap_or(1.0);
        unsafe {
            if !on {
                SetWindowRgn(hwnd, None::<HRGN>, true);
                return;
            }
            let region = if ring {
                let (l, t, r, b) = ring_region(width, scale);
                CreateEllipticRgn(l, t, r, b)
            } else {
                let (l, t, r, b, c) = panel_region(width, scale);
                CreateRoundRectRgn(l, t, r, b, c, c)
            };
            // Başarılı olunca bölge pencerenin olur; silinmez.
            SetWindowRgn(hwnd, Some(region), true);
        }
    }
}

#[cfg(windows)]
pub use imp::{apply, set_ring_view};

#[cfg(not(windows))]
pub fn apply(_: &tauri::AppHandle, _: Look, _: bool) {}

#[cfg(not(windows))]
pub fn set_ring_view(_: &tauri::AppHandle, _: bool) {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ring_region_scales_with_dpi() {
        assert_eq!(ring_region(420, 1.0), (9, 9, 412, 412));
        assert_eq!(ring_region(525, 1.25), (11, 11, 515, 515));
    }

    #[test]
    fn panel_region_matches_the_list_panel() {
        assert_eq!(panel_region(420, 1.0), (20, 20, 401, 401, 36));
        assert_eq!(panel_region(525, 1.25), (25, 25, 501, 501, 45));
    }

    #[test]
    fn glass_needs_transparency() {
        assert!(active(Look::Glass, true));
        assert!(!active(Look::Glass, false));
        assert!(!active(Look::Classic, true));
    }
}
