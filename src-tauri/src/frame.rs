//! Ana pencerenin Windows çerçevesi görünüme uyar (Windows 11): başlık çubuğu ve
//! başlık yazısının rengi, kenarlık rengi, koyu/açık çerçeve ve köşe şekli. Çerçeve
//! Windows'un kendisi olarak kalır (sürükleme, boyutlandırma, Snap Layouts); yalnızca
//! boyanır. Cam ve Klasik Windows'un kendi renklerini ve açık/koyu temasını izler.

use crate::settings::Look;

/// Köşe şekli.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Corner {
    /// Windows nasıl isterse (pencere büyütülünce keskin, değilse yuvarlak).
    Default,
    Round,
    Square,
}

/// Bir görünümün çerçevesi. Renkler `0xRRGGBB`; `None` Windows'un kendi rengi.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Frame {
    /// Koyu çerçeve (küçült/büyüt/kapat düğmeleri açık renk); `None` Windows temasını izler.
    pub dark: Option<bool>,
    pub caption: Option<u32>,
    pub text: Option<u32>,
    pub border: Option<u32>,
    pub corner: Corner,
}

impl Frame {
    const SYSTEM: Frame = Frame { dark: None, caption: None, text: None, border: None, corner: Corner::Default };

    const fn paint(dark: bool, caption: u32, text: u32, border: u32, corner: Corner) -> Frame {
        Frame { dark: Some(dark), caption: Some(caption), text: Some(text), border: Some(border), corner }
    }
}

/// Görünümün çerçevesi; renkler `looks.css`'teki zemin, yazı ve vurgu renkleri.
pub fn frame(look: Look) -> Frame {
    use Corner::*;
    match look {
        Look::Glass | Look::Classic => Frame::SYSTEM,
        Look::Black => Frame::paint(true, 0x000000, 0xffffff, 0x474747, Default),
        Look::Brutal => Frame::paint(false, 0xfff7e0, 0x111111, 0x111111, Square),
        Look::Clay => Frame::paint(false, 0xeceefb, 0x2b2b45, 0xc9c9ea, Round),
        Look::Terminal => Frame::paint(true, 0x050a05, 0x33ff66, 0x33ff66, Square),
        Look::Aurora => Frame::paint(false, 0xc9d3ff, 0x221a4d, 0x6b4dff, Round),
        Look::Paper => Frame::paint(false, 0xf1ede4, 0x1a1a1a, 0xd9d3c7, Default),
        Look::Anime => Frame::paint(false, 0xffe3ef, 0x4a2a4f, 0xff6fae, Round),
        Look::Pixel => Frame::paint(true, 0x1b1036, 0xffe14d, 0xff3df0, Square),
        Look::Blocks => Frame::paint(true, 0x5a9c2e, 0xffffff, 0x2b2b2b, Square),
    }
}

/// Kullanıcının seçtiği renk (`settings::tint`) kenarlığa; Terminal'de yazıya da geçer.
pub fn tinted(look: Look, tint: Option<u32>) -> Frame {
    let mut f = frame(look);
    if let Some(c) = tint.filter(|_| look.tintable()) {
        f.border = Some(c);
        if look == Look::Terminal {
            f.text = Some(c);
        }
    }
    f
}

/// `0xRRGGBB` → Windows'un COLORREF'i (`0x00BBGGRR`).
pub fn colorref(rgb: u32) -> u32 {
    ((rgb & 0xff) << 16) | (rgb & 0xff00) | ((rgb >> 16) & 0xff)
}

/// Ana pencerenin çerçevesini görünüme göre boyar. Hata olursa çerçeve olduğu gibi kalır.
#[cfg(windows)]
pub fn apply(app: &tauri::AppHandle, look: Look, tint: Option<u32>) {
    use tauri::Manager;
    let Some(window) = app.get_webview_window("main") else { return };
    let Ok(hwnd) = window.hwnd() else { return };
    if let Err(e) = paint(hwnd.0 as isize, tinted(look, tint)) {
        eprintln!("tuckler: could not paint the window frame: {e}");
    }
}

