//! Tuckler'ın ekran görüntüsü aracı: imlecin bulunduğu monitörü yakalar.
//!
//! Sansürsüz orijinal yalnızca bellekte durur; diske, geçmişe, panoya ya da
//! günlüğe hiç yazılmaz (tasarım dokümanı, "Ekran görüntüsü aracı").

/// Yakalanan monitör: fiziksel konumu ve yukarıdan aşağıya RGBA pikselleri.
pub struct Shot {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
    /// Yakalama anındaki görünür pencereler, en üstteki önce.
    pub windows: Vec<Win>,
}

/// Görünür bir pencere ve ekrandaki yeri (fiziksel piksel: sol, üst, sağ, alt).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Win {
    pub hwnd: isize,
    pub rect: (i32, i32, i32, i32),
}

/// Seçimin ortasındaki en üstteki pencere: görüntünün alındığı uygulama.
/// `sel` yakalamaya göre (x, y, w, h); `shot` yakalamanın ekrandaki sol üstü.
pub fn window_at(windows: &[Win], shot: (i32, i32), sel: (i32, i32, i32, i32)) -> Option<isize> {
    let (cx, cy) = (shot.0 + sel.0 + sel.2 / 2, shot.1 + sel.1 + sel.3 / 2);
    windows
        .iter()
        .find(|w| (w.rect.0..w.rect.2).contains(&cx) && (w.rect.1..w.rect.3).contains(&cy))
        .map(|w| w.hwnd)
}

/// Görünür, simge durumunda olmayan, gizlenmemiş (cloaked) üst pencereler; z sırasıyla,
/// Tuckler'ın kendi pencereleri hariç.
#[cfg(windows)]
pub fn visible_windows() -> Vec<Win> {
    use windows::Win32::Foundation::{HWND, LPARAM, RECT};
    use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED, DWMWA_EXTENDED_FRAME_BOUNDS};
    use windows::Win32::UI::WindowsAndMessaging::{EnumWindows, GetWindowThreadProcessId, IsIconic, IsWindowVisible};
    use windows::core::BOOL;

    unsafe extern "system" fn add(hwnd: HWND, data: LPARAM) -> BOOL {
        // SAFETY: `data` aşağıdaki Vec'i gösterir; Windows geçerli pencere tutamacı verir.
        let out = unsafe { &mut *(data.0 as *mut Vec<Win>) };
        unsafe {
            if !IsWindowVisible(hwnd).as_bool() || IsIconic(hwnd).as_bool() {
                return BOOL(1);
            }
            let mut pid = 0u32;
            GetWindowThreadProcessId(hwnd, Some(&mut pid));
            if pid == std::process::id() {
                return BOOL(1);
            }
            let mut cloaked = 0u32;
            let _ = DwmGetWindowAttribute(hwnd, DWMWA_CLOAKED, (&raw mut cloaked).cast(), size_of::<u32>() as u32);
            let mut r = RECT::default();
            let ok = DwmGetWindowAttribute(hwnd, DWMWA_EXTENDED_FRAME_BOUNDS, (&raw mut r).cast(), size_of::<RECT>() as u32);
            if cloaked == 0 && ok.is_ok() && r.right > r.left && r.bottom > r.top {
                out.push(Win { hwnd: hwnd.0 as isize, rect: (r.left, r.top, r.right, r.bottom) });
            }
        }
        BOOL(1)
    }

    let mut out: Vec<Win> = Vec::new();
    // SAFETY: geri çağırma yalnızca bu çağrı sürerken `out`u kullanır.
    let _ = unsafe { EnumWindows(Some(add), LPARAM(&raw mut out as isize)) };
    out
}

/// Açık araçtaki yakalama; yalnızca bellekte. Kaydedince ya da vazgeçince boşaltılır.
#[derive(Default)]
pub struct SnipState(pub std::sync::Mutex<Option<Shot>>);

impl SnipState {
    pub fn take(&self) -> Option<Shot> {
        self.0.lock().ok().and_then(|mut s| s.take())
    }

