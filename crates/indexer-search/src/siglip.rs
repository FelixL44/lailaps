//! `SigLIP 2` (`google/siglip2-base-patch16-224`) photo/text encoder via ONNX Runtime (FEL-201).
//!
//! 100 % offline: both towers load from the SHA-256-pinned `models/siglip2/` files.
//! - Vision tower (fp16, ~177 MB) is only loaded for indexing (`with_vision = true`).
//! - Text tower (int8, ~270 MB) is the live-search path.
//!
//! Both return `pooler_output` (768d), L2-normalised, so `dot = cosine`.

use std::path::Path;
use std::sync::{Mutex, OnceLock};

use anyhow::{anyhow, Result};
use image::imageops::FilterType;
use image::{DynamicImage, ImageDecoder, ImageReader};
use ort::session::Session;
use ort::value::Tensor;
use tokenizers::Tokenizer;

use crate::embedder::l2_normalize;

pub const SIGLIP_DIMS: usize = 768;
/// SigLIP was trained on texts padded to exactly 64 tokens; shorter padding hurts quality.
const TEXT_LEN: usize = 64;
const PAD_ID: i64 = 0;
const IMAGE_SIZE: u32 = 224;

static ORT_ENV: OnceLock<ort::environment::Environment> = OnceLock::new();

/// ONNX Runtime allows exactly one environment per process; share it across encoders.
fn ort_env() -> Result<&'static ort::environment::Environment> {
    if let Some(env) = ORT_ENV.get() {
        return Ok(env);
    }
    let env = ort::init().build().map_err(|e| anyhow!("ort env: {e}"))?;
    Ok(ORT_ENV.get_or_init(|| env))
}

fn session(workspace_root: &Path, file: &str) -> Result<Session> {
    let p = workspace_root.join("models/siglip2").join(file);
    anyhow::ensure!(p.is_file(), "Missing {} – run `indexer-pur setup` first", p.display());
    let threads = std::thread::available_parallelism().map_or(4, |n| n.get().min(8));
    Session::builder(ort_env()?)
        .map_err(|e| anyhow!("ort builder: {e}"))?
        .with_intra_threads(threads)
        .map_err(|e| anyhow!("ort threads: {e}"))?
        // Idle ORT workers otherwise busy-spin and steal CPU from llama.cpp between queries.
        .with_config_entry("session.intra_op.allow_spinning", "0")
        .map_err(|e| anyhow!("ort spinning: {e}"))?
        // Explicit CPU EP: ort's default auto-device policy registers CoreML on macOS, which
        // compiles hundreds of temp `.mlmodelc` partitions per process and diverges from Windows.
        .with_execution_providers([ort::ep::CPU::default().build()])
        .map_err(|e| anyhow!("ort cpu ep: {e}"))?
        .commit_from_file(&p)
        .map_err(|e| anyhow!("ort load {}: {e}", p.display()))
}

/// Text tower: turns a query into the vector space of the photos. All a search needs.
pub struct SiglipText {
    text: Mutex<Session>,
    tokenizer: Tokenizer,
}

/// Image tower: embeds photos. All an index build needs.
pub struct SiglipVision(Mutex<Session>);

impl SiglipText {
    pub fn load(workspace_root: &Path) -> Result<Self> {
        let tokenizer = Tokenizer::from_file(workspace_root.join("models/siglip2/tokenizer.json"))
            .map_err(|e| anyhow!("siglip tokenizer: {e}"))?;
        Ok(Self { text: Mutex::new(session(workspace_root, "text_model_int8.onnx")?), tokenizer })
    }

    pub fn embed_text(&self, query: &str) -> Result<Vec<f32>> {
        // The caption prefix keeps non-English queries on photos: bare German ones drift to German
        // screenshots (49 vs. 26 of 120 top-10 hits on a real library).
        // SigLIP 2 text preprocessing: lowercase, Gemma tokenizer (+<eos>), pad to 64.
        let enc = self
            .tokenizer
            .encode(format!("a photo of {}", query.to_lowercase()), true)
            .map_err(|e| anyhow!("siglip tokenize: {e}"))?;
        let mut ids: Vec<i64> = enc.get_ids().iter().map(|&i| i64::from(i)).collect();
        ids.truncate(TEXT_LEN);
        ids.resize(TEXT_LEN, PAD_ID);
        let input = Tensor::from_array(([1usize, TEXT_LEN], ids))?;
        let mut s = self.text.lock().map_err(|_| anyhow!("siglip text lock poisoned"))?;
        let out = s.run(ort::inputs!["input_ids" => input])?;
        pooled(&out["pooler_output"])
    }

    /// Whether `typed` looks like a misspelling of `word`: the tokenizer knows common words of many
    /// languages whole ("sunset", "Kleid") and cuts a typo into more pieces than the word it was
    /// meant to be. No dictionary needed.
    pub fn looks_misspelled(&self, typed: &str, word: &str) -> Result<bool> {
        let pieces = |w: &str| -> Result<u32> {
            let enc = self.tokenizer.encode(w.to_lowercase(), false).map_err(|e| anyhow!("siglip tokenize: {e}"))?;
            Ok(enc.get_attention_mask().iter().sum()) // without the padding
        };
        Ok(pieces(typed)? > pieces(word)?)
    }
}

impl SiglipVision {
    pub fn load(workspace_root: &Path) -> Result<Self> {
        Ok(Self(Mutex::new(session(workspace_root, "vision_model_fp16.onnx")?)))
    }

