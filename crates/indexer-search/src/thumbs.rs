//! Square JPEG thumbnails for the UI's photo strip and preview column (FEL-229/231).

use std::path::Path;

use anyhow::{Context, Result};
use image::imageops::FilterType;
use image::RgbImage;

/// Writes a `size`×`size` centre-cropped JPEG of `src` to `dst` (atomically, via a temp file next
/// to it, so a reader never sees half an image). HEIC/HEIF go through the OS decoder like SigLIP.
pub fn write_thumbnail(src: &Path, dst: &Path, size: u32) -> Result<()> {
    let img = match image::open(src) {
        Ok(img) => img.resize_to_fill(size, size, FilterType::Triangle).to_rgb8(),
        Err(_) => RgbImage::from_raw(size, size, indexer_os::decode_image_rgb_square(src, size)?)
            .context("OS decoder returned a wrong buffer size")?,
    };
    let tmp = dst.with_extension("tmp");
    img.save_with_format(&tmp, image::ImageFormat::Jpeg)
        .with_context(|| format!("write thumbnail {}", tmp.display()))?;
    std::fs::rename(&tmp, dst)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn thumbnail_is_a_square_jpeg() {
        let dir = tempfile::tempdir().unwrap();
        let src = dir.path().join("wide.png");
        RgbImage::from_pixel(400, 100, image::Rgb([200, 30, 30])).save(&src).unwrap();
        let dst = dir.path().join("t.jpg");
        write_thumbnail(&src, &dst, 64).unwrap();
        let t = image::open(&dst).unwrap();
        assert_eq!((t.width(), t.height()), (64, 64));
        assert!(!dir.path().join("t.tmp").exists());
        assert!(write_thumbnail(&dir.path().join("missing.jpg"), &dst, 64).is_err());
    }
}