    pub fn clear(&self) {
        drop(self.take());
    }
}

/// Bir sansür kutusu (seçime göre piksel) ve biçimi.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Deserialize, serde::Serialize)]
pub struct Censor {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
    pub style: CensorStyle,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Deserialize, serde::Serialize)]
#[serde(rename_all = "lowercase")]
pub enum CensorStyle {
    /// Büyük kareler (varsayılan).
    Pixelate,
    /// Düz siyah bant.
    Black,
    /// Önce pikselleştirilir, sonra bulanıklaştırılır; hafif bulanıklık geri açılabilir.
    Blur,
}

/// Pikselleştirme karesinin kenarı: en az 12 piksel, büyük görüntüde daha büyük.
pub fn block_size(width: u32, height: u32) -> u32 {
    (width.min(height) / 40).max(12)
}

/// Sansürü piksellere kalıcı olarak işler; kutular görüntünün dışına taşarsa kırpılır.
/// Kaydedilen görüntüde kutunun altındaki orijinal pikseller kalmaz.
pub fn apply_censor(width: u32, height: u32, rgba: &mut [u8], boxes: &[Censor]) {
    if rgba.len() != width as usize * height as usize * 4 {
        return;
    }
    let block = block_size(width, height) as usize;
    for b in boxes {
        let x0 = b.x.clamp(0, width as i32) as usize;
        let y0 = b.y.clamp(0, height as i32) as usize;
        let x1 = b.x.saturating_add(b.w).clamp(0, width as i32) as usize;
        let y1 = b.y.saturating_add(b.h).clamp(0, height as i32) as usize;
        if x0 >= x1 || y0 >= y1 {
            continue;
        }
        let area = Area { width: width as usize, x0, y0, x1, y1 };
        match b.style {
            CensorStyle::Black => area.fill(rgba),
            CensorStyle::Pixelate => area.pixelate(rgba, block),
            CensorStyle::Blur => {
                area.pixelate(rgba, block);
                for _ in 0..3 {
                    area.box_blur(rgba, block);
                }
            }
        }
    }
}

/// Görüntünün içine kırpılmış bir dikdörtgen.
struct Area {
    width: usize,
    x0: usize,
    y0: usize,
    x1: usize,
    y1: usize,
}

impl Area {
    fn at(&self, x: usize, y: usize) -> usize {
        (y * self.width + x) * 4
    }

    fn fill(&self, rgba: &mut [u8]) {
        for y in self.y0..self.y1 {
            for x in self.x0..self.x1 {
                let i = self.at(x, y);
                rgba[i..i + 4].copy_from_slice(&[0, 0, 0, 255]);
            }
        }
    }

    fn pixelate(&self, rgba: &mut [u8], block: usize) {
        for by in (self.y0..self.y1).step_by(block) {
            for bx in (self.x0..self.x1).step_by(block) {
                let (ex, ey) = ((bx + block).min(self.x1), (by + block).min(self.y1));
                let mut sum = [0u64; 4];
                for y in by..ey {
                    for x in bx..ex {
                        let i = self.at(x, y);
                        for c in 0..4 {
                            sum[c] += u64::from(rgba[i + c]);
                        }
                    }
                }
                let n = ((ex - bx) * (ey - by)) as u64;
                let avg = sum.map(|v| (v / n) as u8);
                for y in by..ey {
                    for x in bx..ex {
                        let i = self.at(x, y);
                        rgba[i..i + 4].copy_from_slice(&avg);
                    }
                }
            }
        }
    }

