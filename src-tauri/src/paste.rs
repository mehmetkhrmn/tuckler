//! Seçilen öğeyi panoya yazma ve önceki pencereye yapıştırma.
//!
//! Panoya yazarken `Tuckler.Internal` işareti de eklenir; izleyici bu işareti
//! görünce kopyayı yeniden kaydetmez (watcher::OWN_MARKER_FORMAT).

#[cfg(windows)]
pub use win::{foreground_window, paste_to, press_left, wait_for_modifiers_up, write_clipboard, write_secret, clear_clipboard, WindowId};

use crate::watcher::ClipContent;

/// Düz metin yapıştırma: metnin HTML ve RTF biçimleri atılır; diğer içerik aynen kalır.
pub fn plain_only(content: ClipContent) -> ClipContent {
    match content {
        ClipContent::Text { plain, .. } => ClipContent::Text { plain, html: None, rtf: None },
        other => other,
    }
}

#[cfg(windows)]
mod win {
    use std::io;
    use std::time::Duration;

    use clipboard_win::options::NoClear;
    use clipboard_win::{formats, raw, Clipboard};
    use windows::Win32::Foundation::HWND;
    use windows::Win32::UI::Input::KeyboardAndMouse::{
        GetAsyncKeyState, SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYBD_EVENT_FLAGS,
        KEYEVENTF_EXTENDEDKEY, KEYEVENTF_KEYUP, VIRTUAL_KEY, VK_CONTROL, VK_LEFT, VK_SHIFT, VK_V,
    };
    use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, IsWindow, SetForegroundWindow};

    use crate::watcher::{ClipContent, OWN_MARKER_FORMAT};

    /// Bir pencerenin tanıtıcısı; iş parçacıkları arasında taşınabilsin diye sayı.
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub struct WindowId(isize);

    impl WindowId {
        pub fn raw(self) -> isize {
            self.0
        }
    }

    /// Şu an öndeki pencere (popup açılmadan önce kaydedilir).
    pub fn foreground_window() -> Option<WindowId> {
        let hwnd = unsafe { GetForegroundWindow() };
        (!hwnd.is_invalid()).then(|| WindowId(hwnd.0 as isize))
    }

    fn to_io(e: clipboard_win::ErrorCode) -> io::Error {
        io::Error::other(e.to_string())
    }

    /// İçeriği tüm biçimleriyle panoya yazar ve Tuckler işaretini ekler.
    pub fn write_clipboard(content: &ClipContent) -> io::Result<()> {
        let _clip = Clipboard::new_attempts(10).map_err(to_io)?;
        raw::empty().map_err(to_io)?;

        match content {
            ClipContent::Text { plain, html, rtf } => {
                raw::set_string_with(plain, NoClear).map_err(to_io)?;
                if let (Some(html), Some(fmt)) = (html, formats::Html::new()) {
                    raw::set_html_with(fmt.code(), html, NoClear).map_err(to_io)?;
                }
                if let Some(rtf) = rtf {
                    if let Some(fmt) = raw::register_format("Rich Text Format") {
                        let mut data = rtf.as_bytes().to_vec();
                        data.push(0);
                        raw::set_without_clear(fmt.get(), &data).map_err(to_io)?;
                    }
                }
            }
            ClipContent::Files(paths) => {
                let paths: Vec<String> = paths.iter().map(|p| p.to_string_lossy().into_owned()).collect();
                raw::set_file_list_with(&paths, NoClear).map_err(to_io)?;
            }
            ClipContent::Image { bmp } => {
                raw::set_bitmap_with(bmp, NoClear).map_err(to_io)?;
                // Tarayıcılar (ör. Google Görseller, Lens) ve birçok web sitesi panodaki görseli
                // "PNG" biçiminden okur; yalnızca bitmap olunca yapıştırma çalışmıyordu.
                // Windows'un Ekran Alıntısı Aracı da ikisini birlikte koyar.
                if let (Some(fmt), Ok(png)) = (
                    raw::register_format("PNG"),
                    crate::image_export::clipboard_png(bmp),
                ) {
                    raw::set_without_clear(fmt.get(), &png).map_err(to_io)?;
                }
            }
        }

        let marker = raw::register_format(OWN_MARKER_FORMAT)
            .ok_or_else(|| io::Error::other("could not register marker format"))?;
        raw::set_without_clear(marker.get(), &[0]).map_err(to_io)?;
        Ok(())
    }

    /// Kasadan gelen değeri yazar; Windows pano geçmişine (Win+V) ve bulut eşitlemesine
    /// girmesin, diğer pano yöneticileri de kaydetmesin diye işaretlerle.
    /// Hepsi tek pano oturumunda yazılır; ayrı açılışta Windows ek biçimleri reddeder (hata 1418).
    pub fn write_secret(text: &str) -> io::Result<()> {
        let _clip = Clipboard::new_attempts(10).map_err(to_io)?;
        raw::empty().map_err(to_io)?;
        raw::set_string_with(text, NoClear).map_err(to_io)?;
        let marker = raw::register_format(OWN_MARKER_FORMAT)
            .ok_or_else(|| io::Error::other("could not register marker format"))?;
        raw::set_without_clear(marker.get(), &[0]).map_err(to_io)?;
        let zero = 0u32.to_le_bytes();
        for name in ["ExcludeClipboardContentFromMonitorProcessing", "CanIncludeInClipboardHistory", "CanUploadToCloudClipboard"] {
            if let Some(fmt) = raw::register_format(name) {
                raw::set_without_clear(fmt.get(), &zero).map_err(to_io)?;
            }
        }
        Ok(())
    }

    /// Panoyu boşaltır (kasa değerini yapıştırdıktan sonra önceki içerik yoksa).
    pub fn clear_clipboard() -> io::Result<()> {
        let _clip = Clipboard::new_attempts(10).map_err(to_io)?;
        raw::empty().map_err(to_io)
    }

    fn key(vk: VIRTUAL_KEY, up: bool) -> INPUT {
        INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: vk,
                    dwFlags: if up { KEYEVENTF_KEYUP } else { KEYBD_EVENT_FLAGS(0) },
                    ..Default::default()
                },
            },
        }
    }

    /// Ctrl, Alt, Shift ve Win bırakılana kadar bekler (en çok `ms`). Kısayolla
    /// yapıştırırken basılı Alt, gönderilen Ctrl+V'yi Ctrl+Alt+V yapmasın diye.
    pub fn wait_for_modifiers_up(ms: u64) -> bool {
        let held = |vk: u16| unsafe { GetAsyncKeyState(i32::from(vk)) } < 0;
        let start = std::time::Instant::now();
        loop {
            if ![VK_CONTROL.0, VK_SHIFT.0, 0x12, 0x5B, 0x5C].iter().any(|&k| held(k)) {
                return true;
            }
            if start.elapsed() > Duration::from_millis(ms) {
                return false;
            }
            std::thread::sleep(Duration::from_millis(15));
        }
    }

    /// Odağı pencereye geri verir ve Ctrl+V gönderir.
    pub fn paste_to(window: WindowId) -> io::Result<()> {
        let hwnd = HWND(window.0 as *mut _);
        if !unsafe { IsWindow(Some(hwnd)) }.as_bool() {
            return Err(io::Error::new(io::ErrorKind::NotFound, "target window is gone"));
        }
        // Windows odağı başka sürece ancak ön plandaki süreç verebilir; popup o an öndedir.
        let _ = unsafe { SetForegroundWindow(hwnd) };
        // Hedef pencere odağı alıp klavye girdisine hazır olsun.
        std::thread::sleep(Duration::from_millis(60));

        let inputs = [key(VK_CONTROL, false), key(VK_V, false), key(VK_V, true), key(VK_CONTROL, true)];
        let sent = unsafe { SendInput(&inputs, std::mem::size_of::<INPUT>() as i32) };
        if sent as usize != inputs.len() {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }

    /// Sol oku `n` kez gönderir (snippetteki `{cursor}` için). Çok uzun metinde
    /// tuş yağmuru olmasın diye en çok 2000.
    pub fn press_left(n: usize) -> io::Result<()> {
        // Ok tuşu "genişletilmiş" tuştur; bayraksız NumLock kapalıyken sayı tuşu 4 sanılabilir.
        let left = |up: bool| INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: VK_LEFT,
                    dwFlags: KEYEVENTF_EXTENDEDKEY | if up { KEYEVENTF_KEYUP } else { KEYBD_EVENT_FLAGS(0) },
                    ..Default::default()
                },
            },
        };
        let mut inputs: Vec<INPUT> = Vec::with_capacity(2 * n.min(2000) + 1);
        // Seçerken basılı tutulan Shift, sol oku metin seçimine çevirmesin.
        if unsafe { GetAsyncKeyState(i32::from(VK_SHIFT.0)) } < 0 {
            inputs.push(key(VK_SHIFT, true));
        }
        inputs.extend((0..n.min(2000)).flat_map(|_| [left(false), left(true)]));
        let sent = unsafe { SendInput(&inputs, std::mem::size_of::<INPUT>() as i32) };
        if sent as usize != inputs.len() {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plain_only_drops_rich_formats() {
        let rich = ClipContent::Text { plain: "a".into(), html: Some("<b>a</b>".into()), rtf: Some("{\\rtf a}".into()) };
        assert_eq!(plain_only(rich), ClipContent::Text { plain: "a".into(), html: None, rtf: None });
        let files = ClipContent::Files(vec!["C:/x".into()]);
        assert_eq!(plain_only(files.clone()), files);
    }
}
