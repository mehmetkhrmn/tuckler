//! Pano izleyici.
//!
//! Windows pano değişikliklerini dinler, panodaki içeriği okur ve geçmişe
//! kaydedilip kaydedilmeyeceğine karar verir.
//!
//! Kod iki katmana ayrılır:
//! - Saf karar mantığı ([`decide`]): platformdan bağımsızdır ve birim testleriyle
//!   test edilir.
//! - Windows katmanı ([`spawn`] ve `win` modülü): olayları dinler ve panodaki
//!   içeriği bir [`Snapshot`] olarak okur.

use std::path::PathBuf;
use std::time::SystemTime;

use sha2::{Digest, Sha256};

/// Tek bir öğenin en büyük boyutu (metin ve görsel için aynı): 10 MB.
pub const MAX_ITEM_BYTES: usize = 10 * 1024 * 1024;

/// Tuckler'in panoya kendi yazdığı içeriği işaretlediği özel format.
/// Bu formatı taşıyan içerik geçmişe yeni kayıt olarak eklenmez.
pub const OWN_MARKER_FORMAT: &str = "Tuckler.Internal";

/// Şifre yöneticilerinin "bu içeriği izleme" anlamında eklediği formatlar.
pub const EXCLUDE_FORMAT: &str = "ExcludeClipboardContentFromMonitorProcessing";
/// Değeri 0 olan bir DWORD ise içerik geçmişe alınmamalıdır.
pub const HISTORY_FORMAT: &str = "CanIncludeInClipboardHistory";
/// Eski pano görüntüleyicilerin uyduğu "yok say" işareti.
pub const VIEWER_IGNORE_FORMAT: &str = "Clipboard Viewer Ignore";

/// Panodan okunan içerik.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ClipContent {
    /// Metin; zengin biçimler varsa onlar da korunur.
    Text {
        plain: String,
        html: Option<String>,
        rtf: Option<String>,
    },
    /// Kopyalanan dosyalar; yalnızca yolları saklanır.
    Files(Vec<PathBuf>),
    /// Görsel; BMP dosyası baytları olarak.
    Image { bmp: Vec<u8> },
}

/// İçeriğin türü; depolama ve arayüz için.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ContentKind {
    Text,
    Files,
    Image,
}

impl ClipContent {
    pub fn kind(&self) -> ContentKind {
        match self {
            ClipContent::Text { .. } => ContentKind::Text,
            ClipContent::Files(_) => ContentKind::Files,
            ClipContent::Image { .. } => ContentKind::Image,
        }
    }

    /// Saklanacak toplam bayt sayısı (zengin biçimler dahil).
    pub fn size_bytes(&self) -> usize {
        match self {
            ClipContent::Text { plain, html, rtf } => {
                plain.len()
                    + html.as_ref().map_or(0, String::len)
                    + rtf.as_ref().map_or(0, String::len)
            }
            ClipContent::Files(paths) => paths.iter().map(|p| p.as_os_str().len()).sum(),
            ClipContent::Image { bmp } => bmp.len(),
        }
    }

    /// İçerikte saklanmaya değer bir şey yoksa `true`.
    pub fn is_empty(&self) -> bool {
        match self {
            ClipContent::Text { plain, .. } => plain.trim().is_empty(),
            ClipContent::Files(paths) => paths.is_empty(),
            ClipContent::Image { bmp } => bmp.is_empty(),
        }
    }

    /// Tekrar eden içeriği tanımak için özet (SHA-256).
    ///
    /// Metinde yalnızca düz metin özetlenir: aynı metin farklı biçimle
    /// kopyalansa da aynı öğe sayılır ve en üste taşınır.
    pub fn content_hash(&self) -> [u8; 32] {
        let mut hasher = Sha256::new();
        match self {
            ClipContent::Text { plain, .. } => {
                hasher.update(b"text\0");
                hasher.update(plain.as_bytes());
            }
            ClipContent::Files(paths) => {
                hasher.update(b"files\0");
                for path in paths {
                    hasher.update(path.to_string_lossy().as_bytes());
                    hasher.update(b"\0");
                }
            }
            ClipContent::Image { bmp } => {
                hasher.update(b"image\0");
                hasher.update(bmp);
            }
        }
        hasher.finalize().into()
    }
}

