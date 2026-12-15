//! Sırayla yapıştırma: seçilen kopyalar sıraya girer; ilki panoya yazılır, kullanıcı
//! her Ctrl+V (ya da Shift+Insert) bastığında hedef uygulama panoyu okuduktan sonra
//! sıradaki yazılır. Son kopya yapıştırılınca ya da yeni bir dış kopya gelince biter.

use std::collections::VecDeque;
use std::sync::{Mutex, OnceLock};
use std::time::Duration;

use crate::watcher::ClipContent;

/// Hedef uygulama panoyu Ctrl+V'den biraz sonra okur; ondan önce değiştirilmez.
const READ_DELAY: Duration = Duration::from_millis(300);

/// Sıranın saf hali: kalan kopyalar ve toplam.
#[derive(Debug, Default)]
pub struct Queue {
    rest: VecDeque<ClipContent>,
    total: usize,
    /// Bir sonraki yazma bekliyor (tuş tekrarı ikinci kez ilerletmesin).
    busy: bool,
}

/// Bir yapıştırmadan sonra yapılacak.
#[derive(Debug, PartialEq)]
pub enum Step {
    Write(ClipContent),
    /// Son kopya yapıştırıldı.
    Done,
}

impl Queue {
    /// İlk kopya ve sıranın kendisi; boş listede `None`.
    pub fn new(items: Vec<ClipContent>) -> Option<(ClipContent, Queue)> {
        let total = items.len();
        let mut rest: VecDeque<ClipContent> = items.into();
        let first = rest.pop_front()?;
        Some((first, Queue { rest, total, busy: false }))
    }

    /// Yapıştırma tuşu görüldü: bekleyen yazma yoksa ilerlenir.
    pub fn pasted(&mut self) -> bool {
        !std::mem::replace(&mut self.busy, true)
    }

    pub fn advance(&mut self) -> Step {
        self.busy = false;
        match self.rest.pop_front() {
            Some(c) => Step::Write(c),
            None => Step::Done,
        }
    }

    /// Panodaki kopyanın sırası (1'den) ve toplam.
    pub fn position(&self) -> (usize, usize) {
        (self.total - self.rest.len(), self.total)
    }
}

static QUEUE: Mutex<Option<Queue>> = Mutex::new(None);
/// Arayüze bildirim: (sıradaki, toplam); sıra bitince `None`.
type Notify = Box<dyn Fn(Option<(usize, usize)>) + Send + Sync>;
static NOTIFY: OnceLock<Notify> = OnceLock::new();

pub fn set_notifier(f: impl Fn(Option<(usize, usize)>) + Send + Sync + 'static) {
    let _ = NOTIFY.set(Box::new(f));
}

fn notify(at: Option<(usize, usize)>) {
    if let Some(f) = NOTIFY.get() {
        f(at);
    }
}

/// Sırayı başlatır (varsa eskisini bırakır) ve ilk kopyayı panoya yazar.
#[cfg(windows)]
pub fn start(items: Vec<ClipContent>) -> std::io::Result<()> {
    let Some((first, queue)) = Queue::new(items) else { return Ok(()) };
    crate::paste::write_clipboard(&first)?;
    let at = queue.position();
    *QUEUE.lock().map_err(|_| std::io::Error::other("queue lock poisoned"))? = Some(queue);
    notify(Some(at));
    Ok(())
}

/// Sırayı bırakır; pano olduğu gibi kalır.
pub fn stop() {
    let had = QUEUE.lock().ok().and_then(|mut q| q.take()).is_some();
    if had {
        notify(None);
    }
}

/// Klavye kancasından: yapıştırma tuşu basıldı. Kanca bekletilmez; yazma ayrı
/// iş parçacığında, hedef panoyu okuduktan sonra yapılır.
#[cfg(windows)]
pub fn on_paste_key() {
    let go = QUEUE.lock().ok().is_some_and(|mut q| q.as_mut().is_some_and(Queue::pasted));
    if !go {
        return;
    }
    std::thread::spawn(|| {
        std::thread::sleep(READ_DELAY);
        let Ok(mut guard) = QUEUE.lock() else { return };
        let Some(queue) = guard.as_mut() else { return };
        match queue.advance() {
            Step::Write(content) => {
                let at = queue.position();
                drop(guard);
                if crate::paste::write_clipboard(&content).is_ok() {
                    notify(Some(at));
                } else {
                    stop();
                }
            }
            Step::Done => {
                *guard = None;
                drop(guard);
                notify(None);
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(s: &str) -> ClipContent {
        ClipContent::Text { plain: s.into(), html: None, rtf: None }
    }

    #[test]
    fn items_come_out_in_order_then_done() {
        assert!(Queue::new(Vec::new()).is_none());
        let (first, mut q) = Queue::new(vec![text("a"), text("b"), text("c")]).unwrap();
        assert_eq!(first, text("a"));
        assert_eq!(q.position(), (1, 3));
        assert!(q.pasted());
        assert_eq!(q.advance(), Step::Write(text("b")));
        assert_eq!(q.position(), (2, 3));
        assert!(q.pasted());
        assert_eq!(q.advance(), Step::Write(text("c")));
        assert!(q.pasted());
        assert_eq!(q.advance(), Step::Done);
    }

    #[test]
    fn key_repeat_does_not_skip_items() {
        let (_, mut q) = Queue::new(vec![text("a"), text("b"), text("c")]).unwrap();
        assert!(q.pasted());
        // Tuş basılı kaldı: yazma beklerken gelen tekrarlar sayılmaz.
        assert!(!q.pasted());
        assert!(!q.pasted());
        assert_eq!(q.advance(), Step::Write(text("b")));
        assert_eq!(q.position(), (2, 3));
    }
}
