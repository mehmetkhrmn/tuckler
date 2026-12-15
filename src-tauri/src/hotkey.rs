//! Global kısayollar: menü ve gizli mod (OQ-98).
//!
//! Üç tür kısayol var:
//! - Yalnız değiştiriciler (varsayılan menü: Ctrl+Alt): en az ikisi birlikte
//!   basılıp başka tuşa basmadan bırakılınca tetiklenir.
//! - Çift dokunma (ör. Ctrl'ye iki kez hızlıca basmak).
//! - Tuş birleşimi (varsayılan gizli mod: Ctrl+Alt+Z): değiştiriciler basılıyken
//!   tuşa basılınca tetiklenir; tuş yutulur, uygulamaya gitmez.
//!
//! RegisterHotKey yalnız değiştiricilerden oluşan kısayolu desteklemez ve sağ
//! Alt'ı (AltGr) Ctrl+Alt sayar; bu yüzden düşük seviye klavye kancası
//! (WH_KEYBOARD_LL) kullanılır. Alt yalnızca *sol* Alt'tır: AltGr Windows'ta
//! "sol Ctrl + sağ Alt" olarak gelir ve sağ Alt kısayolları bozar, böylece
//! Türkçe klavyede @, # yazarken hiçbir şey tetiklenmez. Win tuşu da bozar.
//!
//! Ayarlardaki "Özel…" kaydı da bu kancayla yapılır: bir sonraki birleşim
//! kısayol olarak bildirilir, Esc kaydı iptal eder.

/// Değiştirici bitleri.
pub const CTRL: u8 = 1;
pub const ALT: u8 = 2;
pub const SHIFT: u8 = 4;
const ALL_MODS: u8 = CTRL | ALT | SHIFT;

/// İki dokunma arasındaki ve bir dokunmanın en uzun süresi (ms).
const DOUBLE_TAP_MS: u32 = 400;

// Sanal tuş kodları (Windows'tan bağımsız test edilebilsin diye burada).
const VK_TAB: u32 = 0x09;
const VK_ESCAPE: u32 = 0x1B;
const VK_SPACE: u32 = 0x20;
const VK_DELETE: u32 = 0x2E;
const VK_F4: u32 = 0x73;
const VK_LWIN: u32 = 0x5B;
const VK_RWIN: u32 = 0x5C;
const VK_LSHIFT: u32 = 0xA0;
const VK_RSHIFT: u32 = 0xA1;
const VK_LCONTROL: u32 = 0xA2;
const VK_RCONTROL: u32 = 0xA3;
const VK_LMENU: u32 = 0xA4;
const VK_RMENU: u32 = 0xA5;
/// Genel (sol/sağ ayrımsız) değiştirici kodları; kanca bunları nadiren gönderir.
const VK_SHIFT: u32 = 0x10;
const VK_CONTROL: u32 = 0x11;
const VK_MENU: u32 = 0x12;

/// Bir kısayol.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Binding {
    /// Yalnız değiştiriciler; en az iki bit.
    Mods(u8),
    /// Tek bir değiştiriciye iki kez hızlıca basmak.
    DoubleTap(u8),
    /// Değiştiriciler + bir tuş (sanal tuş kodu).
    Combo { mods: u8, vk: u32 },
}

impl Binding {
    pub const MENU_DEFAULT: Binding = Binding::Mods(CTRL | ALT);
    pub const INCOGNITO_DEFAULT: Binding = Binding::Combo { mods: CTRL | ALT, vk: 0x5A };

    /// Ayarlarda saklanan biçim: "mods:3", "double:1", "combo:3:90".
    pub fn parse(s: &str) -> Option<Binding> {
        let mut parts = s.split(':');
        let kind = parts.next()?;
        let mods: u8 = parts.next()?.parse().ok()?;
        let b = match kind {
            "mods" => Binding::Mods(mods),
            "double" => Binding::DoubleTap(mods),
            "combo" => Binding::Combo { mods, vk: parts.next()?.parse().ok()? },
            _ => return None,
        };
        if parts.next().is_some() {
            return None;
        }
        Some(b)
    }

    /// Gösterilen ad: "Ctrl+Alt", "Ctrl ×2", "Ctrl+Shift+V". Dilden bağımsız.
    pub fn label(&self, key_name: impl Fn(u32) -> Option<String>) -> String {
        let mods = |m: u8| {
            let mut parts = Vec::new();
            for (bit, name) in [(CTRL, "Ctrl"), (ALT, "Alt"), (SHIFT, "Shift")] {
                if m & bit != 0 {
                    parts.push(name.to_string());
                }
            }
            parts
        };
        match *self {
            Binding::Mods(m) => mods(m).join("+"),
            Binding::DoubleTap(m) => format!("{} ×2", mods(m).join("+")),
            Binding::Combo { mods: m, vk } => {
                let mut parts = mods(m);
                parts.push(key_name(vk).unwrap_or_else(|| fallback_key_name(vk)));
                parts.join("+")
            }
        }
    }

    pub fn encode(&self) -> String {
        match *self {
            Binding::Mods(m) => format!("mods:{m}"),
            Binding::DoubleTap(m) => format!("double:{m}"),
            Binding::Combo { mods, vk } => format!("combo:{mods}:{vk}"),
        }
    }