/// Panoda bulunan özel işaret formatları.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Markers {
    /// `ExcludeClipboardContentFromMonitorProcessing` var.
    pub exclude_from_monitor: bool,
    /// `CanIncludeInClipboardHistory` var ve değeri 0.
    pub history_disallowed: bool,
    /// `Clipboard Viewer Ignore` var.
    pub viewer_ignore: bool,
    /// Tuckler'in kendi işaret formatı var.
    pub own_write: bool,
}

impl Markers {
    /// Bir şifre yöneticisi içeriği izlenmemesi için işaretlemiş mi?
    pub fn set_by_password_manager(&self) -> bool {
        self.exclude_from_monitor || self.history_disallowed || self.viewer_ignore
    }
}

/// Bir pano değişikliğinde okunan her şey.
#[derive(Debug, Clone)]
pub struct Snapshot {
    pub markers: Markers,
    pub content: Option<ClipContent>,
    /// Kopyalamanın yapıldığı uygulamanın dosya adı (ör. `chrome.exe`).
    pub source_app: Option<String>,
    pub captured_at: SystemTime,
    pub origin: Origin,
}

/// Kopyanın yapıldığı pencere: "related" bağları için (relate.rs).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Origin {
    /// Uygulama + pencere başlığının özeti (aynı sekme); başlık saklanmaz.
    pub context: Option<i64>,
    /// Ön plandaki pencerenin kimliği (yapıştır → kopyala); 0 bilinmiyor.
    pub window: isize,
    /// Tuckler'ın ekran görüntüsü aracından: uygulama ne olursa olsun "Ekran görüntüsü".
    pub screenshot: bool,
}

/// Geçmişe kaydedilecek öğe.
#[derive(Debug, Clone, PartialEq)]
pub struct ClipItem {
    pub content: ClipContent,
    pub hash: [u8; 32],
    pub source_app: Option<String>,
    pub captured_at: SystemTime,
    pub origin: Origin,
}

/// Bir öğenin neden kaydedilmediği.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SkipReason {
    /// Tuckler'in kendi yazdığı içerik.
    OwnWrite,
    /// Bir şifre yöneticisi içeriği işaretlemiş (gizlilik Katman 1).
    PasswordManager,
    /// Bir tarayıcının gizli sekmesinden kopyalandı (tarayıcı içeriği işaretlemiş).
    PrivateBrowsing,
    /// İçerik boş ya da okunamadı.
    Empty,
    /// İçerik 10 MB sınırını aşıyor.
    TooLarge { bytes: usize },
    /// Gizli bilgi algılayıcısı (Katman 2) parola, anahtar ya da kimlik numarası buldu.
    Secret(crate::secret::SecretKind),
}

/// İzleyicinin bir pano değişikliği için verdiği karar.
#[derive(Debug, Clone, PartialEq)]
pub enum Decision {
    Record(ClipItem),
    Skip(SkipReason),
}

/// Bir pano görüntüsünün kaydedilip kaydedilmeyeceğine karar verir.
///
/// Sıra önemlidir: önce Tuckler'in kendi yazdığı içerik, sonra şifre
/// yöneticisi işaretleri kontrol edilir. Böylece işaretli bir şifrenin
/// boyutu ya da içeriği hiç incelenmez.
pub fn decide(snapshot: Snapshot) -> Decision {
    if snapshot.markers.own_write {
        return Decision::Skip(SkipReason::OwnWrite);
    }
    if snapshot.markers.set_by_password_manager() {
        // Tarayıcılar gizli sekmeden kopyalananı aynı işaretlerle panoya koyar; o zaman
        // kullanıcıya "parola" değil "gizli sekme" denir.
        let browser = snapshot.source_app.as_deref().is_some_and(is_browser);
        return Decision::Skip(if browser { SkipReason::PrivateBrowsing } else { SkipReason::PasswordManager });
    }
    let Some(content) = snapshot.content else {
        return Decision::Skip(SkipReason::Empty);
    };
    if content.is_empty() {
        return Decision::Skip(SkipReason::Empty);
    }
    let bytes = content.size_bytes();
    if bytes > MAX_ITEM_BYTES {
        return Decision::Skip(SkipReason::TooLarge { bytes });
    }
    Decision::Record(ClipItem {
        hash: content.content_hash(),
        content,
        source_app: snapshot.source_app,
        captured_at: snapshot.captured_at,
        origin: snapshot.origin,
    })
}

