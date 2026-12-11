//! Resim önizlemeleri: listede gösterilen küçük JPEG'ler.

use std::io::Cursor;

/// Önizlemenin en uzun kenarı (piksel); yüksek DPI ekranlarda da net görünsün diye iki katı.
pub const MAX_SIDE: u32 = 240;

/// Panodaki BMP baytlarından küçük bir JPEG üretir; okunamazsa `None`.
pub fn make(bmp: &[u8]) -> Option<Vec<u8>> {
    let img = image::load_from_memory_with_format(bmp, image::ImageFormat::Bmp).ok()?;
    let small = img.thumbnail(MAX_SIDE, MAX_SIDE).to_rgb8();
    let mut out = Cursor::new(Vec::new());
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 80).encode_image(&small).ok()?;
    Some(out.into_inner())
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// Test için düz renkli bir BMP dosyası.
    pub(crate) fn bmp(width: u32, height: u32) -> Vec<u8> {
        let img = image::RgbImage::from_pixel(width, height, image::Rgb([200, 40, 40]));
        let mut out = Cursor::new(Vec::new());
        img.write_to(&mut out, image::ImageFormat::Bmp).unwrap();
        out.into_inner()
    }

    #[test]
    fn thumbnails_are_small_jpegs_with_the_same_shape() {
        let jpeg = make(&bmp(1920, 1080)).unwrap();
        assert_eq!(&jpeg[..2], &[0xFF, 0xD8]);
        let back = image::load_from_memory(&jpeg).unwrap();
        assert_eq!((back.width(), back.height()), (240, 135));
        assert!(make(&[1, 2, 3]).is_none());
    }
}