#[cfg(not(windows))]
pub fn apply(_: &tauri::AppHandle, _: Look, _: Option<u32>) {}

#[cfg(windows)]
fn paint(hwnd: isize, frame: Frame) -> windows::core::Result<()> {
    use windows::Win32::Foundation::HWND;
    use windows::Win32::Graphics::Dwm::{
        DwmSetWindowAttribute, DWMWA_BORDER_COLOR, DWMWA_CAPTION_COLOR, DWMWA_COLOR_DEFAULT, DWMWA_TEXT_COLOR,
        DWMWA_USE_IMMERSIVE_DARK_MODE, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_DEFAULT, DWMWCP_DONOTROUND,
        DWMWCP_ROUND, DWMWINDOWATTRIBUTE,
    };
    let hwnd = HWND(hwnd as *mut _);
    let set = |attr: DWMWINDOWATTRIBUTE, value: u32| unsafe {
        DwmSetWindowAttribute(hwnd, attr, &value as *const u32 as _, std::mem::size_of::<u32>() as u32)
    };
    let color = |c: Option<u32>| c.map(colorref).unwrap_or(DWMWA_COLOR_DEFAULT);
    let dark = frame.dark.unwrap_or_else(|| !apps_use_light_theme());
    set(DWMWA_USE_IMMERSIVE_DARK_MODE, u32::from(dark))?;
    set(DWMWA_CAPTION_COLOR, color(frame.caption))?;
    set(DWMWA_TEXT_COLOR, color(frame.text))?;
    set(DWMWA_BORDER_COLOR, color(frame.border))?;
    let corner = match frame.corner {
        Corner::Default => DWMWCP_DEFAULT,
        Corner::Round => DWMWCP_ROUND,
        Corner::Square => DWMWCP_DONOTROUND,
    };
    set(DWMWA_WINDOW_CORNER_PREFERENCE, corner.0 as u32)
}

/// Windows'ta uygulamalar açık temada mı (Ayarlar → Kişiselleştirme → Renkler).
#[cfg(windows)]
fn apps_use_light_theme() -> bool {
    use windows::core::w;
    use windows::Win32::System::Registry::{RegGetValueW, HKEY_CURRENT_USER, RRF_RT_REG_DWORD};
    let mut value = 1u32;
    let mut size = std::mem::size_of::<u32>() as u32;
    let read = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            w!(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize"),
            w!("AppsUseLightTheme"),
            RRF_RT_REG_DWORD,
            None,
            Some(&mut value as *mut u32 as _),
            Some(&mut size),
        )
    };
    read.is_err() || value != 0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colors_are_turned_into_colorref() {
        assert_eq!(colorref(0x112233), 0x332211);
        assert_eq!(colorref(0xff3df0), 0xf03dff);
    }

    #[test]
    fn glass_and_classic_follow_windows() {
        assert_eq!(frame(Look::Glass), Frame::SYSTEM);
        assert_eq!(frame(Look::Classic), Frame::SYSTEM);
    }

    #[test]
    fn chosen_colour_goes_to_the_border() {
        assert_eq!(tinted(Look::Pixel, Some(0x29d8ff)).border, Some(0x29d8ff));
        assert_eq!(tinted(Look::Terminal, Some(0xffb000)).text, Some(0xffb000));
        assert_eq!(tinted(Look::Glass, Some(0xff0000)), Frame::SYSTEM);
        assert_eq!(tinted(Look::Blocks, Some(0xff0000)), frame(Look::Blocks));
    }

    #[test]
    fn pixel_looks_have_square_dark_frames() {
        for look in [Look::Pixel, Look::Blocks, Look::Terminal] {
            let f = frame(look);
            assert_eq!((f.dark, f.corner), (Some(true), Corner::Square), "{look:?}");
        }
        assert_eq!(frame(Look::Pixel).border, Some(0xff3df0));
        assert_eq!(frame(Look::Brutal).dark, Some(false));
    }
}
