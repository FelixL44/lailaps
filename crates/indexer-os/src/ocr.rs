use std::path::Path;

use anyhow::Result;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OcrBlock {
    pub text: String,
    pub confidence: f32,
    /// Normalized bounding box `[x, y, width, height]` in `[0.0, 1.0]`.
    pub bbox_norm: [f32; 4],
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OcrOutput {
    pub full_text: String,
    pub word_count: usize,
    pub blocks: Vec<OcrBlock>,
    pub engine: String,
}

/// Adapter #2: OS-native fast OCR (macOS Apple Vision / Windows.Media.Ocr + RapidOCR-ONNX fallback).
/// Full native recognition pipeline is wired in FEL-199.
pub trait OcrEngine: Send + Sync {
    fn engine_name(&self) -> &'static str;

    fn supported_languages(&self) -> &'static [&'static str] {
        &["de", "en", "es", "pt"]
    }

    fn recognize_image(&self, path: &Path) -> Result<OcrOutput>;
}

pub struct PlatformOcrAdapter;

impl OcrEngine for PlatformOcrAdapter {
    fn engine_name(&self) -> &'static str {
        #[cfg(target_os = "macos")]
        {
            "apple-vision"
        }
        #[cfg(target_os = "windows")]
        {
            "windows-media-ocr+rapidocr-onnx"
        }
        #[cfg(not(any(target_os = "macos", target_os = "windows")))]
        {
            "rapidocr-onnx"
        }
    }

    fn recognize_image(&self, path: &Path) -> Result<OcrOutput> {
        anyhow::bail!(
            "OCR invocation on {} not yet wired (scheduled for FEL-199 on engine '{}')",
            path.display(),
            self.engine_name()
        )
    }
}

pub fn default_ocr_engine() -> Box<dyn OcrEngine> {
    Box::new(PlatformOcrAdapter)
}