    /// Kısayol kullanılabilir mi. Hata, arayüzde çevrilen İngilizce bir metindir.
    pub fn check(&self) -> Result<(), &'static str> {
        match *self {
            Binding::Mods(m) => {
                if m & !ALL_MODS != 0 || m.count_ones() < 2 {
                    return Err("Use at least two of Ctrl, Alt and Shift");
                }
            }
            Binding::DoubleTap(m) => {
                if m & !ALL_MODS != 0 || m.count_ones() != 1 {
                    return Err("Choose one key to press twice");
                }
            }
            Binding::Combo { mods, vk } => {
                if mods & !ALL_MODS != 0 || is_modifier(vk) || !(0x08..=0xFE).contains(&vk) {
                    return Err("This key cannot be used");
                }
                if mods & (CTRL | ALT) == 0 {
                    return Err("Add Ctrl or Alt to the key");
                }
                if reserved(mods, vk) {
                    return Err("Windows or other apps already use this shortcut");
                }
            }
        }
        Ok(())
    }
}

/// Windows'un ya da neredeyse her uygulamanın kullandığı birleşimler.
/// Tuş yutulduğu için bunlar bozulurdu (ör. Ctrl+V yapıştırmazdı).
fn reserved(mods: u8, vk: u32) -> bool {
    let key = |c: char| c as u32;
    match mods {
        CTRL => [key('A'), key('C'), key('V'), key('X'), key('Y'), key('Z'), key('S'), VK_ESCAPE, VK_TAB].contains(&vk),
        ALT => [VK_F4, VK_TAB, VK_ESCAPE, VK_SPACE].contains(&vk),
        m if m == CTRL | ALT => vk == VK_DELETE,
        m if m == CTRL | SHIFT => vk == VK_ESCAPE,
        _ => false,
    }
}

/// Windows'tan ad alınamazsa: harf ve rakamlar kendisi, F tuşları "F5", gerisi kodu.
fn fallback_key_name(vk: u32) -> String {
    match vk {
        0x30..=0x39 | 0x41..=0x5A => char::from_u32(vk).map(String::from).unwrap_or_default(),
        0x70..=0x87 => format!("F{}", vk - 0x6F),
        _ => format!("0x{vk:02X}"),
    }
}

fn is_modifier(vk: u32) -> bool {
    matches!(
        vk,
        VK_SHIFT | VK_CONTROL | VK_MENU | VK_LSHIFT | VK_RSHIFT | VK_LCONTROL | VK_RCONTROL | VK_LMENU | VK_RMENU | VK_LWIN | VK_RWIN
    )
}

/// Menü ve gizli mod kısayolları birlikte.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Bindings {
    pub menu: Binding,
    pub incognito: Binding,
    /// Ctrl+Alt+1…9: son 1.–9. kopyayı yapıştırır.
    pub paste_nth: bool,
}

impl Default for Bindings {
    fn default() -> Self {
        Bindings { menu: Binding::MENU_DEFAULT, incognito: Binding::INCOGNITO_DEFAULT, paste_nth: true }
    }
}

/// Kancanın tetiklediği iş.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Trigger {
    /// Popup'ı aç.
    Menu,
    /// Gizli modu aç/kapat.
    Incognito,
    /// Ctrl+Alt+rakam: son n. kopyayı (1 = en son) yapıştır.
    PasteNth(u8),
    /// Kayıt sırasında basılan birleşim (henüz denetlenmedi).
    Recorded(Binding),
    /// Kayıt Esc ile iptal edildi.
    RecordCancelled,
}

/// Bir tuş olayının sonucu.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Outcome {
    pub trigger: Option<Trigger>,
    /// Olay yutulsun, uygulamaya gitmesin.
    pub swallow: bool,
    /// Alt basılıyken tuş yutuldu: Alt bırakılınca pencerenin menü çubuğu
    /// açılmasın diye zararsız bir tuş gönderilmeli.
    pub mask: bool,
}

impl Outcome {
    fn fire(t: Trigger) -> Self {
        Outcome { trigger: Some(t), ..Default::default() }
    }
}

/// Kısayolların durum makinesi. Saf mantık; Windows'a bağlı değil.
#[derive(Debug, Default)]
pub struct Engine {
    ctrl_l: bool,
    ctrl_r: bool,
    shift_l: bool,
    shift_r: bool,
    alt_l: bool,
    /// Sağ Alt (AltGr) ya da Win basılı: kısayollar çalışmaz.
    blockers: u8,
    /// Bu basışta birlikte basılı olan değiştiricilerin birleşimi.
    peak: u8,
    /// Değiştiriciler basılıyken başka bir tuşa basıldı ya da kısayol zaten tetiklendi.
    spoiled: bool,
    /// Çift dokunma: tamamlanan temiz dokunma sayısı ve son bırakış zamanı.
    taps: u8,
    tap_mod: u8,
    last_tap_up: u32,
    press_at: u32,
    press_clean: bool,
    /// Yutulan tuş; bırakılışı da yutulur, basılı tutma tekrarları tetiklemez.
    swallowed: Option<u32>,
    /// Kayıt sürüyor.
    recording: bool,
}

