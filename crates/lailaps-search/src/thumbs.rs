//! Square JPEG thumbnails for the UI's photo strip and preview column (FEL-229/231).

use std::io::Cursor;
use std::path::Path;

use anyhow::{Context, Result};
use image::imageops::FilterType;
use image::RgbImage;

/// A `size`×`size` centre-cropped JPEG of `src`, in memory: the daemon seals it before it touches
/// the disk (FEL-226). HEIC/HEIF go through the OS decoder like SigLIP.
pub fn thumbnail_jpeg(src: &Path, size: u32) -> Result<Vec<u8>> {
    let img = match crate::siglip::open_upright(src) {
        Ok(img) => img.resize_to_fill(size, size, FilterType::Triangle).to_rgb8(),
        Err(_) => RgbImage::from_raw(size, size, lailaps_os::decode_image_rgb_square(src, size)?)
            .context("OS decoder returned a wrong buffer size")?,
    };
    let mut out = Cursor::new(Vec::new());
    img.write_to(&mut out, image::ImageFormat::Jpeg)
        .with_context(|| format!("encode thumbnail of {}", src.display()))?;
    Ok(out.into_inner())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn thumbnail_is_a_square_jpeg() {
        let dir = tempfile::tempdir().unwrap();
        let src = dir.path().join("wide.png");
        RgbImage::from_pixel(400, 100, image::Rgb([200, 30, 30])).save(&src).unwrap();
        let t = image::load_from_memory(&thumbnail_jpeg(&src, 64).unwrap()).unwrap();
        assert_eq!((t.width(), t.height()), (64, 64));
        assert!(thumbnail_jpeg(&dir.path().join("missing.jpg"), 64).is_err());
    }
}
