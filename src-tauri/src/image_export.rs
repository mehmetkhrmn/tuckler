//! Görsel kopyayı dosyaya kaydetmek (PNG/JPG) ve boyutunu küçültmek.

use image::{DynamicImage, ImageFormat};

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Format {
    Png,
    Jpg,
}

impl Format {
    /// Dosya adının uzantısından (büyük/küçük harf fark etmez).
    pub fn from_path(path: &str) -> Option<Format> {
        let ext = std::path::Path::new(path).extension()?.to_str()?.to_ascii_lowercase();
        match ext.as_str() {
            "png" => Some(Format::Png),
            "jpg" | "jpeg" => Some(Format::Jpg),
            _ => None,
        }
    }
}

/// Yüzde 10–100 arası ölçek; 100 dokunmaz. En küçük kenar 1 piksel.
fn scaled(img: DynamicImage, percent: u32) -> DynamicImage {
    let p = percent.clamp(10, 100);
    if p == 100 {
        return img;
    }
    let w = (img.width() * p / 100).max(1);
    let h = (img.height() * p / 100).max(1);
    img.resize_exact(w, h, image::imageops::FilterType::Lanczos3)
}

fn decode(bmp: &[u8]) -> Result<DynamicImage, String> {
    image::load_from_memory_with_format(bmp, ImageFormat::Bmp).map_err(|e| e.to_string())
}

/// Dosya baytları. JPG saydamlığı taşımaz; beyaz zemine oturtulur, kalite 90.
pub fn encode(bmp: &[u8], format: Format, percent: u32) -> Result<Vec<u8>, String> {
    let img = scaled(decode(bmp)?, percent);
    let mut out = std::io::Cursor::new(Vec::new());
    match format {
        Format::Png => img.write_to(&mut out, ImageFormat::Png).map_err(|e| e.to_string())?,
        Format::Jpg => {
            let rgba = img.to_rgba8();
            let mut rgb = image::RgbImage::new(rgba.width(), rgba.height());
            for (x, y, p) in rgba.enumerate_pixels() {
                let a = p[3] as u32;
                let mix = |c: u8| ((c as u32 * a + 255 * (255 - a)) / 255) as u8;
                rgb.put_pixel(x, y, image::Rgb([mix(p[0]), mix(p[1]), mix(p[2])]));
            }
            image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 90)
                .encode_image(&rgb)
                .map_err(|e| e.to_string())?;
        }
    }
    Ok(out.into_inner())
}

/// Küçültülmüş görsel, panoya yazılacak BMP olarak.
pub fn resized_bmp(bmp: &[u8], percent: u32) -> Result<Vec<u8>, String> {
    let img = scaled(decode(bmp)?, percent);
    let mut out = std::io::Cursor::new(Vec::new());
    img.write_to(&mut out, ImageFormat::Bmp).map_err(|e| e.to_string())?;
    Ok(out.into_inner())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::thumbnail::tests::bmp;

    #[test]
    fn saves_png_and_jpg_at_the_chosen_size() {
        let src = bmp(40, 20);
        let png = encode(&src, Format::Png, 100).unwrap();
        assert_eq!(&png[1..4], b"PNG");
        assert_eq!(image::load_from_memory(&png).unwrap().width(), 40);
        let jpg = encode(&src, Format::Jpg, 50).unwrap();
        assert_eq!(&jpg[..2], &[0xFF, 0xD8]);
        let back = image::load_from_memory(&jpg).unwrap();
        assert_eq!((back.width(), back.height()), (20, 10));
        let small = resized_bmp(&src, 25).unwrap();
        assert_eq!(crate::category::bmp_size(&small), Some((10, 5)));
    }

    #[test]
    fn format_comes_from_the_extension() {
        assert_eq!(Format::from_path(r"C:\a\b.PNG"), Some(Format::Png));
        assert_eq!(Format::from_path("x.jpeg"), Some(Format::Jpg));
        assert_eq!(Format::from_path("x.gif"), None);
        assert_eq!(Format::from_path("noext"), None);
    }
}