impl Engine {
    fn held(&self) -> u8 {
        let mut m = 0;
        if self.ctrl_l || self.ctrl_r {
            m |= CTRL;
        }
        if self.alt_l {
            m |= ALT;
        }
        if self.shift_l || self.shift_r {
            m |= SHIFT;
        }
        m
    }

    /// Kaydı başlatır ya da durdurur.
    pub fn set_recording(&mut self, on: bool) {
        if on && !self.recording {
            self.peak = self.held();
            self.spoiled = self.held() != 0;
        }
        self.recording = on;
    }

    pub fn recording(&self) -> bool {
        self.recording
    }

    /// Basılı sanılan tuşları gerçek durumla eşitler. Bırakışı kancaya hiç
    /// gelmeyen tuşlar (Win+L ya da Ctrl+Alt+Del sonrası kilit ekranında
    /// bırakılan Win, Ctrl, Alt) yoksa sonsuza dek basılı kalır ve bütün
    /// kısayolları, kaydı ve Esc'yi engellerdi. `current` şu anki olayın tuşudur
    /// (onun durumu henüz güncellenmemiştir); `is_down` gerçek durumu söyler.
    pub fn resync(&mut self, current: u32, is_down: impl Fn(u32) -> bool) {
        let stale = |vk: u32| vk != current && !is_down(vk);
        let mut changed = false;
        for (slot, vk) in [
            (&mut self.ctrl_l, VK_LCONTROL),
            (&mut self.ctrl_r, VK_RCONTROL),
            (&mut self.shift_l, VK_LSHIFT),
            (&mut self.shift_r, VK_RSHIFT),
            (&mut self.alt_l, VK_LMENU),
        ] {
            if *slot && stale(vk) {
                *slot = false;
                changed = true;
            }
        }
        for (bit, vk) in [(1, VK_RMENU), (2, VK_LWIN), (4, VK_RWIN)] {
            if self.blockers & bit != 0 && stale(vk) {
                self.blockers &= !bit;
                changed = true;
            }
        }
        if let Some(vk) = self.swallowed
            && stale(vk)
        {
            self.swallowed = None;
        }
        if changed {
            // Önceki birleşim yarıda kaldı (bırakışları kayboldu); yeni bir başlangıç.
            self.taps = 0;
            self.press_clean = false;
            self.peak = self.held();
            self.spoiled = false;
        }
    }

    /// Bir tuş olayını işler. `time` milisaniye cinsinden (sarmalayabilir).
    pub fn on_key(&mut self, vk: u32, down: bool, time: u32, b: &Bindings) -> Outcome {
        let flag: Option<(&mut bool, u8)> = match vk {
            VK_LCONTROL | VK_CONTROL => Some((&mut self.ctrl_l, CTRL)),
            VK_RCONTROL => Some((&mut self.ctrl_r, CTRL)),
            VK_LSHIFT | VK_SHIFT => Some((&mut self.shift_l, SHIFT)),
            VK_RSHIFT => Some((&mut self.shift_r, SHIFT)),
            VK_LMENU | VK_MENU => Some((&mut self.alt_l, ALT)),
            _ => None,
        };
        if let Some((slot, bit)) = flag {
            let repeat = down && *slot;
            *slot = down;
            return self.on_modifier(bit, down, repeat, time, b);
        }
        if matches!(vk, VK_RMENU | VK_LWIN | VK_RWIN) {
            let bit = match vk {
                VK_RMENU => 1,
                VK_LWIN => 2,
                _ => 4,
            };
            if down {
                self.blockers |= bit;
                self.spoil();
            } else {
                self.blockers &= !bit;
                self.reset_if_idle();
            }
            return Outcome::default();
        }
        self.on_other(vk, down, b)
    }

    fn spoil(&mut self) {
        if self.held() != 0 || self.blockers != 0 {
            self.spoiled = true;
        }
        self.taps = 0;
        self.press_clean = false;
    }

    fn reset_if_idle(&mut self) {
        if self.held() == 0 && self.blockers == 0 {
            self.peak = 0;
            self.spoiled = false;
        }
    }