/// Gizli sekmesi olan bilinen tarayıcılar (dosya adı, büyük/küçük harf fark etmez).
pub fn is_browser(app: &str) -> bool {
    const BROWSERS: [&str; 8] =
        ["chrome.exe", "msedge.exe", "firefox.exe", "brave.exe", "opera.exe", "vivaldi.exe", "librewolf.exe", "waterfox.exe"];
    BROWSERS.iter().any(|b| b.eq_ignore_ascii_case(app))
}

/// Katman 2: kaydedilecek metin gizli görünüyorsa kararı atlamaya çevirir.
/// "Yine de kaydet" bu adımdan geçmez.
pub fn screen_secrets(decision: Decision, sensitivity: crate::secret::Sensitivity, personal: bool) -> Decision {
    if let Decision::Record(ClipItem { content: ClipContent::Text { plain, .. }, .. }) = &decision
        && let Some(kind) = crate::secret::detect(plain, sensitivity, personal)
    {
        return Decision::Skip(SkipReason::Secret(kind));
    }
    decision
}

/// Kullanıcı "Yine de kaydet" dediğinde verilen karar: şifre yöneticisi
/// işaretleri yok sayılır, diğer kurallar (kendi yazımımız, boş, boyut) aynen geçerlidir.
/// Yalnızca kullanıcının açık isteğiyle çağrılmalıdır.
pub fn decide_with_consent(mut snapshot: Snapshot) -> Decision {
    snapshot.markers.exclude_from_monitor = false;
    snapshot.markers.history_disallowed = false;
    snapshot.markers.viewer_ignore = false;
    decide(snapshot)
}

/// `CanIncludeInClipboardHistory` formatının ham verisini yorumlar.
/// Değer 0 olan bir DWORD ise geçmişe alınmamalıdır.
pub fn history_disallowed(raw: &[u8]) -> bool {
    match raw.get(..4) {
        Some(bytes) => u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]) == 0,
        None => false,
    }
}

/// Ham RTF baytlarını metne çevirir (sondaki NUL karakterleri atılır).
pub fn rtf_from_raw(raw: &[u8]) -> Option<String> {
    let end = raw.iter().rposition(|&b| b != 0).map_or(0, |i| i + 1);
    let text = String::from_utf8_lossy(&raw[..end]).into_owned();
    if text.is_empty() { None } else { Some(text) }
}

#[cfg(windows)]
pub use win::{read_snapshot, spawn, window_app, window_origin, WatcherHandle};

#[cfg(windows)]
mod win {
    use std::io;
    use std::path::PathBuf;
    use std::sync::mpsc;
    use std::thread;
    use std::time::SystemTime;

