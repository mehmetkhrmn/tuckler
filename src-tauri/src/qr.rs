//! QR kod: metni QR olarak göstermek ve görseldeki QR kodu okumak. Tamamen çevrimdışı.

use qrcode::render::svg;
use qrcode::{EcLevel, QrCode};

/// Metnin QR kodu, SVG olarak (yalnızca kareler; metnin kendisi SVG'ye yazılmaz).
pub fn svg(text: &str) -> Result<String, String> {
    let code = QrCode::with_error_correction_level(text.as_bytes(), EcLevel::M)
        .map_err(|_| "too long for a QR code".to_string())?;
    Ok(code
        .render::<svg::Color>()
        .min_dimensions(240, 240)
        .dark_color(svg::Color("#000000"))
        .light_color(svg::Color("#ffffff"))
        .build())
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

    /// QR kodu 4 piksellik karelerle, kenar boşluğuyla BMP'ye çizer.
    fn qr_bmp(text: &str) -> Vec<u8> {
        let code = QrCode::new(text.as_bytes()).unwrap();
        let n = code.width() as u32;
        let colors = code.to_colors();
        let (scale, quiet) = (4, 4);
        let side = (n + 2 * quiet) * scale;
        let img = image::GrayImage::from_fn(side, side, |x, y| {
            let (cx, cy) = (x / scale, y / scale);
            let dark = cx >= quiet && cy >= quiet && cx < n + quiet && cy < n + quiet && {
                colors[((cy - quiet) * n + (cx - quiet)) as usize] == qrcode::Color::Dark
            };
            image::Luma([if dark { 0 } else { 255 }])
        });
        let mut out = std::io::Cursor::new(Vec::new());
        image::DynamicImage::ImageLuma8(img).to_rgb8().write_to(&mut out, image::ImageFormat::Bmp).unwrap();
        out.into_inner()
    }

    #[test]
    fn a_drawn_code_reads_back() {
        let text = "https://example.com/şehir?x=1";
        assert_eq!(read(&qr_bmp(text)), [text]);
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
