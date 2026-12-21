//! `SigLIP 2` (`google/siglip2-base-patch16-224`) photo/text encoder via ONNX Runtime (FEL-201).
//!
//! 100 % offline: both towers load from the SHA-256-pinned `models/siglip2/` files.
//! - Vision tower (fp16, ~177 MB) is only loaded for indexing (`with_vision = true`).
//! - Text tower (int8, ~270 MB) is the live-search path.
//!
//! Both return `pooler_output` (768d), L2-normalised, so `dot = cosine`.

use std::path::Path;
use std::sync::Mutex;

use anyhow::{anyhow, Context, Result};
use image::imageops::FilterType;
use ort::session::Session;
use ort::value::Tensor;
use tokenizers::Tokenizer;

use crate::embedder::l2_normalize;

pub const SIGLIP_DIMS: usize = 768;
/// SigLIP was trained on texts padded to exactly 64 tokens; shorter padding hurts quality.
const TEXT_LEN: usize = 64;
const PAD_ID: i64 = 0;
const IMAGE_SIZE: u32 = 224;

pub struct SiglipEncoder {
    _env: ort::environment::Environment,
    text: Mutex<Session>,
    vision: Option<Mutex<Session>>,
    tokenizer: Tokenizer,
}

impl SiglipEncoder {
    pub fn load(workspace_root: &Path, with_vision: bool) -> Result<Self> {
        let dir = workspace_root.join("models/siglip2");
        let env = ort::init().build().map_err(|e| anyhow!("ort env: {e}"))?;
        let session = |file: &str| -> Result<Session> {
            let p = dir.join(file);
            anyhow::ensure!(p.is_file(), "Missing {} – run `indexer-pur setup` first", p.display());
            let threads = std::thread::available_parallelism().map_or(4, |n| n.get().min(8));
            Session::builder(&env)
                .map_err(|e| anyhow!("ort builder: {e}"))?
                .with_intra_threads(threads)
                .map_err(|e| anyhow!("ort threads: {e}"))?
                // Idle ORT workers otherwise busy-spin and steal CPU from llama.cpp between queries.
                .with_config_entry("session.intra_op.allow_spinning", "0")
                .map_err(|e| anyhow!("ort spinning: {e}"))?
                .commit_from_file(&p)
                .map_err(|e| anyhow!("ort load {}: {e}", p.display()))
        };
        let tokenizer = Tokenizer::from_file(dir.join("tokenizer.json"))
            .map_err(|e| anyhow!("siglip tokenizer: {e}"))?;
        let text = session("text_model_int8.onnx")?;
        let vision = if with_vision {
            Some(Mutex::new(session("vision_model_fp16.onnx")?))
        } else {
            None
        };
        Ok(Self {
            _env: env,
            text: Mutex::new(text),
            vision,
            tokenizer,
        })
    }

    /// Frees the ~180 MB vision tower once indexing is done (search only needs the text tower).
    pub fn drop_vision(&mut self) {
        self.vision = None;
    }

    pub fn embed_text(&self, query: &str) -> Result<Vec<f32>> {
        // SigLIP 2 text preprocessing: lowercase, Gemma tokenizer (+<eos>), pad to 64.
        let enc = self
            .tokenizer
            .encode(query.to_lowercase(), true)
            .map_err(|e| anyhow!("siglip tokenize: {e}"))?;
        let mut ids: Vec<i64> = enc.get_ids().iter().map(|&i| i64::from(i)).collect();
        ids.truncate(TEXT_LEN);
        ids.resize(TEXT_LEN, PAD_ID);
        let input = Tensor::from_array(([1usize, TEXT_LEN], ids))?;
        let mut s = self.text.lock().map_err(|_| anyhow!("siglip text lock poisoned"))?;
        let out = s.run(ort::inputs!["input_ids" => input])?;
        pooled(&out["pooler_output"])
    }

    pub fn embed_image(&self, path: &Path) -> Result<Vec<f32>> {
        let vision = self
            .vision
            .as_ref()
            .ok_or_else(|| anyhow!("SigLIP loaded without vision tower"))?;
        // shortcut: `image` crate has no HEIC decoder; HEIC photos get no visual vector until we
        // add an OS decoder (ImageIO / WIC) behind the OcrEngine-style adapter.
        let img = image::open(path)
            .with_context(|| format!("decode {}", path.display()))?
            .resize_exact(IMAGE_SIZE, IMAGE_SIZE, FilterType::Triangle)
            .to_rgb8();
        let plane = (IMAGE_SIZE * IMAGE_SIZE) as usize;
        let mut chw = vec![0f32; 3 * plane];
        for (i, px) in img.pixels().enumerate() {
            for c in 0..3 {
                // rescale 1/255, normalise mean 0.5 / std 0.5 → [-1, 1]
                chw[c * plane + i] = f32::from(px[c]) / 127.5 - 1.0;
            }
        }
        let input = Tensor::from_array(([1usize, 3, IMAGE_SIZE as usize, IMAGE_SIZE as usize], chw))?;
        let mut s = vision.lock().map_err(|_| anyhow!("siglip vision lock poisoned"))?;
        let out = s.run(ort::inputs!["pixel_values" => input])?;
        pooled(&out["pooler_output"])
    }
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

    /// Real-model check on a synthetic public-corpus photo (skipped without `setup` + corpus).
    #[test]
    fn siglip_matches_dog_in_snow_photo_over_beach_query() {
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
        let photo = root.join("eval/public/corpus/Photos/Familie_Unsortiert/IMG_5001.jpg");
        if !root.join("models/siglip2/vision_model_fp16.onnx").is_file() || !photo.is_file() {
            eprintln!("skipping: SigLIP or public corpus missing");
            return;
        }
        let enc = SiglipEncoder::load(&root, true).unwrap();
        let img = enc.embed_image(&photo).unwrap();
        let dog = enc.embed_text("ein brauner Hund im Schnee").unwrap();
        let beach = enc.embed_text("sunset at a sandy beach with a palm tree").unwrap();
        let dot = |a: &[f32], b: &[f32]| a.iter().zip(b).map(|(x, y)| x * y).sum::<f32>();
        assert_eq!(img.len(), SIGLIP_DIMS);
        assert!(dot(&img, &dog) > dot(&img, &beach), "dog {} vs beach {}", dot(&img, &dog), dot(&img, &beach));
    }
}