    use clipboard_master::{CallbackResult, ClipboardHandler, Master, Shutdown};
    use clipboard_win::{formats, raw, Clipboard, Getter};
    use windows::Win32::Foundation::{CloseHandle, HWND};
    use windows::Win32::System::Threading::{
        OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32,
        PROCESS_QUERY_LIMITED_INFORMATION,
    };
    use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowTextW, GetWindowThreadProcessId};
    use windows::core::PWSTR;

    use super::*;

    /// Panoyu açmak için deneme sayısı (başka bir uygulama açık tutuyor olabilir).
    const OPEN_ATTEMPTS: usize = 10;

    /// Çalışan izleyiciyi durdurmak için tutamaç.
    pub struct WatcherHandle {
        shutdown: Option<Shutdown>,
        thread: Option<thread::JoinHandle<io::Result<()>>>,
    }

    impl WatcherHandle {
        /// İzleyiciyi durdurur ve iş parçacığının bitmesini bekler.
        pub fn stop(mut self) -> io::Result<()> {
            self.shutdown_and_join()
        }

        fn shutdown_and_join(&mut self) -> io::Result<()> {
            if let Some(shutdown) = self.shutdown.take() {
                shutdown.signal();
            }
            match self.thread.take() {
                Some(thread) => thread
                    .join()
                    .unwrap_or_else(|_| Err(io::Error::other("watcher thread panicked"))),
                None => Ok(()),
            }
        }
    }

    impl Drop for WatcherHandle {
        fn drop(&mut self) {
            let _ = self.shutdown_and_join();
        }
    }

    struct Handler<F> {
        on_decision: F,
    }

    impl<F: FnMut(Decision)> ClipboardHandler for Handler<F> {
        fn on_clipboard_change(&mut self) -> CallbackResult {
            match read_snapshot() {
                Ok(snapshot) => (self.on_decision)(decide(snapshot)),
                // Pano o an okunamadıysa bu değişiklik atlanır; izleme sürer.
                Err(_) => (self.on_decision)(Decision::Skip(SkipReason::Empty)),
            }
            CallbackResult::Next
        }

        fn on_clipboard_error(&mut self, _error: io::Error) -> CallbackResult {
            CallbackResult::Next
        }
    }

    /// İzleyiciyi ayrı bir iş parçacığında başlatır. Her pano değişikliğinde
    /// `on_decision` bir [`Decision`] ile çağrılır.
    pub fn spawn<F>(on_decision: F) -> io::Result<WatcherHandle>
    where
        F: FnMut(Decision) + Send + 'static,
    {
        let (ready_tx, ready_rx) = mpsc::channel::<io::Result<Shutdown>>();
        let thread = thread::Builder::new()
            .name("tuckler-watcher".into())
            .spawn(move || {
                // Master, dinleyici penceresini bu iş parçacığında oluşturur;
                // mesaj döngüsü de aynı iş parçacığında çalışmalıdır.
                let mut master = match Master::new(Handler { on_decision }) {
                    Ok(master) => master,
                    Err(error) => {
                        let message = error.to_string();
                        let _ = ready_tx.send(Err(error));
                        return Err(io::Error::other(message));
                    }
                };
                let _ = ready_tx.send(Ok(master.shutdown_channel()));
                master.run()
            })?;

        let shutdown = ready_rx
            .recv()
            .map_err(|_| io::Error::other("watcher thread exited before starting"))??;
        Ok(WatcherHandle {
            shutdown: Some(shutdown),
            thread: Some(thread),
        })
    }

    /// Panodaki içeriği ve işaretleri okur.
    pub fn read_snapshot() -> io::Result<Snapshot> {
        let captured_at = SystemTime::now();
        let source_app = source_app();
        let origin = origin(source_app.as_deref());
        let _guard = Clipboard::new_attempts(OPEN_ATTEMPTS).map_err(to_io)?;

        let markers = read_markers();
        // İşaretli içerik hiç okunmaz: şifre bellekte gereksiz yere tutulmaz.
        let content = if markers.own_write || markers.set_by_password_manager() {
            None
        } else {
            read_content()
        };

        Ok(Snapshot {
            markers,
            content,
            source_app,
            captured_at,
            origin,
        })
    }

    fn read_markers() -> Markers {
        let has = |name: &str| {
            raw::register_format(name).is_some_and(|f| raw::is_format_avail(f.get()))
        };
        let history_disallowed = raw::register_format(HISTORY_FORMAT)
            .filter(|f| raw::is_format_avail(f.get()))
            .and_then(|f| {
                let mut data = Vec::new();
                formats::RawData(f.get()).read_clipboard(&mut data).ok()?;
                Some(history_disallowed(&data))
            })
            .unwrap_or(false);

        Markers {
            exclude_from_monitor: has(EXCLUDE_FORMAT),
            history_disallowed,
            viewer_ignore: has(VIEWER_IGNORE_FORMAT),
            own_write: has(OWN_MARKER_FORMAT),
        }
    }

    fn read_content() -> Option<ClipContent> {
        // Sınırı aşan büyük veriyi hiç kopyalamamak için önce boyuta bakılır.
        let too_big = |format: u32| raw::size(format).is_some_and(|s| s.get() > MAX_ITEM_BYTES);

        if raw::is_format_avail(formats::CF_UNICODETEXT) {
            if too_big(formats::CF_UNICODETEXT) {
                return Some(oversized_text());
            }
            let mut plain = String::new();
            formats::Unicode.read_clipboard(&mut plain).ok()?;
            let html = formats::Html::new().and_then(|html| {
                if !raw::is_format_avail(html.code()) || too_big(html.code()) {
                    return None;
                }
                let mut out = String::new();
                html.read_clipboard(&mut out).ok().map(|_| out)
            });
            let rtf = raw::register_format("Rich Text Format").and_then(|f| {
                let f = f.get();
                if !raw::is_format_avail(f) || too_big(f) {
                    return None;
                }
                let mut data = Vec::new();
                formats::RawData(f).read_clipboard(&mut data).ok()?;
                rtf_from_raw(&data)
            });
            return Some(ClipContent::Text { plain, html, rtf });
        }

        if raw::is_format_avail(formats::CF_HDROP) {
            let mut paths: Vec<String> = Vec::new();
            formats::FileList.read_clipboard(&mut paths).ok()?;
            return Some(ClipContent::Files(paths.into_iter().map(PathBuf::from).collect()));
        }

        if raw::is_format_avail(formats::CF_DIB) || raw::is_format_avail(formats::CF_BITMAP) {
            if raw::is_format_avail(formats::CF_DIB) && too_big(formats::CF_DIB) {
                return Some(ClipContent::Image { bmp: vec![0; MAX_ITEM_BYTES + 1] });
            }
            let mut bmp = Vec::new();
            formats::Bitmap.read_clipboard(&mut bmp).ok()?;
            return Some(ClipContent::Image { bmp });
        }

        None
    }

    /// Sınırı aşan metin okunmadan, karar katmanının reddedeceği bir yer
    /// tutucuyla temsil edilir.
    fn oversized_text() -> ClipContent {
        ClipContent::Text {
            plain: "x".repeat(MAX_ITEM_BYTES + 1),
            html: None,
            rtf: None,
        }
    }

    /// Kopyalamanın yapıldığı uygulamanın dosya adı. Panonun sahibi olan
    /// pencere yoksa ön plandaki pencereye bakılır.
    fn source_app() -> Option<String> {
        let owner = raw::get_owner()
            .map(|p| HWND(p.as_ptr()))
            .unwrap_or_else(|| unsafe { GetForegroundWindow() });
        window_app(owner.0 as isize)
    }

    /// Pencerenin uygulamasının dosya adı (ör. `chrome.exe`).
    pub fn window_app(window: isize) -> Option<String> {
        let owner = HWND(window as *mut _);
        if owner.0.is_null() {
            return None;
        }
        let mut pid = 0u32;
        unsafe { GetWindowThreadProcessId(owner, Some(&mut pid)) };
        if pid == 0 {
            return None;
        }
        unsafe {
            let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
            let mut buf = [0u16; 1024];
            let mut len = buf.len() as u32;
            let result = QueryFullProcessImageNameW(
                process,
                PROCESS_NAME_WIN32,
                PWSTR(buf.as_mut_ptr()),
                &mut len,
            );
            let _ = CloseHandle(process);
            result.ok()?;
            let path = PathBuf::from(String::from_utf16_lossy(&buf[..len as usize]));
            path.file_name().map(|n| n.to_string_lossy().into_owned())
        }
    }

    /// Ön plandaki pencere ve başlığının özeti. Başlık bellekte kısa süre durur, saklanmaz.
    fn origin(app: Option<&str>) -> super::Origin {
        window_origin(unsafe { GetForegroundWindow() }.0 as isize, app)
    }

    /// Bir pencere ve başlığının özeti (aynı sekme bağı için).
    pub fn window_origin(window: isize, app: Option<&str>) -> super::Origin {
        let window = HWND(window as *mut _);
        if window.0.is_null() {
            return super::Origin::default();
        }
        let mut buf = [0u16; 512];
        let n = unsafe { GetWindowTextW(window, &mut buf) };
        let title = String::from_utf16_lossy(&buf[..n.max(0) as usize]);
        super::Origin {
            context: app.and_then(|a| crate::relate::context_key(a, &title)),
            window: window.0 as isize,
            screenshot: false,
        }
    }

    fn to_io(error: clipboard_win::ErrorCode) -> io::Error {
        io::Error::other(error.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(plain: &str) -> ClipContent {
        ClipContent::Text {
            plain: plain.to_string(),
            html: None,
            rtf: None,
        }
    }

    #[test]
    fn consent_records_a_password_but_keeps_other_rules() {
        let marked = Markers { exclude_from_monitor: true, ..Markers::default() };
        assert!(matches!(decide_with_consent(snapshot(Some(text("s3cret")), marked)), Decision::Record(_)));
        let own = Markers { exclude_from_monitor: true, own_write: true, ..Markers::default() };
        assert_eq!(decide_with_consent(snapshot(Some(text("x")), own)), Decision::Skip(SkipReason::OwnWrite));
        assert_eq!(decide_with_consent(snapshot(None, marked)), Decision::Skip(SkipReason::Empty));
    }

    fn snapshot(content: Option<ClipContent>, markers: Markers) -> Snapshot {
        Snapshot {
            markers,
            content,
            source_app: Some("notepad.exe".to_string()),
            captured_at: SystemTime::UNIX_EPOCH,
            origin: Origin::default(),
        }
    }

    #[test]
    fn plain_text_is_recorded_with_source_and_hash() {
        let decision = decide(snapshot(Some(text("merhaba")), Markers::default()));
        let Decision::Record(item) = decision else {
            panic!("expected Record, got {decision:?}");
        };
        assert_eq!(item.content, text("merhaba"));
        assert_eq!(item.source_app.as_deref(), Some("notepad.exe"));
        assert_eq!(item.hash, text("merhaba").content_hash());
        assert_eq!(item.captured_at, SystemTime::UNIX_EPOCH);
    }

    #[test]
    fn rich_text_keeps_html_and_rtf() {
        let content = ClipContent::Text {
            plain: "kalın".into(),
            html: Some("<b>kalın</b>".into()),
            rtf: Some(r"{\rtf1 \b kalın}".into()),
        };
        let Decision::Record(item) = decide(snapshot(Some(content.clone()), Markers::default()))
        else {
            panic!("expected Record");
        };
        assert_eq!(item.content, content);
    }

    #[test]
    fn own_write_is_skipped_even_if_also_marked_by_password_manager() {
        let markers = Markers {
            own_write: true,
            exclude_from_monitor: true,
            ..Markers::default()
        };
        assert_eq!(
            decide(snapshot(Some(text("x")), markers)),
            Decision::Skip(SkipReason::OwnWrite)
        );
    }

    #[test]
    fn each_password_manager_marker_skips_the_item() {
        let cases = [
            Markers { exclude_from_monitor: true, ..Markers::default() },
            Markers { history_disallowed: true, ..Markers::default() },
            Markers { viewer_ignore: true, ..Markers::default() },
        ];
        for markers in cases {
            assert_eq!(
                decide(snapshot(Some(text("S3cr3t!pass")), markers)),
                Decision::Skip(SkipReason::PasswordManager),
                "markers: {markers:?}"
            );
        }
    }

    #[test]
    fn a_marked_copy_from_a_browser_is_a_private_tab() {
        let markers = Markers { history_disallowed: true, ..Markers::default() };
        for app in ["chrome.exe", "MSEDGE.EXE", "firefox.exe", "brave.exe", "opera.exe", "vivaldi.exe"] {
            let mut snap = snapshot(Some(text("gizli")), markers);
            snap.source_app = Some(app.to_string());
            assert_eq!(decide(snap), Decision::Skip(SkipReason::PrivateBrowsing), "app: {app}");
        }
        // İşaretsiz tarayıcı kopyası normal kaydedilir.
        let mut snap = snapshot(Some(text("açık")), Markers::default());
        snap.source_app = Some("chrome.exe".to_string());
        assert!(matches!(decide(snap), Decision::Record(_)));
    }

        #[test]
    fn password_manager_skip_happens_before_size_check() {
        let markers = Markers { exclude_from_monitor: true, ..Markers::default() };
        let huge = text(&"a".repeat(MAX_ITEM_BYTES + 1));
        assert_eq!(
            decide(snapshot(Some(huge), markers)),
            Decision::Skip(SkipReason::PasswordManager)
        );
    }

    #[test]
    fn missing_or_blank_content_is_skipped() {
        let empty_cases = [
            None,
            Some(text("")),
            Some(text("  \r\n\t ")),
            Some(ClipContent::Files(vec![])),
            Some(ClipContent::Image { bmp: vec![] }),
        ];
        for content in empty_cases {
            assert_eq!(
                decide(snapshot(content.clone(), Markers::default())),
                Decision::Skip(SkipReason::Empty),
                "content: {content:?}"
            );
        }
    }

    #[test]
    fn size_limit_is_inclusive_at_10_mb() {
        let at_limit = text(&"a".repeat(MAX_ITEM_BYTES));
        assert!(matches!(
            decide(snapshot(Some(at_limit), Markers::default())),
            Decision::Record(_)
        ));

        let over = text(&"a".repeat(MAX_ITEM_BYTES + 1));
        assert_eq!(
            decide(snapshot(Some(over), Markers::default())),
            Decision::Skip(SkipReason::TooLarge { bytes: MAX_ITEM_BYTES + 1 })
        );
    }

    #[test]
    fn size_counts_rich_formats_too() {
        let half = MAX_ITEM_BYTES / 2;
        let content = ClipContent::Text {
            plain: "a".repeat(half),
            html: Some("b".repeat(half)),
            rtf: Some("c".to_string()),
        };
        assert_eq!(content.size_bytes(), MAX_ITEM_BYTES + 1);
        assert!(matches!(
            decide(snapshot(Some(content), Markers::default())),
            Decision::Skip(SkipReason::TooLarge { .. })
        ));
    }

    #[test]
    fn oversized_image_is_skipped() {
        let image = ClipContent::Image { bmp: vec![0; MAX_ITEM_BYTES + 1] };
        assert!(matches!(
            decide(snapshot(Some(image), Markers::default())),
            Decision::Skip(SkipReason::TooLarge { .. })
        ));
    }

    #[test]
    fn files_are_recorded_as_paths() {
        let files = ClipContent::Files(vec![PathBuf::from(r"C:\Users\a\rapor.pdf")]);
        let Decision::Record(item) = decide(snapshot(Some(files.clone()), Markers::default()))
        else {
            panic!("expected Record");
        };
        assert_eq!(item.content.kind(), ContentKind::Files);
        assert_eq!(item.content, files);
    }

    #[test]
    fn same_plain_text_hashes_equal_regardless_of_formatting() {
        let plain = text("aynı metin");
        let rich = ClipContent::Text {
            plain: "aynı metin".into(),
            html: Some("<i>aynı metin</i>".into()),
            rtf: None,
        };
        assert_eq!(plain.content_hash(), rich.content_hash());
        assert_ne!(plain.content_hash(), text("başka metin").content_hash());
    }

    #[test]
    fn hashes_differ_across_kinds_with_same_bytes() {
        let as_text = text("C:\\a.txt");
        let as_files = ClipContent::Files(vec![PathBuf::from("C:\\a.txt")]);
        assert_ne!(as_text.content_hash(), as_files.content_hash());
    }

    #[test]
    fn history_format_is_disallowed_only_when_dword_is_zero() {
        assert!(history_disallowed(&0u32.to_le_bytes()));
        assert!(!history_disallowed(&1u32.to_le_bytes()));
        assert!(!history_disallowed(&[]));
        assert!(!history_disallowed(&[0, 0]));
    }

    #[test]
    fn rtf_trailing_nuls_are_trimmed() {
        assert_eq!(rtf_from_raw(b"{\\rtf1 x}\0\0").as_deref(), Some("{\\rtf1 x}"));
        assert_eq!(rtf_from_raw(b"\0\0"), None);
        assert_eq!(rtf_from_raw(b""), None);
    }
}
