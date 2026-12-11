//! Popup kısayolu: sol Ctrl + sol Alt, başka tuşa basmadan bırakılınca.
//!
//! RegisterHotKey yalnızca değiştirici tuşlardan oluşan bir kısayolu
//! desteklemez; bu yüzden düşük seviye klavye kancası (WH_KEYBOARD_LL)
//! kullanılır. Kanca olayları yutmaz, sadece izler.
//!
//! Gizli mod kısayolu Ctrl+Alt+Z de aynı kancayla yakalanır (sol tuşlarla).
//!
//! Sağ Alt (AltGr) Windows'ta "sol Ctrl + sağ Alt" olarak gelir; yalnızca
//! *sol* Alt'ı saydığımız için Türkçe klavyede @, # yazarken tetiklenmez.

/// İzlenen tuş olayları (sanal tuş kodlarından bağımsız).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Key {
    LeftCtrl,
    LeftAlt,
    /// Z tuşu: sol Ctrl + sol Alt basılıyken gizli modu açar/kapatır.
    Z,
    Other,
}

/// Kancanın tetiklediği iş.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Trigger {
    /// Popup'ı aç (Ctrl+Alt tek başına).
    Menu,
    /// Gizli modu aç/kapat (Ctrl+Alt+Z).
    Incognito,
}

/// Kısayolun durum makinesi. Saf mantık; Windows'a bağlı değil.
#[derive(Debug, Default)]
pub struct Chord {
    ctrl: bool,
    alt: bool,
    /// İki tuş birlikte basılı hale geldi mi.
    armed: bool,
    /// Kısayol basılıyken başka bir tuşa basıldı (ör. Ctrl+Alt+Z).
    spoiled: bool,
    /// Z basılı tutuluyor; otomatik tekrar gizli modu tekrar tekrar değiştirmesin.
    z_down: bool,
}

impl Chord {
    /// Bir tuş olayını işler ve tetiklenen işi döndürür.
    pub fn on_key(&mut self, key: Key, down: bool) -> Option<Trigger> {
        let incognito = key == Key::Z && down && !self.z_down && self.ctrl && self.alt;
        if key == Key::Z {
            self.z_down = down;
        }
        let menu = self.on_event(key, down);
        if incognito {
            Some(Trigger::Incognito)
        } else {
            menu.then_some(Trigger::Menu)
        }
    }

    /// Bir tuş olayını işler; popup kısayolu tamamlandıysa `true` döner.
    pub fn on_event(&mut self, key: Key, down: bool) -> bool {
        match (key, down) {
            (Key::LeftCtrl, true) => self.ctrl = true,
            (Key::LeftAlt, true) => self.alt = true,
            (Key::Other | Key::Z, true) => {
                if self.ctrl || self.alt {
                    self.spoiled = true;
                }
            }
            (Key::Other | Key::Z, false) => {}
            (Key::LeftCtrl, false) | (Key::LeftAlt, false) => {
                let fire = self.armed && !self.spoiled;
                if key == Key::LeftCtrl {
                    self.ctrl = false;
                } else {
                    self.alt = false;
                }
                // İlk bırakışta tetiklenir; ikinci bırakış yeni bir tetik üretmez.
                self.armed = false;
                if !self.ctrl && !self.alt {
                    self.spoiled = false;
                } else if fire {
                    self.spoiled = true;
                }
                return fire;
            }
        }
        if self.ctrl && self.alt && !self.spoiled {
            self.armed = true;
        }
        false
    }
}

#[cfg(windows)]
pub use win::{spawn, HotkeyHandle};

#[cfg(windows)]
mod win {
    use std::cell::RefCell;
    use std::io;
    use std::sync::mpsc;
    use std::thread::JoinHandle;

    use windows::Win32::Foundation::{LPARAM, LRESULT, WPARAM};
    use windows::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows::Win32::System::Threading::GetCurrentThreadId;
    use windows::Win32::UI::Input::KeyboardAndMouse::{VK_LCONTROL, VK_LMENU, VK_Z};
    use windows::Win32::UI::WindowsAndMessaging::{
        CallNextHookEx, GetMessageW, PostThreadMessageW, SetWindowsHookExW, UnhookWindowsHookEx,
        HC_ACTION, KBDLLHOOKSTRUCT, LLKHF_INJECTED, MSG, WH_KEYBOARD_LL, WM_KEYDOWN, WM_KEYUP,
        WM_QUIT, WM_SYSKEYDOWN, WM_SYSKEYUP,
    };