    /// Yatay ve dikey kutu bulanıklığı; kenarda en yakın piksel tekrar edilir.
    fn box_blur(&self, rgba: &mut [u8], radius: usize) {
        // Kayan toplam: piksel başına sabit iş, yarıçap ne olursa olsun.
        let r = radius as i64;
        let blur_line = |line: &[[u8; 4]]| -> Vec<[u8; 4]> {
            let len = line.len() as i64;
            let at = |i: i64| line[i.clamp(0, len - 1) as usize];
            let n = (2 * r + 1) as u64;
            let mut sum = [0u64; 4];
            for k in -r..=r {
                for (s, v) in sum.iter_mut().zip(at(k)) {
                    *s += u64::from(v);
                }
            }
            let mut out = Vec::with_capacity(line.len());
            for i in 0..len {
                out.push(sum.map(|v| (v / n) as u8));
                let (add, sub) = (at(i + r + 1), at(i - r));
                for c in 0..4 {
                    sum[c] = sum[c] + u64::from(add[c]) - u64::from(sub[c]);
                }
            }
            out
        };
        for y in self.y0..self.y1 {
            let row: Vec<[u8; 4]> = (self.x0..self.x1)
                .map(|x| {
                    let i = self.at(x, y);
                    [rgba[i], rgba[i + 1], rgba[i + 2], rgba[i + 3]]
                })
                .collect();
            for (k, p) in blur_line(&row).into_iter().enumerate() {
                let i = self.at(self.x0 + k, y);
                rgba[i..i + 4].copy_from_slice(&p);
            }
        }
        for x in self.x0..self.x1 {
            let col: Vec<[u8; 4]> = (self.y0..self.y1)
                .map(|y| {
                    let i = self.at(x, y);
                    [rgba[i], rgba[i + 1], rgba[i + 2], rgba[i + 3]]
                })
                .collect();
            for (k, p) in blur_line(&col).into_iter().enumerate() {
                let i = self.at(x, self.y0 + k);
                rgba[i..i + 4].copy_from_slice(&p);
            }
        }
    }
}

/// RGBA piksellerden 32 bit BMP dosyası. Satırlar aşağıdan yukarıya yazılır (pozitif
/// yükseklik); pano bu biçimi her yerde tanır. Uzunluk tutmazsa `None`.
pub fn bmp_from_rgba(width: u32, height: u32, rgba: &[u8]) -> Option<Vec<u8>> {
    let row = width as usize * 4;
    let size = row.checked_mul(height as usize)?;
    if width == 0 || height == 0 || rgba.len() != size {
        return None;
    }
    let header = 14 + 40;
    let mut out = Vec::with_capacity(header + size);
    out.extend_from_slice(b"BM");
    out.extend_from_slice(&((header + size) as u32).to_le_bytes());
    out.extend_from_slice(&[0; 4]);
    out.extend_from_slice(&(header as u32).to_le_bytes());
    out.extend_from_slice(&40u32.to_le_bytes());
    out.extend_from_slice(&(width as i32).to_le_bytes());
    out.extend_from_slice(&(height as i32).to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&32u16.to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes()); // BI_RGB
    out.extend_from_slice(&(size as u32).to_le_bytes());
    out.extend_from_slice(&[0; 16]);
    for line in rgba.chunks_exact(row).rev() {
        for px in line.as_chunks::<4>().0 {
            out.extend_from_slice(&[px[2], px[1], px[0], px[3]]);
        }
    }
    Some(out)
}

