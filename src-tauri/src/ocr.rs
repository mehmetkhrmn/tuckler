//! Resimlerdeki yazının Windows OCR ile okunması; okunan yazı aramaya girer.
//!
//! OCR yavaş olabilir, bu yüzden ayrı bir iş parçacığında sırayla yapılır.
//! İçerik hiçbir yere gönderilmez: Windows.Media.Ocr cihazda çalışır.

use std::sync::{mpsc, Mutex};
use std::thread;

use crate::storage::Store;

/// Açılışta, okunmamış eski resimlerden en fazla bu kadarı sıraya alınır.
const BACKLOG: usize = 200;

/// OCR kuyruğu; resim kaydedilince öğe kimliği buraya gönderilir.
pub struct Queue(mpsc::Sender<i64>);

impl Queue {
    pub fn push(&self, id: i64) {
        let _ = self.0.send(id);
    }
}

/// İşçiyi başlatır ve okunmamış eski resimleri sıraya koyar.
pub fn spawn<F>(with_store: F) -> Queue
where
    F: Fn(&mut dyn FnMut(&Store)) + Send + 'static,
{
    let (tx, rx) = mpsc::channel::<i64>();
    let queue = Queue(tx.clone());
    thread::spawn(move || {
        let mut backlog = Vec::new();
        with_store(&mut |s| backlog = s.images_without_text(BACKLOG).unwrap_or_default());
        for id in backlog {
            let _ = tx.send(id);
        }
        drop(tx);
        let Some(engine) = win::Engine::new() else {
            eprintln!("tuckler: Windows OCR is not available; image text will not be searchable");
            return;
        };
        for id in rx {
            let mut bmp = None;
            with_store(&mut |s| bmp = s.image_needing_text(id).ok().flatten());
            let Some(bmp) = bmp else { continue };
            // Okunamayan resimde boş yazı saklanır ki yeniden denenmesin.
            let text = engine.read(&bmp).unwrap_or_default();
            with_store(&mut |s| {
                if let Err(e) = s.set_image_text(id, &text) {
                    eprintln!("tuckler: could not save image text: {e}");
                }
            });
        }
    });
    queue
}

/// Depoyu kilitleyip işi yapan yardımcı (kilit OCR sırasında tutulmaz).
pub fn locked(store: &Mutex<Store>, f: &mut dyn FnMut(&Store)) {
    if let Ok(s) = store.lock() {
        f(&s);
    }
}

mod win {
    use windows::Graphics::Imaging::{BitmapAlphaMode, BitmapDecoder, BitmapPixelFormat, SoftwareBitmap};
    use windows::Media::Ocr::OcrEngine;
    use windows::Storage::Streams::{DataWriter, InMemoryRandomAccessStream};
    use windows::Win32::System::WinRT::{RoInitialize, RO_INIT_MULTITHREADED};

    pub struct Engine(OcrEngine);

    impl Engine {
        /// Kullanıcının dillerinden biri için OCR motoru; dil paketi yoksa `None`.
        pub fn new() -> Option<Self> {
            // İş parçacığı WinRT için hazırlanır; zaten hazırsa hata yok sayılır.
            let _ = unsafe { RoInitialize(RO_INIT_MULTITHREADED) };
            OcrEngine::TryCreateFromUserProfileLanguages().ok().map(Self)
        }

        pub fn read(&self, bmp: &[u8]) -> windows::core::Result<String> {
            let stream = InMemoryRandomAccessStream::new()?;
            let writer = DataWriter::CreateDataWriter(&stream)?;
            writer.WriteBytes(bmp)?;
            writer.StoreAsync()?.join()?;
            writer.DetachStream()?;
            stream.Seek(0)?;
            let decoder = BitmapDecoder::CreateAsync(&stream)?.join()?;
            let max = OcrEngine::MaxImageDimension()?;
            if decoder.PixelWidth()? > max || decoder.PixelHeight()? > max {
                return Ok(String::new());
            }
            let bitmap = decoder.GetSoftwareBitmapAsync()?.join()?;
            let bitmap = SoftwareBitmap::ConvertWithAlpha(&bitmap, BitmapPixelFormat::Bgra8, BitmapAlphaMode::Premultiplied)?;
            let result = self.0.RecognizeAsync(&bitmap)?.join()?;
            Ok(result.Text()?.to_string_lossy())
        }
    }
}

#[cfg(test)]
mod tests {
    use windows::core::w;
    use windows::Win32::Graphics::Gdi::*;

    /// GDI ile beyaz zemine siyah yazı çizer ve BMP dosyası baytları döndürür.
    fn text_bmp(text: &str) -> Vec<u8> {
        let (w, h) = (900i32, 120i32);
        let mut out = Vec::new();
        unsafe {
            let dc = CreateCompatibleDC(None);
            let bmp = CreateCompatibleBitmap(GetDC(None), w, h);
            let old = SelectObject(dc, bmp.into());
            let rect = windows::Win32::Foundation::RECT { left: 0, top: 0, right: w, bottom: h };
            FillRect(dc, &rect, HBRUSH(GetStockObject(WHITE_BRUSH).0));
            let font = CreateFontW(64, 0, 0, 0, 400, 0, 0, 0, DEFAULT_CHARSET, OUT_DEFAULT_PRECIS, CLIP_DEFAULT_PRECIS, CLEARTYPE_QUALITY, 0, w!("Segoe UI"));
            SelectObject(dc, font.into());
            let wide: Vec<u16> = text.encode_utf16().collect();
            let _ = TextOutW(dc, 20, 20, &wide);
            let mut info = BITMAPINFO::default();
            info.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as u32;
            info.bmiHeader.biWidth = w;
            info.bmiHeader.biHeight = h;
            info.bmiHeader.biPlanes = 1;
            info.bmiHeader.biBitCount = 32;
            let mut pixels = vec![0u8; (w * h * 4) as usize];
            SelectObject(dc, old);
            GetDIBits(dc, bmp, 0, h as u32, Some(pixels.as_mut_ptr().cast()), &mut info, DIB_RGB_COLORS);
            let _ = DeleteDC(dc);
            let header = 14 + 40;
            out.extend_from_slice(b"BM");
            out.extend_from_slice(&((header + pixels.len()) as u32).to_le_bytes());
            out.extend_from_slice(&[0; 4]);
            out.extend_from_slice(&(header as u32).to_le_bytes());
            let ih = std::slice::from_raw_parts((&info.bmiHeader as *const BITMAPINFOHEADER).cast::<u8>(), 40);
            out.extend_from_slice(ih);
            out.extend_from_slice(&pixels);
        }
        out
    }

    #[test]
    fn reads_text_from_an_image_on_this_machine() {
        let Some(engine) = super::win::Engine::new() else {
            eprintln!("no OCR language on this machine; skipped");
            return;
        };
        let text = engine.read(&text_bmp("Invoice 2026 Tuckler")).unwrap();
        assert!(text.contains("Tuckler") && text.contains("2026"), "read: {text:?}");
        assert_eq!(engine.read(&[1, 2, 3]).ok(), None);
    }
}