    fn on_modifier(&mut self, bit: u8, down: bool, repeat: bool, time: u32, b: &Bindings) -> Outcome {
        if down {
            if repeat {
                return Outcome::default();
            }
            let before = self.held() & !bit;
            self.peak |= self.held();
            // Çift dokunma: başka değiştirici basılıyken basmak dokunma sayılmaz.
            if before != 0 || self.blockers != 0 {
                self.taps = 0;
                self.press_clean = false;
            } else {
                if self.tap_mod != bit {
                    self.taps = 0;
                }
                self.tap_mod = bit;
                self.press_at = time;
                self.press_clean = true;
            }
            return Outcome::default();
        }

        // Bırakış: değiştirici bayrağı zaten indirildi; bırakılmadan önceki hal:
        let before = self.held() | bit;
        let mut out = Outcome::default();

        if self.recording {
            if self.held() == 0 && !self.spoiled && self.blockers == 0 && self.peak.count_ones() >= 2 {
                out = Outcome::fire(Trigger::Recorded(Binding::Mods(self.peak)));
                self.recording = false;
            }
        } else if !self.spoiled && self.blockers == 0 && before == self.peak {
            for (binding, trigger) in [(b.menu, Trigger::Menu), (b.incognito, Trigger::Incognito)] {
                if binding == Binding::Mods(self.peak) {
                    out = Outcome::fire(trigger);
                    // İlk bırakışta tetiklenir; diğer bırakışlar yeni bir tetik üretmez.
                    self.spoiled = true;
                    break;
                }
            }
        }

        // Çift dokunma.
        if out.trigger.is_none() && !self.recording {
            let tap = self.press_clean && before == bit && time.wrapping_sub(self.press_at) <= DOUBLE_TAP_MS;
            if tap {
                if self.taps == 1 && self.tap_mod == bit && time.wrapping_sub(self.last_tap_up) <= DOUBLE_TAP_MS {
                    self.taps = 0;
                    for (binding, trigger) in [(b.menu, Trigger::Menu), (b.incognito, Trigger::Incognito)] {
                        if binding == Binding::DoubleTap(bit) {
                            out = Outcome::fire(trigger);
                            break;
                        }
                    }
                } else {
                    self.taps = 1;
                    self.last_tap_up = time;
                }
            } else {
                self.taps = 0;
            }
        }
        self.press_clean = false;
        self.reset_if_idle();
        out
    }

    fn on_other(&mut self, vk: u32, down: bool, b: &Bindings) -> Outcome {
        if !down {
            if self.swallowed == Some(vk) {
                self.swallowed = None;
                return Outcome { swallow: true, ..Default::default() };
            }
            return Outcome::default();
        }
        if self.swallowed == Some(vk) {
            // Basılı tutma tekrarı.
            return Outcome { swallow: true, ..Default::default() };
        }
        let held = self.held();
        let blocked = self.blockers != 0;
        self.spoil();
        if blocked {
            return Outcome::default();
        }
        let mask = held & ALT != 0;

        if self.recording {
            if held == 0 && vk == VK_ESCAPE {
                self.recording = false;
                self.swallowed = Some(vk);
                return Outcome { trigger: Some(Trigger::RecordCancelled), swallow: true, mask: false };
            }
            self.recording = false;
            self.swallowed = Some(vk);
            return Outcome { trigger: Some(Trigger::Recorded(Binding::Combo { mods: held, vk })), swallow: true, mask };
        }

        for (binding, trigger) in [(b.menu, Trigger::Menu), (b.incognito, Trigger::Incognito)] {
            if binding == (Binding::Combo { mods: held, vk }) {
                self.swallowed = Some(vk);
                return Outcome { trigger: Some(trigger), swallow: true, mask };
            }
        }
        // Sol Ctrl+Alt + üst sıra ya da tuş takımı rakamı (AltGr sağ Alt'tır, engellidir).
        if b.paste_nth && held == CTRL | ALT {
            let n = match vk {
                0x31..=0x39 => Some(vk - 0x30),
                0x61..=0x69 => Some(vk - 0x60),
                _ => None,
            };
            if let Some(n) = n {
                self.swallowed = Some(vk);
                return Outcome { trigger: Some(Trigger::PasteNth(n as u8)), swallow: true, mask };
            }
        }
        Outcome::default()
    }
}

#[cfg(windows)]
pub use win::{key_name, spawn, HotkeyHandle};

#[cfg(windows)]
mod win {
    use std::cell::RefCell;
    use std::io;
    use std::sync::{mpsc, Arc, Mutex};
    use std::thread::JoinHandle;

    use windows::Win32::Foundation::{LPARAM, LRESULT, WPARAM};
    use windows::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows::Win32::System::Threading::GetCurrentThreadId;
    use windows::Win32::UI::Input::KeyboardAndMouse::{
        GetAsyncKeyState, GetKeyNameTextW, MapVirtualKeyW, SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_KEYUP,
        MAPVK_VK_TO_VSC, VIRTUAL_KEY,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        CallNextHookEx, GetForegroundWindow, GetMessageW, PostThreadMessageW, SetTimer, SetWindowsHookExW, UnhookWindowsHookEx, HC_ACTION,
        KBDLLHOOKSTRUCT, LLKHF_INJECTED, MSG, WH_KEYBOARD_LL, WM_KEYDOWN, WM_KEYUP, WM_QUIT, WM_SYSKEYDOWN, WM_TIMER,
        WM_SYSKEYUP,
    };

    use super::{Bindings, Engine, Trigger};

    type Callback = Box<dyn FnMut(Trigger) + Send>;

    /// Kanca iş parçacığı ile uygulama arasında paylaşılan ayarlar.
    #[derive(Default)]
    struct Control {
        bindings: Bindings,
        recording: bool,
    }

    /// Kanca iş parçacığının durumu.
    type HookState = (Engine, Callback, Arc<Mutex<Control>>);

    thread_local! {
        // Kanca, onu kuran iş parçacığında çağrılır.
        static STATE: RefCell<Option<HookState>> = const { RefCell::new(None) };
    }

    pub struct HotkeyHandle {
        thread_id: u32,
        thread: Option<JoinHandle<()>>,
        control: Arc<Mutex<Control>>,
    }

