//! Menüdeki kısayolla açılan pencereyi halkanın açıldığı ekrana taşır.
//!
//! Windows bir programı genelde son kapandığı ekranda açar. Kısayol çalıştıktan
//! sonra kısa bir süre öne gelen yeni pencere izlenir; başka bir ekrandaysa, ekran
//! içindeki göreli yeri ve boyutu korunarak halkanın ekranına taşınır.

/// Ekran koordinatlarında bir dikdörtgen (piksel).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rect {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

impl Rect {
    pub fn width(&self) -> i32 {
        self.right - self.left
    }
    pub fn height(&self) -> i32 {
        self.bottom - self.top
    }
}

/// `window`, `from` çalışma alanından `to` çalışma alanına taşınınca nerede durur:
/// sol üst köşenin ekran içindeki uzaklığı korunur, pencere hedef ekrana sığmazsa
/// küçültülür ve dışarı taşmayacak şekilde içeri itilir.
pub fn move_between(window: Rect, from: Rect, to: Rect) -> Rect {
    let width = window.width().min(to.width());
    let height = window.height().min(to.height());
    let left = (to.left + (window.left - from.left)).clamp(to.left, to.right - width);
    let top = (to.top + (window.top - from.top)).clamp(to.top, to.bottom - height);
    Rect { left, top, right: left + width, bottom: top + height }
}

#[cfg(windows)]
pub use win::{follow_new_window, monitor_of};

#[cfg(windows)]
mod win {
    use std::time::{Duration, Instant};

    use windows::Win32::Foundation::{HWND, RECT};
    use windows::Win32::Graphics::Gdi::{GetMonitorInfoW, MonitorFromWindow, HMONITOR, MONITORINFO, MONITOR_DEFAULTTONEAREST};
    use windows::Win32::UI::WindowsAndMessaging::{
        GetAncestor, GetForegroundWindow, GetWindowRect, IsIconic, IsWindowVisible, IsZoomed, SetWindowPos, ShowWindow,
        GA_ROOT, SWP_NOACTIVATE, SWP_NOZORDER, SW_MAXIMIZE, SW_RESTORE,
    };

    use super::{move_between, Rect};

    /// Bir pencerenin bulunduğu ekran (sayı olarak, iş parçacıkları arasında taşınabilsin diye).
    pub fn monitor_of(hwnd: isize) -> isize {
        unsafe { MonitorFromWindow(HWND(hwnd as _), MONITOR_DEFAULTTONEAREST) }.0 as isize
    }

    fn work_area(monitor: isize) -> Option<Rect> {
        let mut info = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
        unsafe { GetMonitorInfoW(HMONITOR(monitor as _), &mut info) }.as_bool().then(|| to_rect(info.rcWork))
    }

    fn to_rect(r: RECT) -> Rect {
        Rect { left: r.left, top: r.top, right: r.right, bottom: r.bottom }
    }

    /// Kısayoldan sonra öne gelen ilk yeni pencereyi `monitor` ekranına taşır.
    /// `ignore`: önceden öndeki pencere ve Tucklet'in kendi pencereleri.
    /// Arka planda çalışır; 4 saniyede yeni pencere çıkmazsa vazgeçer.
    pub fn follow_new_window(monitor: isize, ignore: Vec<isize>) {
        std::thread::spawn(move || {
            let deadline = Instant::now() + Duration::from_secs(4);
            while Instant::now() < deadline {
                std::thread::sleep(Duration::from_millis(60));
                let fg = unsafe { GetForegroundWindow() };
                if fg.is_invalid() {
                    continue;
                }
                let root = unsafe { GetAncestor(fg, GA_ROOT) };
                let id = root.0 as isize;
                if ignore.contains(&id) || !unsafe { IsWindowVisible(root) }.as_bool() {
                    continue;
                }
                move_to(root, monitor);
                return;
            }
        });
    }

    fn move_to(hwnd: HWND, monitor: isize) {
        let from = monitor_of(hwnd.0 as isize);
        if from == monitor || unsafe { IsIconic(hwnd) }.as_bool() {
            return;
        }
        let (Some(from_area), Some(to_area)) = (work_area(from), work_area(monitor)) else { return };
        // Tam ekran açılan pencere önce küçültülür, taşınır, sonra yeni ekranda yeniden büyütülür.
        let maximized = unsafe { IsZoomed(hwnd) }.as_bool();
        if maximized {
            let _ = unsafe { ShowWindow(hwnd, SW_RESTORE) };
        }
        let mut r = RECT::default();
        if unsafe { GetWindowRect(hwnd, &mut r) }.is_err() {
            return;
        }
        let to = move_between(to_rect(r), from_area, to_area);
        let _ = unsafe {
            SetWindowPos(hwnd, None, to.left, to.top, to.width(), to.height(), SWP_NOZORDER | SWP_NOACTIVATE)
        };
        if maximized {
            let _ = unsafe { ShowWindow(hwnd, SW_MAXIMIZE) };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LEFT_SCREEN: Rect = Rect { left: 0, top: 0, right: 1920, bottom: 1040 };
    const RIGHT_SCREEN: Rect = Rect { left: 1920, top: 0, right: 3200, bottom: 680 };

    #[test]
    fn a_window_keeps_its_place_on_the_new_screen() {
        let w = Rect { left: 100, top: 50, right: 500, bottom: 350 };
        assert_eq!(move_between(w, LEFT_SCREEN, RIGHT_SCREEN), Rect { left: 2020, top: 50, right: 2420, bottom: 350 });
    }

    #[test]
    fn a_window_near_the_edge_is_pushed_back_inside() {
        let w = Rect { left: 1500, top: 600, right: 1900, bottom: 900 };
        let moved = move_between(w, LEFT_SCREEN, RIGHT_SCREEN);
        assert_eq!(moved, Rect { left: 2800, top: 380, right: 3200, bottom: 680 });
    }

    #[test]
    fn a_window_larger_than_the_new_screen_is_shrunk() {
        let w = Rect { left: 0, top: 0, right: 1920, bottom: 1040 };
        assert_eq!(move_between(w, LEFT_SCREEN, RIGHT_SCREEN), RIGHT_SCREEN);
    }

    #[test]
    fn screens_to_the_left_with_negative_coordinates_work() {
        let left = Rect { left: -1280, top: 0, right: 0, bottom: 1024 };
        let w = Rect { left: 300, top: 200, right: 700, bottom: 500 };
        assert_eq!(move_between(w, LEFT_SCREEN, left), Rect { left: -980, top: 200, right: -580, bottom: 500 });
    }
}