    use super::{Chord, Key, Trigger};

    type Callback = Box<dyn FnMut(Trigger) + Send>;

    thread_local! {
        // Kanca, onu kuran iş parçacığında çağrılır.
        static STATE: RefCell<Option<(Chord, Callback)>> = const { RefCell::new(None) };
    }

    pub struct HotkeyHandle {
        thread_id: u32,
        thread: Option<JoinHandle<()>>,
    }

    impl HotkeyHandle {
        pub fn stop(mut self) {
            self.shutdown();
        }

        fn shutdown(&mut self) {
            if let Some(t) = self.thread.take() {
                let _ = unsafe { PostThreadMessageW(self.thread_id, WM_QUIT, WPARAM(0), LPARAM(0)) };
                let _ = t.join();
            }
        }
    }

    impl Drop for HotkeyHandle {
        fn drop(&mut self) {
            self.shutdown();
        }
    }

    unsafe extern "system" fn hook_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
        if code == HC_ACTION as i32 {
            let info = unsafe { &*(lparam.0 as *const KBDLLHOOKSTRUCT) };
            // Kendi SendInput'umuz (yapıştırma) ve diğer sentetik olaylar sayılmaz.
            if !info.flags.contains(LLKHF_INJECTED) {
                let msg = wparam.0 as u32;
                let down = msg == WM_KEYDOWN || msg == WM_SYSKEYDOWN;
                let up = msg == WM_KEYUP || msg == WM_SYSKEYUP;
                if down || up {
                    let key = match info.vkCode {
                        v if v == VK_LCONTROL.0 as u32 => Key::LeftCtrl,
                        v if v == VK_LMENU.0 as u32 => Key::LeftAlt,
                        v if v == VK_Z.0 as u32 => Key::Z,
                        _ => Key::Other,
                    };
                    STATE.with(|s| {
                        if let Some((chord, cb)) = s.borrow_mut().as_mut() {
                            if let Some(trigger) = chord.on_key(key, down) {
                                cb(trigger);
                            }
                        }
                    });
                }
            }
        }
        unsafe { CallNextHookEx(None, code, wparam, lparam) }
    }

    /// Kancayı kendi iş parçacığında kurar. `on_trigger` o iş parçacığında
    /// çağrılır; kanca zaman aşımına düşmesin diye kısa tutulmalıdır.
    pub fn spawn<F>(on_trigger: F) -> io::Result<HotkeyHandle>
    where
        F: FnMut(Trigger) + Send + 'static,
    {
        let (ready_tx, ready_rx) = mpsc::channel::<io::Result<u32>>();
        let thread = std::thread::Builder::new()
            .name("tucklet-hotkey".into())
            .spawn(move || {
                STATE.with(|s| *s.borrow_mut() = Some((Chord::default(), Box::new(on_trigger))));
                let hook = unsafe {
                    GetModuleHandleW(None)
                        .and_then(|m| SetWindowsHookExW(WH_KEYBOARD_LL, Some(hook_proc), Some(m.into()), 0))
                };
                let hook = match hook {
                    Ok(h) => h,
                    Err(e) => {
                        let _ = ready_tx.send(Err(io::Error::other(e)));
                        return;
                    }
                };
                let _ = ready_tx.send(Ok(unsafe { GetCurrentThreadId() }));

                let mut msg = MSG::default();
                while unsafe { GetMessageW(&mut msg, None, 0, 0) }.as_bool() {}

                let _ = unsafe { UnhookWindowsHookEx(hook) };
                STATE.with(|s| *s.borrow_mut() = None);
            })?;

        match ready_rx.recv() {
            Ok(Ok(thread_id)) => Ok(HotkeyHandle { thread_id, thread: Some(thread) }),
            Ok(Err(e)) => {
                let _ = thread.join();
                Err(e)
            }
            Err(_) => Err(io::Error::other("hotkey thread exited early")),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use Key::*;

    fn run(events: &[(Key, bool)]) -> usize {
        let mut c = Chord::default();
        events.iter().filter(|(k, d)| c.on_event(*k, *d)).count()
    }

    #[test]
    fn ctrl_then_alt_released_alone_fires_once() {
        assert_eq!(run(&[(LeftCtrl, true), (LeftAlt, true), (LeftAlt, false), (LeftCtrl, false)]), 1);
    }

    #[test]
    fn order_of_press_and_release_does_not_matter() {
        assert_eq!(run(&[(LeftAlt, true), (LeftCtrl, true), (LeftCtrl, false), (LeftAlt, false)]), 1);
    }

    #[test]
    fn auto_repeat_while_held_still_fires_once() {
        assert_eq!(
            run(&[(LeftCtrl, true), (LeftCtrl, true), (LeftAlt, true), (LeftAlt, true), (LeftAlt, false), (LeftCtrl, false)]),
            1
        );
    }

    #[test]
    fn another_key_in_between_cancels() {
        // Ctrl+Alt+Z (gizli mod) popup açmamalı.
        assert_eq!(
            run(&[(LeftCtrl, true), (LeftAlt, true), (Other, true), (Other, false), (LeftAlt, false), (LeftCtrl, false)]),
            0
        );
    }

    #[test]
    fn single_modifier_does_nothing() {
        assert_eq!(run(&[(LeftCtrl, true), (LeftCtrl, false)]), 0);
        assert_eq!(run(&[(LeftAlt, true), (LeftAlt, false)]), 0);
    }

    #[test]
    fn ctrl_c_then_alt_does_not_fire() {
        assert_eq!(
            run(&[(LeftCtrl, true), (Other, true), (Other, false), (LeftAlt, true), (LeftAlt, false), (LeftCtrl, false)]),
            0
        );
    }

    #[test]
    fn works_again_after_full_release() {
        let seq = [(LeftCtrl, true), (LeftAlt, true), (LeftAlt, false), (LeftCtrl, false)];
        let mut all = seq.to_vec();
        all.extend_from_slice(&[(LeftCtrl, true), (Other, true), (LeftCtrl, false)]);
        all.extend_from_slice(&seq);
        assert_eq!(run(&all), 2);
    }

    #[test]
    fn re_pressing_alt_while_ctrl_held_does_not_fire_twice() {
        assert_eq!(
            run(&[(LeftCtrl, true), (LeftAlt, true), (LeftAlt, false), (LeftAlt, true), (LeftAlt, false), (LeftCtrl, false)]),
            1
        );
    }

    #[test]
    fn altgr_is_left_ctrl_plus_other_and_never_fires() {
        // AltGr = sol Ctrl + sağ Alt; sağ Alt "Other" sayılır.
        assert_eq!(run(&[(LeftCtrl, true), (Other, true), (Other, false), (LeftCtrl, false)]), 0);
    }

    #[test]
    fn ctrl_alt_z_toggles_incognito_once_and_opens_no_menu() {
        let mut c = Chord::default();
        let seq = [(LeftCtrl, true), (LeftAlt, true), (Z, true), (Z, true), (Z, false), (LeftAlt, false), (LeftCtrl, false)];
        let fired: Vec<Trigger> = seq.iter().filter_map(|(k, d)| c.on_key(*k, *d)).collect();
        assert_eq!(fired, [Trigger::Incognito]);
        // Yalnız Ctrl+Z ya da Alt+Z gizli modu değiştirmez.
        let mut c = Chord::default();
        let seq = [(LeftCtrl, true), (Z, true), (Z, false), (LeftCtrl, false)];
        assert!(seq.iter().all(|(k, d)| c.on_key(*k, *d).is_none()));
        // Sonra popup yine çalışır.
        let seq = [(LeftCtrl, true), (LeftAlt, true), (LeftAlt, false), (LeftCtrl, false)];
        let fired: Vec<Trigger> = seq.iter().filter_map(|(k, d)| c.on_key(*k, *d)).collect();
        assert_eq!(fired, [Trigger::Menu]);
    }
}
