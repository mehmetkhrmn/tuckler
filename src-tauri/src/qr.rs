//! QR kod: metni QR olarak göstermek ve görseldeki QR kodu okumak. Tamamen çevrimdışı.

use qrcode::render::svg;
use qrcode::{EcLevel, QrCode};

fn code(text: &str) -> Result<QrCode, String> {
    QrCode::with_error_correction_level(text.as_bytes(), EcLevel::M).map_err(|_| "too long for a QR code".to_string())
}

/// Metnin QR kodu, SVG olarak (yalnızca kareler; metnin kendisi SVG'ye yazılmaz).
pub fn svg(text: &str) -> Result<String, String> {
    Ok(code(text)?
        .render::<svg::Color>()
        .min_dimensions(240, 240)
        .dark_color(svg::Color("#000000"))
        .light_color(svg::Color("#ffffff"))
        .build())
}

/// Bir karenin piksel boyu ve çevresindeki boş kenar (kare sayısı; okuyucular 4 ister).
const SCALE: u32 = 10;
const QUIET: u32 = 4;

/// Metnin QR kodu, siyah-beyaz görsel olarak (kaydetmek ve panoya koymak için).
pub fn image(text: &str) -> Result<image::GrayImage, String> {
    let code = code(text)?;
    let n = code.width() as u32;
    let colors = code.to_colors();
    let side = (n + 2 * QUIET) * SCALE;
    Ok(image::GrayImage::from_fn(side, side, |x, y| {
        let (cx, cy) = (x / SCALE, y / SCALE);
        let inside = cx >= QUIET && cy >= QUIET && cx < n + QUIET && cy < n + QUIET;
        let dark = inside && colors[((cy - QUIET) * n + (cx - QUIET)) as usize] == qrcode::Color::Dark;
        image::Luma([if dark { 0 } else { 255 }])
    }))
}

/// QR görseli dosya ya da pano biçiminde (PNG, JPG ya da panoya yazılacak BMP).
pub fn encode(text: &str, format: image::ImageFormat) -> Result<Vec<u8>, String> {
    let img = image::DynamicImage::ImageLuma8(image(text)?).to_rgb8();
    let mut out = std::io::Cursor::new(Vec::new());
    img.write_to(&mut out, format).map_err(|e| e.to_string())?;
    Ok(out.into_inner())
}

/// Görseldeki QR kodların metinleri (okunabilenler, bulunma sırasıyla).
pub fn read(bmp: &[u8]) -> Vec<String> {
    let Ok(img) = image::load_from_memory_with_format(bmp, image::ImageFormat::Bmp) else {
        return Vec::new();
    };
    let luma = img.to_luma8();
    let mut prepared =
        rqrr::PreparedImage::prepare_from_greyscale(luma.width() as usize, luma.height() as usize, |x, y| {
            luma.get_pixel(x as u32, y as u32)[0]
        });
    prepared.detect_grids().into_iter().filter_map(|g| g.decode().ok().map(|(_, text)| text)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_drawn_code_reads_back() {
        let text = "https://example.com/şehir?x=1";
        let bmp = encode(text, image::ImageFormat::Bmp).unwrap();
        assert_eq!(read(&bmp), [text]);
        let png = encode(text, image::ImageFormat::Png).unwrap();
        assert_eq!(&png[1..4], b"PNG");
    }

    #[test]
    fn svg_has_no_text_and_long_text_fails() {
        let out = svg("gizli metin").unwrap();
        assert!(out.starts_with("<?xml") && out.contains("<svg") && !out.contains("gizli"));
        assert!(svg(&"x".repeat(5000)).is_err());
    }

    #[test]
    fn images_without_a_code_give_nothing() {
        assert!(read(&crate::thumbnail::tests::bmp(60, 40)).is_empty());
        assert!(read(b"not an image").is_empty());
    }
}