    impl HotkeyHandle {
        pub fn stop(mut self) {
            self.shutdown();
        }

        /// Geçerli kısayollar ve kayıt sürüyor mu.
        pub fn bindings(&self) -> Option<(Bindings, bool)> {
            self.control.lock().ok().map(|c| (c.bindings, c.recording))
        }

        /// Kısayolları hemen değiştirir.
        pub fn set_bindings(&self, bindings: Bindings) {
            if let Ok(mut c) = self.control.lock() {
                c.bindings = bindings;
            }
        }

        /// "Özel…" kaydını başlatır ya da durdurur. Kayıt sürerken kısayollar çalışmaz.
        pub fn set_recording(&self, on: bool) {
            if let Ok(mut c) = self.control.lock() {
                c.recording = on;
            }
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

    /// Alt bırakılınca menü çubuğu açılmasın diye atanmamış bir tuş (0xE8) gönderir.
    fn send_mask() {
        let key = |flags| INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT { wVk: VIRTUAL_KEY(0xE8), wScan: 0, dwFlags: flags, time: 0, dwExtraInfo: 0 },
            },
        };
        let inputs = [key(Default::default()), key(KEYEVENTF_KEYUP)];
        unsafe { SendInput(&inputs, std::mem::size_of::<INPUT>() as i32) };
    }

    /// Ctrl+V ya da Shift+Insert: yapıştırılan pencere hatırlanır (yapıştır → kopyala
    /// bağı, relate.rs). Tuşun kendisi engellenmez; yalnızca kısa bir not alınır.
    fn note_paste_key(vk: u32) {
        let held = |k: i32| unsafe { GetAsyncKeyState(k) } < 0;
        const VK_V: u32 = 0x56;
        const VK_INSERT: u32 = 0x2D;
        let paste = match vk {
            VK_V => held(0x11) && !held(0x12),
            VK_INSERT => held(0x10) && !held(0x11),
            _ => false,
        };
        if paste {
            let window = unsafe { GetForegroundWindow() };
            crate::relate::note_paste(window.0 as isize, None);
            crate::paste_queue::on_paste_key();
        }
    }