    pub fn embed_image(&self, path: &Path) -> Result<Vec<f32>> {
        // `image` crate first (deterministic across OSes); OS decoder (ImageIO, WIC) for HEIC/HEIF etc.
        let rgb: Vec<u8> = match open_upright(path) {
            Ok(img) => img
                .resize_exact(IMAGE_SIZE, IMAGE_SIZE, FilterType::Triangle)
                .to_rgb8()
                .into_raw(),
            Err(_) => indexer_os::decode_image_rgb_square(path, IMAGE_SIZE)?,
        };
        let plane = (IMAGE_SIZE * IMAGE_SIZE) as usize;
        let mut chw = vec![0f32; 3 * plane];
        for (i, px) in rgb.chunks_exact(3).enumerate() {
            for c in 0..3 {
                // rescale 1/255, normalise mean 0.5 / std 0.5 → [-1, 1]
                chw[c * plane + i] = f32::from(px[c]) / 127.5 - 1.0;
            }
        }
        let input = Tensor::from_array(([1usize, 3, IMAGE_SIZE as usize, IMAGE_SIZE as usize], chw))?;
        let mut s = self.0.lock().map_err(|_| anyhow!("siglip vision lock poisoned"))?;
        let out = s.run(ort::inputs!["pixel_values" => input])?;
        pooled(&out["pooler_output"])
    }
}

/// `image::open` plus the EXIF rotation, which it ignores (phones store portrait shots sideways).
pub(crate) fn open_upright(path: &Path) -> image::ImageResult<DynamicImage> {
    let mut decoder = ImageReader::open(path)?.with_guessed_format()?.into_decoder()?;
    let orientation = decoder.orientation()?;
    let mut img = DynamicImage::from_decoder(decoder)?;
    img.apply_orientation(orientation);
    Ok(img)
}

fn pooled(v: &ort::value::DynValue) -> Result<Vec<f32>> {
    let (_, data) = v.try_extract_tensor::<f32>()?;
    anyhow::ensure!(data.len() >= SIGLIP_DIMS, "unexpected pooler_output size {}", data.len());
    let mut e = data[..SIGLIP_DIMS].to_vec();
    l2_normalize(&mut e);
    Ok(e)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    #[test]
    fn exif_rotation_is_applied() {
        use image::ImageEncoder;
        let p = tempfile::tempdir().unwrap();
        let p = p.path().join("portrait.jpg");
        // Little-endian TIFF with one tag: Orientation (0x0112) = 6, "rotate 90° clockwise".
        let exif = [b"II*\0\x08\0\0\0\x01\0\x12\x01\x03\0\x01\0\0\0\x06\0\0\0\0\0\0\0".as_slice()].concat();
        let mut enc = image::codecs::jpeg::JpegEncoder::new(std::fs::File::create(&p).unwrap());
        enc.set_exif_metadata(exif).unwrap();
        enc.write_image(&[128; 40 * 20 * 3], 40, 20, image::ExtendedColorType::Rgb8).unwrap();
        let img = open_upright(&p).unwrap();
        assert_eq!((img.width(), img.height()), (20, 40));
    }

    #[test]
    fn a_typo_is_told_from_a_word_that_resembles_another() {
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
        if !root.join("models/siglip2/text_model_int8.onnx").is_file() {
            eprintln!("skipping: SigLIP missing");
            return;
        }
        let enc = SiglipText::load(&root).unwrap();
        for (typed, word) in [("Kucehn", "kuchen"), ("Kündigngsfrist", "kundigungsfrist"), ("Pyhon", "python")] {
            assert!(enc.looks_misspelled(typed, word).unwrap(), "{typed}");
        }
        for (typed, word) in [("Kleid", "klein"), ("sunset", "subset"), ("Statue", "status"), ("Mädchen", "manchen")] {
            assert!(!enc.looks_misspelled(typed, word).unwrap(), "{typed}");
        }
    }

    /// Real-model check on a synthetic public-corpus photo (skipped without `setup` + corpus).
    #[test]
    fn siglip_matches_dog_in_snow_photo_over_beach_query() {
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
        let photo = root.join("eval/public/corpus/Photos/Familie_Unsortiert/IMG_5001.jpg");
        if !root.join("models/siglip2/vision_model_fp16.onnx").is_file() || !photo.is_file() {
            eprintln!("skipping: SigLIP or public corpus missing");
            return;
        }
        let (enc, vision) = (SiglipText::load(&root).unwrap(), SiglipVision::load(&root).unwrap());
        let img = vision.embed_image(&photo).unwrap();
        let dog = enc.embed_text("ein brauner Hund im Schnee").unwrap();
        let beach = enc.embed_text("sunset at a sandy beach with a palm tree").unwrap();
        let dot = |a: &[f32], b: &[f32]| a.iter().zip(b).map(|(x, y)| x * y).sum::<f32>();
        assert_eq!(img.len(), SIGLIP_DIMS);
        assert!(dot(&img, &dog) > dot(&img, &beach), "dog {} vs beach {}", dot(&img, &dog), dot(&img, &beach));

        // HEIC (iPhone default) goes through the ImageIO fallback and must land on ~the same vector.
        #[cfg(target_os = "macos")]
        {
            let td = tempfile::tempdir().unwrap();
            let heic = td.path().join("dog.heic");
            let ok = std::process::Command::new("sips")
                .args(["-s", "format", "heic"])
                .arg(&photo)
                .arg("--out")
                .arg(&heic)
                .output()
                .is_ok_and(|o| o.status.success());
            if ok {
                let v = vision.embed_image(&heic).unwrap();
                assert!(dot(&img, &v) > 0.9, "heic vs jpeg cosine {}", dot(&img, &v));
            }
        }
    }
}