/// İmlecin bulunduğu monitörü fiziksel piksellerle yakalar.
#[cfg(windows)]
pub fn capture_cursor_monitor() -> windows::core::Result<Shot> {
    use windows::Win32::Foundation::POINT;
    use windows::Win32::Graphics::Gdi::*;
    use windows::Win32::UI::WindowsAndMessaging::GetCursorPos;

    unsafe {
        let mut cursor = POINT::default();
        GetCursorPos(&mut cursor)?;
        let monitor = MonitorFromPoint(cursor, MONITOR_DEFAULTTONEAREST);
        let mut info = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        if !GetMonitorInfoW(monitor, &mut info).as_bool() {
            return Err(windows::core::Error::from_thread());
        }
        let r = info.rcMonitor;
        let (w, h) = (r.right - r.left, r.bottom - r.top);
        let screen = GetDC(None);
        let dc = CreateCompatibleDC(Some(screen));
        let bitmap = CreateCompatibleBitmap(screen, w, h);
        let old = SelectObject(dc, bitmap.into());
        let copied = BitBlt(dc, 0, 0, w, h, Some(screen), r.left, r.top, SRCCOPY | CAPTUREBLT);
        SelectObject(dc, old);
        let mut bmi = BITMAPINFO::default();
        bmi.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as u32;
        bmi.bmiHeader.biWidth = w;
        bmi.bmiHeader.biHeight = -h;
        bmi.bmiHeader.biPlanes = 1;
        bmi.bmiHeader.biBitCount = 32;
        let mut px = vec![0u8; (w * h * 4) as usize];
        let lines = if copied.is_ok() {
            GetDIBits(dc, bitmap, 0, h as u32, Some(px.as_mut_ptr().cast()), &mut bmi, DIB_RGB_COLORS)
        } else {
            0
        };
        let _ = DeleteObject(bitmap.into());
        let _ = DeleteDC(dc);
        ReleaseDC(None, screen);
        copied?;
        if lines == 0 {
            return Err(windows::core::Error::from_thread());
        }
        for p in px.as_chunks_mut::<4>().0 {
            p.swap(0, 2);
            p[3] = 255;
        }
        Ok(Shot { x: r.left, y: r.top, width: w as u32, height: h as u32, rgba: px, windows: visible_windows() })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bmp_from_rgba_has_right_size() {
        let bmp = bmp_from_rgba(3, 2, &[0; 24]).unwrap();
        assert_eq!(crate::category::bmp_size(&bmp), Some((3, 2)));
        assert_eq!(bmp.len(), 54 + 24);
    }

    #[test]
    fn bmp_from_rgba_swaps_to_bgra() {
        let bmp = bmp_from_rgba(1, 1, &[10, 20, 30, 255]).unwrap();
        assert_eq!(&bmp[54..58], &[30, 20, 10, 255]);
    }

    #[test]
    fn cancel_drops_original() {
        let state = SnipState::default();
        *state.0.lock().unwrap() = Some(Shot { x: 0, y: 0, width: 1, height: 1, rgba: vec![1, 2, 3, 255], windows: Vec::new() });
        state.clear();
        assert!(state.take().is_none());
    }

    fn solid(w: u32, h: u32, px: [u8; 4]) -> Vec<u8> {
        px.repeat((w * h) as usize)
    }

    fn boxed(x: i32, y: i32, w: i32, h: i32, style: CensorStyle) -> Censor {
        Censor { x, y, w, h, style }
    }

    /// Seçimin ortasındaki en üstteki pencere seçilir; yakalamanın ekrandaki yeri eklenir.
    #[test]
    fn window_at_picks_topmost_under_selection_centre() {
        let top = Win { hwnd: 1, rect: (100, 100, 300, 300) };
        let back = Win { hwnd: 2, rect: (0, 0, 1920, 1080) };
        let wins = [top, back];
        assert_eq!(window_at(&wins, (0, 0), (150, 150, 20, 20)), Some(1));
        assert_eq!(window_at(&wins, (0, 0), (500, 500, 20, 20)), Some(2));
        // İkinci monitör: yakalama 1920'den başlar, seçim ortası 1930 → hiçbir pencere.
        assert_eq!(window_at(&wins, (1920, 0), (0, 0, 20, 20)), None);
        // Sağ ve alt kenar pencereye dahil değil.
        assert_eq!(window_at(&[top], (0, 0), (290, 290, 20, 20)), None);
    }

    #[test]
    fn block_size_floor() {
        assert_eq!(block_size(100, 100), 12);
        assert_eq!(block_size(2000, 1200), 30);
    }

    #[test]
    fn pixelate_averages_block() {
        let mut img = Vec::new();
        for _ in 0..12 {
            for x in 0..12 {
                img.extend_from_slice(if x < 6 { &[0, 0, 0, 255] } else { &[200, 100, 50, 255] });
            }
        }
        apply_censor(12, 12, &mut img, &[boxed(0, 0, 12, 12, CensorStyle::Pixelate)]);
        assert!(img.chunks(4).all(|p| p == [100, 50, 25, 255]));
    }

    #[test]
    fn black_box_is_black() {
        let mut img = solid(10, 10, [9, 9, 9, 255]);
        apply_censor(10, 10, &mut img, &[boxed(2, 2, 3, 3, CensorStyle::Black)]);
        for y in 0..10 {
            for x in 0..10 {
                let i = (y * 10 + x) * 4;
                let inside = (2..5).contains(&x) && (2..5).contains(&y);
                assert_eq!(&img[i..i + 4], if inside { &[0, 0, 0, 255] } else { &[9, 9, 9, 255] });
            }
        }
    }

    #[test]
    fn censor_clips_to_image() {
        let mut img = solid(10, 10, [9, 9, 9, 255]);
        apply_censor(10, 10, &mut img, &[boxed(-5, 8, 50, 50, CensorStyle::Black)]);
        assert!(img[..8 * 10 * 4].chunks(4).all(|p| p == [9, 9, 9, 255]));
        assert!(img[8 * 10 * 4..].chunks(4).all(|p| p == [0, 0, 0, 255]));
    }

    #[test]
    fn blur_differs_from_source() {
        let mut img = Vec::new();
        for y in 0..24u32 {
            for x in 0..24u32 {
                img.extend_from_slice(if (x + y) % 2 == 0 { &[255, 255, 255, 255] } else { &[0, 0, 0, 255] });
            }
        }
        let before = img.clone();
        apply_censor(24, 24, &mut img, &[boxed(0, 0, 24, 24, CensorStyle::Blur)]);
        assert!(img.chunks(4).zip(before.chunks(4)).all(|(a, b)| a != b));
    }

    /// Kayan toplam, her piksel için komşuları tek tek toplayan yolla aynı sonucu verir.
    #[test]
    fn blur_matches_direct_sum() {
        let (w, h) = (17usize, 5usize);
        let mut img = Vec::new();
        for y in 0..h {
            for x in 0..w {
                let v = ((x * 37 + y * 11) % 256) as u8;
                img.extend_from_slice(&[v, 255 - v, v / 2, 255]);
            }
        }
        let area = Area { x0: 0, y0: 0, x1: w, y1: h, width: w };
        let r = 3i64;
        let line = |get: &dyn Fn(usize) -> [u8; 4], len: usize| -> Vec<[u8; 4]> {
            (0..len as i64)
                .map(|i| {
                    let mut sum = [0u64; 4];
                    for k in -r..=r {
                        let p = get((i + k).clamp(0, len as i64 - 1) as usize);
                        for c in 0..4 {
                            sum[c] += u64::from(p[c]);
                        }
                    }
                    sum.map(|v| (v / (2 * r as u64 + 1)) as u8)
                })
                .collect()
        };
        let px = |img: &[u8], x: usize, y: usize| {
            let i = (y * w + x) * 4;
            [img[i], img[i + 1], img[i + 2], img[i + 3]]
        };
        let mut want = img.clone();
        for y in 0..h {
            let row = line(&|x| px(&img, x, y), w);
            for (x, p) in row.into_iter().enumerate() {
                want[(y * w + x) * 4..][..4].copy_from_slice(&p);
            }
        }
        let mid = want.clone();
        for x in 0..w {
            let col = line(&|y| px(&mid, x, y), h);
            for (y, p) in col.into_iter().enumerate() {
                want[(y * w + x) * 4..][..4].copy_from_slice(&p);
            }
        }
        area.box_blur(&mut img, 3);
        assert_eq!(img, want);
    }

    #[test]
    fn bmp_from_rgba_rejects_wrong_length() {
        assert!(bmp_from_rgba(2, 2, &[0; 15]).is_none());
    }
}