    unsafe extern "system" fn hook_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
        if code == HC_ACTION as i32 {
            let info = unsafe { &*(lparam.0 as *const KBDLLHOOKSTRUCT) };
            // Kendi SendInput'umuz (yapıştırma, maske) ve diğer sentetik olaylar sayılmaz.
            if !info.flags.contains(LLKHF_INJECTED) {
                let msg = wparam.0 as u32;
                let down = msg == WM_KEYDOWN || msg == WM_SYSKEYDOWN;
                let up = msg == WM_KEYUP || msg == WM_SYSKEYUP;
                if down {
                    note_paste_key(info.vkCode);
                }
                if down || up {
                    let swallow = STATE.with(|s| {
                        let mut s = s.borrow_mut();
                        let Some((engine, cb, control)) = s.as_mut() else { return false };
                        let (bindings, recording) = match control.lock() {
                            Ok(c) => (c.bindings, c.recording),
                            Err(_) => return false,
                        };
                        // Kilit ekranında bırakılan tuşlar takılı kalmasın.
                        engine.resync(info.vkCode, |vk| unsafe { GetAsyncKeyState(vk as i32) } < 0);
                        engine.set_recording(recording);
                        let out = engine.on_key(info.vkCode, down, info.time, &bindings);
                        if recording
                            && !engine.recording()
                            && let Ok(mut c) = control.lock()
                        {
                            c.recording = false;
                        }
                        if out.mask {
                            // Kancanın içinden SendInput çağrılmaz: gönderilen tuş da bu kancadan
                            // geçmek zorundadır, kanca meşgulken beklenir ve zaman aşımında
                            // Windows kancayı sessizce kaldırır (bütün kısayollar ölür).
                            std::thread::spawn(send_mask);
                        }
                        if let Some(t) = out.trigger {
                            cb(t);
                        }
                        out.swallow
                    });
                    if swallow {
                        return LRESULT(1);
                    }
                }
            }
        }
        unsafe { CallNextHookEx(None, code, wparam, lparam) }
    }

    /// Klavye düzenine göre bir tuşun adı (ör. "Z", "F5", "Page Down").
    pub fn key_name(vk: u32) -> Option<String> {
        let scan = unsafe { MapVirtualKeyW(vk, MAPVK_VK_TO_VSC) };
        if scan == 0 {
            return None;
        }
        // Genişletilmiş tuşlar (oklar, Insert/Delete, Home/End, Page Up/Down) için bit 24.
        let extended = matches!(vk, 0x21..=0x28 | 0x2D | 0x2E | 0x6F | 0x90);
        let lparam = ((scan as i32) << 16) | if extended { 1 << 24 } else { 0 };
        let mut buf = [0u16; 64];
        let n = unsafe { GetKeyNameTextW(lparam, &mut buf) };
        (n > 0).then(|| String::from_utf16_lossy(&buf[..n as usize]))
    }

    /// Kancanın yeniden kurulma aralığı.
    const REINSTALL_MS: u32 = 60_000;

    /// Kancayı kendi iş parçacığında kurar. `on_trigger` o iş parçacığında
    /// çağrılır; kanca zaman aşımına düşmesin diye kısa tutulmalıdır.
    pub fn spawn<F>(bindings: Bindings, on_trigger: F) -> io::Result<HotkeyHandle>
    where
        F: FnMut(Trigger) + Send + 'static,
    {
        let control = Arc::new(Mutex::new(Control { bindings, recording: false }));
        let shared = control.clone();
        let (ready_tx, ready_rx) = mpsc::channel::<io::Result<u32>>();
        let thread = std::thread::Builder::new()
            .name("tuckler-hotkey".into())
            .spawn(move || {
                STATE.with(|s| *s.borrow_mut() = Some((Engine::default(), Box::new(on_trigger), shared)));
                let install = || unsafe {
                    GetModuleHandleW(None)
                        .and_then(|m| SetWindowsHookExW(WH_KEYBOARD_LL, Some(hook_proc), Some(m.into()), 0))
                };
                let hook = match install() {
                    Ok(h) => h,
                    Err(e) => {
                        let _ = ready_tx.send(Err(io::Error::other(e)));
                        return;
                    }
                };
                let _ = ready_tx.send(Ok(unsafe { GetCurrentThreadId() }));

                // Windows, zamanında dönmeyen kancayı haber vermeden kaldırır (ör. sistem
                // çok yüklüyken). O zaman kısayollar ölürdü; kanca her dakika yeniden kurulur.
                let _ = unsafe { SetTimer(None, 0, REINSTALL_MS, None) };
                let mut hook = hook;
                let mut msg = MSG::default();
                while unsafe { GetMessageW(&mut msg, None, 0, 0) }.as_bool() {
                    if msg.message == WM_TIMER
                        && let Ok(fresh) = install()
                    {
                        let _ = unsafe { UnhookWindowsHookEx(hook) };
                        hook = fresh;
                    }
                }

                let _ = unsafe { UnhookWindowsHookEx(hook) };
                STATE.with(|s| *s.borrow_mut() = None);
            })?;

        match ready_rx.recv() {
            Ok(Ok(thread_id)) => Ok(HotkeyHandle { thread_id, thread: Some(thread), control }),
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

    const LC: u32 = VK_LCONTROL;
    const LA: u32 = VK_LMENU;
    const RA: u32 = VK_RMENU;
    const LS: u32 = VK_LSHIFT;
    const Z: u32 = 0x5A;
    const C: u32 = 0x43;
    const V: u32 = 0x56;

    /// (tuş, basıldı mı) olaylarını 50 ms arayla verir; tetikleri döndürür.
    fn run_with(b: &Bindings, events: &[(u32, bool)]) -> Vec<Trigger> {
        let mut e = Engine::default();
        events.iter().enumerate().filter_map(|(i, (k, d))| e.on_key(*k, *d, i as u32 * 50, b).trigger).collect()
    }

    fn run(events: &[(u32, bool)]) -> Vec<Trigger> {
        run_with(&Bindings::default(), events)
    }

    use Trigger::{Incognito, Menu};

    #[test]
    fn ctrl_alt_digit_pastes_the_nth_copy() {
        const D3: u32 = 0x33;
        assert_eq!(run(&[(LC, true), (LA, true), (D3, true), (D3, false), (LA, false), (LC, false)]), vec![Trigger::PasteNth(3)]);
        // AltGr (sağ Alt) ile yazılan karakterler etkilenmez.
        assert_eq!(run(&[(LC, true), (RA, true), (D3, true), (D3, false), (RA, false), (LC, false)]), vec![]);
        // Ctrl+rakam ya da kapalı ayar: hiçbir şey.
        assert_eq!(run(&[(LC, true), (D3, true), (D3, false), (LC, false)]), vec![]);
        let off = Bindings { paste_nth: false, ..Default::default() };
        assert_eq!(run_with(&off, &[(LC, true), (LA, true), (D3, true), (D3, false), (LA, false), (LC, false)]), vec![]);
    }

    #[test]
    fn ctrl_then_alt_released_alone_opens_menu_once() {
        assert_eq!(run(&[(LC, true), (LA, true), (LA, false), (LC, false)]), [Menu]);
    }

    #[test]
    fn order_of_press_and_release_does_not_matter() {
        assert_eq!(run(&[(LA, true), (LC, true), (LC, false), (LA, false)]), [Menu]);
    }

    #[test]
    fn auto_repeat_while_held_still_fires_once() {
        assert_eq!(run(&[(LC, true), (LC, true), (LA, true), (LA, true), (LA, false), (LC, false)]), [Menu]);
    }

    #[test]
    fn another_key_in_between_cancels() {
        assert_eq!(run(&[(LC, true), (LA, true), (C, true), (C, false), (LA, false), (LC, false)]), []);
    }

    #[test]
    fn single_modifier_does_nothing() {
        assert_eq!(run(&[(LC, true), (LC, false)]), []);
        assert_eq!(run(&[(LA, true), (LA, false)]), []);
    }

    #[test]
    fn ctrl_c_then_alt_does_not_fire() {
        assert_eq!(run(&[(LC, true), (C, true), (C, false), (LA, true), (LA, false), (LC, false)]), []);
    }

    #[test]
    fn works_again_after_full_release() {
        let seq = [(LC, true), (LA, true), (LA, false), (LC, false)];
        let mut all = seq.to_vec();
        all.extend_from_slice(&[(LC, true), (C, true), (LC, false)]);
        all.extend_from_slice(&seq);
        assert_eq!(run(&all), [Menu, Menu]);
    }

    #[test]
    fn re_pressing_alt_while_ctrl_held_does_not_fire_twice() {
        assert_eq!(run(&[(LC, true), (LA, true), (LA, false), (LA, true), (LA, false), (LC, false)]), [Menu]);
    }

    #[test]
    fn altgr_never_fires() {
        // AltGr = sol Ctrl + sağ Alt.
        assert_eq!(run(&[(LC, true), (RA, true), (RA, false), (LC, false)]), []);
        assert_eq!(run(&[(LC, true), (RA, true), (Z, true), (Z, false), (RA, false), (LC, false)]), []);
    }

    #[test]
    fn extra_modifier_changes_the_chord() {
        // Ctrl+Alt+Shift, Ctrl+Alt değildir.
        assert_eq!(run(&[(LC, true), (LA, true), (LS, true), (LS, false), (LA, false), (LC, false)]), []);
    }

    #[test]
    fn ctrl_alt_z_toggles_incognito_once_swallows_z_and_opens_no_menu() {
        let b = Bindings::default();
        let mut e = Engine::default();
        let outs: Vec<Outcome> = [(LC, true), (LA, true), (Z, true), (Z, true), (Z, false), (LA, false), (LC, false)]
            .iter()
            .map(|(k, d)| e.on_key(*k, *d, 0, &b))
            .collect();
        let fired: Vec<Trigger> = outs.iter().filter_map(|o| o.trigger).collect();
        assert_eq!(fired, [Incognito]);
        assert!(outs[2].swallow && outs[2].mask, "Z yutulur, Alt maskelenir");
        assert!(outs[3].swallow && outs[4].swallow, "tekrar ve bırakış da yutulur");
        assert!(!outs[0].swallow && !outs[5].swallow);
        // Yalnız Ctrl+Z gizli modu değiştirmez ve yutulmaz.
        let mut e = Engine::default();
        for (k, d) in [(LC, true), (Z, true), (Z, false), (LC, false)] {
            assert_eq!(e.on_key(k, d, 0, &b), Outcome::default());
        }
    }

    #[test]
    fn custom_menu_combo_and_shift_chord() {
        let b = Bindings { menu: Binding::Combo { mods: CTRL | SHIFT, vk: V }, incognito: Binding::Mods(ALT | SHIFT), paste_nth: true };
        assert_eq!(run_with(&b, &[(LC, true), (LS, true), (V, true), (V, false), (LS, false), (LC, false)]), [Menu]);
        assert_eq!(run_with(&b, &[(LA, true), (LS, true), (LS, false), (LA, false)]), [Incognito]);
        // Ctrl+Alt artık hiçbir şey yapmaz.
        assert_eq!(run_with(&b, &[(LC, true), (LA, true), (LA, false), (LC, false)]), []);
        // Ctrl+V (Shift'siz) etkilenmez.
        assert_eq!(run_with(&b, &[(LC, true), (V, true), (V, false), (LC, false)]), []);
    }

    #[test]
    fn double_tap_ctrl() {
        let b = Bindings { menu: Binding::DoubleTap(CTRL), ..Default::default() };
        let mut e = Engine::default();
        let mut at = |vk, down, t| e.on_key(vk, down, t, &b).trigger;
        assert_eq!(at(LC, true, 0), None);
        assert_eq!(at(LC, false, 80), None);
        assert_eq!(at(LC, true, 200), None);
        assert_eq!(at(LC, false, 260), Some(Menu));
        // Üçüncü dokunma yeni bir çift başlatır, hemen tetiklemez.
        assert_eq!(at(LC, true, 300), None);
        assert_eq!(at(LC, false, 350), None);

        // Arada çok beklemek, uzun basmak ya da Ctrl+C sayılmaz.
        let slow = [(LC, true, 0), (LC, false, 50), (LC, true, 900), (LC, false, 950)];
        let long = [(LC, true, 0), (LC, false, 900), (LC, true, 1000), (LC, false, 1050)];
        let copy = [(LC, true, 0), (C, true, 20), (C, false, 40), (LC, false, 60), (LC, true, 100), (LC, false, 150)];
        for seq in [&slow[..], &long[..], &copy[..]] {
            let mut e = Engine::default();
            assert!(seq.iter().all(|(k, d, t)| e.on_key(*k, *d, *t, &b).trigger.is_none()), "{seq:?}");
        }
    }

    #[test]
    fn keys_released_on_the_lock_screen_do_not_stay_stuck() {
        let b = Bindings::default();
        let nothing_down = |_: u32| false;

        // Win+L: Win'in bırakılışı kilit ekranında olur, kancaya gelmez.
        let mut e = Engine::default();
        e.on_key(VK_LWIN, true, 0, &b);
        // Döndükten sonra kayıt: Esc ve birleşim yine çalışmalı.
        e.set_recording(true);
        e.resync(LC, nothing_down);
        let fired: Vec<Trigger> = [(LC, true), (LS, true), (V, true)]
            .iter()
            .filter_map(|(k, d)| {
                e.resync(*k, |vk| vk == LC || vk == LS);
                e.on_key(*k, *d, 0, &b).trigger
            })
            .collect();
        assert_eq!(fired, [Trigger::Recorded(Binding::Combo { mods: CTRL | SHIFT, vk: V })]);

        // Ctrl+Alt+Del: Ctrl ve Alt'ın bırakılışı kaybolur; sonra menü kısayolu yine açılmalı.
        let mut e = Engine::default();
        e.on_key(LC, true, 0, &b);
        e.on_key(LA, true, 0, &b);
        e.on_key(VK_DELETE, true, 0, &b);
        let mut fired = Vec::new();
        for (k, d) in [(LC, true), (LA, true), (LA, false), (LC, false)] {
            // Gerçekte yalnızca şu an basılı olanlar basılıdır.
            let down: &[u32] = match (k, d) {
                (LC, true) => &[],
                (LA, true) => &[LC],
                (LA, false) => &[LC, LA],
                _ => &[LC],
            };
            e.resync(k, |vk| down.contains(&vk));
            fired.extend(e.on_key(k, d, 0, &b).trigger);
        }
        assert_eq!(fired, [Trigger::Menu]);
    }

    #[test]
    fn recording_reports_combos_and_chords_and_blocks_triggers() {
        let b = Bindings::default();
        let mut e = Engine::default();
        e.set_recording(true);
        let fired: Vec<Trigger> = [(LC, true), (LS, true), (V, true), (V, false), (LS, false), (LC, false)]
            .iter()
            .filter_map(|(k, d)| e.on_key(*k, *d, 0, &b).trigger)
            .collect();
        assert_eq!(fired, [Trigger::Recorded(Binding::Combo { mods: CTRL | SHIFT, vk: V })]);
        assert!(!e.recording());

        // Yalnız değiştiriciler: Ctrl+Alt kaydedilir, menü açılmaz.
        e.set_recording(true);
        let fired: Vec<Trigger> =
            [(LC, true), (LA, true), (LA, false), (LC, false)].iter().filter_map(|(k, d)| e.on_key(*k, *d, 0, &b).trigger).collect();
        assert_eq!(fired, [Trigger::Recorded(Binding::Mods(CTRL | ALT))]);

        // Ctrl+Alt+Z kayıt sırasında gizli modu değiştirmez, kaydedilir.
        e.set_recording(true);
        let fired: Vec<Trigger> = [(LC, true), (LA, true), (Z, true), (Z, false), (LA, false), (LC, false)]
            .iter()
            .filter_map(|(k, d)| e.on_key(*k, *d, 0, &b).trigger)
            .collect();
        assert_eq!(fired, [Trigger::Recorded(Binding::INCOGNITO_DEFAULT)]);

        // Esc iptal eder ve yutulur.
        e.set_recording(true);
        let out = e.on_key(VK_ESCAPE, true, 0, &b);
        assert_eq!(out.trigger, Some(Trigger::RecordCancelled));
        assert!(out.swallow && e.on_key(VK_ESCAPE, false, 0, &b).swallow);
    }

    #[test]
    fn labels() {
        let none = |_| None;
        assert_eq!(Binding::MENU_DEFAULT.label(none), "Ctrl+Alt");
        assert_eq!(Binding::INCOGNITO_DEFAULT.label(none), "Ctrl+Alt+Z");
        assert_eq!(Binding::DoubleTap(CTRL).label(none), "Ctrl ×2");
        assert_eq!(Binding::Combo { mods: CTRL | SHIFT, vk: 0x74 }.label(none), "Ctrl+Shift+F5");
        assert_eq!(Binding::Combo { mods: ALT, vk: 0xBA }.label(|_| Some("Ş".into())), "Alt+Ş");
    }

    #[test]
    fn parse_encode_and_check() {
        for b in [Binding::MENU_DEFAULT, Binding::INCOGNITO_DEFAULT, Binding::DoubleTap(CTRL), Binding::Mods(ALT | SHIFT)] {
            assert_eq!(Binding::parse(&b.encode()), Some(b));
            assert_eq!(b.check(), Ok(()));
        }
        assert_eq!(Binding::parse("combo:3"), None);
        assert_eq!(Binding::parse("mods:3:4"), None);
        assert_eq!(Binding::parse("nope:1"), None);
        assert!(Binding::Mods(CTRL).check().is_err());
        assert!(Binding::DoubleTap(CTRL | ALT).check().is_err());
        assert!(Binding::Combo { mods: 0, vk: V }.check().is_err());
        assert!(Binding::Combo { mods: SHIFT, vk: V }.check().is_err());
        assert!(Binding::Combo { mods: CTRL, vk: V }.check().is_err(), "Ctrl+V yapıştırmadır");
        assert!(Binding::Combo { mods: ALT, vk: VK_F4 }.check().is_err());
        assert!(Binding::Combo { mods: CTRL, vk: VK_LMENU }.check().is_err());
        assert_eq!(Binding::Combo { mods: CTRL | SHIFT, vk: V }.check(), Ok(()));
    }
}
