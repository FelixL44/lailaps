//! `S4` hybrid text + `SigLIP 2` photo fusion and `S5` episodic priors (FEL-201, `PLAN.md` §3.3/§7).
//!
//! Three channels over ONE shared extraction pass (fast-path + OCR + EXIF-geo + provenance):
//! - `bm25`   `B3` multi-field BM25F
//! - `dense`  `S3` Qwen3-Embedding split-context (best text-dense stage from FEL-200)
//! - `photo`  `SigLIP 2` text tower vs. image vectors (all photos, incl. doc photos)
//!
//! Fusion variants (one-variable ladder):
//! - `S4-rrf`         uncalibrated Reciprocal Rank Fusion (k = 60)
//! - `S4-calibrated`  per-channel Platt scaling fitted on the `dev` split + deterministic
//!                    query-modality gate, combined as noisy-OR of calibrated probabilities
//! - `S5-mtime`       `S4-calibrated` + time prior on file `mtime` (the naive baseline)
//! - `S5-priors`      `S4-calibrated` + time prior on content/EXIF date + offline-geo prior

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::Instant;

use anyhow::{Context, Result};
use indexer_os::current_memory_footprint_bytes;
use indexer_search::priors::{
    parse_modality, parse_time, query_place_candidates, time_agreement, QueryModality,
};
use indexer_search::{ascii_fold_lowercase, SearchResultHit, SiglipEncoder, TextEmbedder};
use serde::{Deserialize, Serialize};
use usearch::{Index, IndexOptions, MetricKind, ScalarKind};

use crate::bm25f_fulltext::{extract_corpus_docs, B3FulltextIndex, FileProcessOutcome};
use crate::dense_text::{DenseStageConfig, DenseTextIndex};

const CHANNEL_DEPTH: usize = 50;
const RRF_K: f32 = 60.0;
/// Log-odds bonus/penalty of the `S5` priors (fixed, not tuned on dev).
const TIME_PRIOR_LOGIT: f32 = 1.2;
const GEO_PRIOR_LOGIT: f32 = 1.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum HybridMode {
    Rrf,
    Calibrated,
    PriorsMtime,
    PriorsEvent,
}

impl HybridMode {
    pub fn stage_id(self) -> &'static str {
        match self {
            Self::Rrf => "S4-hybrid-rrf",
            Self::Calibrated => "S4-hybrid-calibrated",
            Self::PriorsMtime => "S5-priors-mtime",
            Self::PriorsEvent => "S5-priors-event-geo",
        }
    }

    pub fn needs_calibration(self) -> bool {
        !matches!(self, Self::Rrf)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Channel {
    Bm25,
    Dense,
    Photo,
}

const CHANNELS: [Channel; 3] = [Channel::Bm25, Channel::Dense, Channel::Photo];

impl Channel {
    /// Feature fed to the Platt sigmoid: BM25 is unbounded, cosines are already in [-1, 1].
    fn feature(self, score: f32) -> f32 {
        match self {
            Self::Bm25 => score.max(0.0).ln_1p(),
            Self::Dense | Self::Photo => score,
        }
    }

    /// Deterministic query-modality gate (weights the channel's calibrated probability).
    fn gate(self, m: QueryModality) -> f32 {
        match (self, m) {
            (Self::Photo, QueryModality::Photo) => 1.0,
            (Self::Photo, QueryModality::Document) => 0.2,
            (Self::Photo, QueryModality::Unknown) => 0.6,
            (_, QueryModality::Photo) => 0.7,
            _ => 1.0,
        }
    }
}

/// `p = sigmoid(a * feature + b)` per channel.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Calibration {
    pub params: HashMap<Channel, (f32, f32)>,
    pub fitted_on_queries: usize,
    pub samples: HashMap<Channel, (usize, usize)>,
}

impl Calibration {
    /// Platt parameters fitted on the public `dev` split (`dev_s4-calibrated.calibration.json`).
    /// shortcut: BM25 scores scale with corpus size, so these drift on large personal corpora;
    /// refit on `eval/personal` dev once it exists (FEL-224).
    pub fn public_default() -> Self {
        Self {
            params: HashMap::from([
                (Channel::Bm25, (6.66996, -27.129738)),
                (Channel::Dense, (33.883144, -19.633085)),
                (Channel::Photo, (54.319798, -9.494287)),
            ]),
            fitted_on_queries: 30,
            samples: HashMap::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HybridBuildMetrics {
    pub indexed_files: usize,
    pub photos_embedded: usize,
    pub photo_embed_secs: f64,
    pub photos_per_min: f64,
    pub text_docs_per_min: f64,
    pub index_disk_bytes: u64,
    pub kb_per_file: f64,
    pub peak_ram_mib: Option<f64>,
    pub elapsed_secs: f64,
}

#[derive(Serialize, Deserialize)]
struct DocMeta {
    abs_path: String,
    filename: String,
    badge: String,
    event_date: Option<String>,
    mtime_date: Option<String>,
    places: HashSet<String>,
}

pub struct HybridIndex {
    mode: HybridMode,
    b3: B3FulltextIndex,
    dense: DenseTextIndex,
    siglip: SiglipEncoder,
    photo_index: Index,
    photo_keys: Vec<String>,
    meta: HashMap<String, DocMeta>,
    calibration: Option<Calibration>,
    /// (year, month) used to resolve relative phrases such as "letzten Sommer".
    today: (i32, u32),
    metrics: HybridBuildMetrics,
}

impl HybridIndex {
    pub fn build_for_corpus(corpus_root: &Path, workspace_root: &Path, mode: HybridMode) -> Result<Self> {
        Self::build_for_roots(&[corpus_root.to_path_buf()], workspace_root, mode, None)
    }

    /// Builds over several roots. With `persist_dir`, every component is written there so
    /// [`HybridIndex::open`] can serve searches without re-indexing.
    pub fn build_for_roots(
        roots: &[PathBuf],
        workspace_root: &Path,
        mode: HybridMode,
        persist_dir: Option<&Path>,
    ) -> Result<Self> {
        let t0 = Instant::now();
        let mut outcomes = Vec::new();
        let mut blocked = 0;
        for root in roots {
            let canonical_root = std::fs::canonicalize(root)
                .with_context(|| format!("Failed to canonicalize {}", root.display()))?;
            let (o, b) = extract_corpus_docs(&canonical_root, workspace_root)?;
            outcomes.extend(o);
            blocked += b;
        }

        let mut meta = HashMap::new();
        let mut photo_paths: Vec<(String, String)> = Vec::new();
        for o in &outcomes {
            let FileProcessOutcome::Indexed(d) = o else { continue };
            if d.was_visual_photo || d.was_dual_doc_photo {
                photo_paths.push((d.content_blake3.clone(), d.abs_path.clone()));
            }
            meta.entry(d.content_blake3.clone()).or_insert_with(|| DocMeta {
                abs_path: d.abs_path.clone(),
                filename: d.filename.clone(),
                badge: d.badge.clone(),
                event_date: d.event_date.clone(),
                mtime_date: d.mtime_date.clone(),
                places: ascii_fold_lowercase(&d.place_tokens)
                    .split(|c: char| !c.is_alphanumeric())
                    .filter(|t| t.len() >= 4)
                    .map(str::to_string)
                    .collect(),
            });
        }
        let indexed_files = meta.len();

        let dense_cfg = DenseStageConfig::S3_SPLIT_CONTEXT;
        let embedder = TextEmbedder::load(workspace_root, dense_cfg.model, dense_cfg.dims)?;
        let dense = DenseTextIndex::build_from_outcomes(&outcomes, embedder, dense_cfg, Instant::now())?;
        let b3_dir = persist_dir.map(|d| d.join("b3"));
        let b3 = B3FulltextIndex::build_from_outcomes(outcomes, blocked, b3_dir.as_deref(), Instant::now())?;

        let mut siglip = SiglipEncoder::load(workspace_root, true)?;
        let photo_index = Index::new(&IndexOptions {
            dimensions: indexer_search::SIGLIP_DIMS,
            metric: MetricKind::Cos,
            quantization: ScalarKind::F16,
            ..Default::default()
        })?;
        photo_index.reserve(photo_paths.len().max(1))?;
        let tp = Instant::now();
        let mut seen = HashSet::new();
        let mut photo_keys = Vec::new();
        let n_photos = photo_paths.len();
        for (i, (b3hash, path)) in photo_paths.into_iter().enumerate() {
            if i % 250 == 0 {
                tracing::info!("photo embeddings: {i}/{n_photos}");
            }
            if !seen.insert(b3hash.clone()) {
                continue;
            }
            match siglip.embed_image(Path::new(&path)) {
                Ok(v) => {
                    photo_index.add(photo_keys.len() as u64, &v)?;
                    photo_keys.push(b3hash);
                }
                // Undecodable image (e.g. HEIC): keep it searchable via BM25 metadata only.
                Err(e) => tracing::warn!("siglip skipped {path}: {e:#}"),
            }
        }
        let photo_embed_secs = tp.elapsed().as_secs_f64().max(1e-6);
        siglip.drop_vision();

        let disk = b3.build_metrics().index_disk_bytes
            + dense.build_metrics().index_disk_bytes
            + photo_index.serialized_length() as u64;
        let metrics = HybridBuildMetrics {
            indexed_files,
            photos_embedded: photo_keys.len(),
            photo_embed_secs,
            photos_per_min: photo_keys.len() as f64 * 60.0 / photo_embed_secs,
            text_docs_per_min: dense.build_metrics().docs_per_min,
            index_disk_bytes: disk,
            kb_per_file: disk as f64 / 1024.0 / indexed_files.max(1) as f64,
            peak_ram_mib: current_memory_footprint_bytes().map(|b| b as f64 / 1048576.0),
            elapsed_secs: t0.elapsed().as_secs_f64(),
        };
        tracing::info!(?metrics, stage = mode.stage_id(), "hybrid index built");

        if let Some(dir) = persist_dir {
            dense.save(dir)?;
            photo_index.save(&dir.join("photos.usearch").to_string_lossy())?;
            let state = (mode, &photo_keys, &meta, &metrics);
            std::fs::write(dir.join("hybrid.json"), serde_json::to_vec(&state)?)?;
        }

        Ok(Self {
            mode,
            b3,
            dense,
            siglip,
            photo_index,
            photo_keys,
            meta,
            calibration: None,
            today: today_ym(),
            metrics,
        })
    }

    /// Opens an index written by `build_for_roots(.., Some(dir))` with the public-dev calibration.
    pub fn open(dir: &Path, workspace_root: &Path) -> Result<Self> {
        let (mode, photo_keys, meta, metrics): (HybridMode, Vec<String>, HashMap<String, DocMeta>, HybridBuildMetrics) =
            serde_json::from_slice(
                &std::fs::read(dir.join("hybrid.json"))
                    .with_context(|| format!("No search index in {} – run `indexer-pur build` first", dir.display()))?,
            )?;
        let b3 = B3FulltextIndex::open(&dir.join("b3"))?;
        let dense = DenseTextIndex::open(dir, workspace_root, DenseStageConfig::S3_SPLIT_CONTEXT)?;
        let siglip = SiglipEncoder::load(workspace_root, false)?;
        let photo_index = Index::new(&IndexOptions {
            dimensions: indexer_search::SIGLIP_DIMS,
            metric: MetricKind::Cos,
            quantization: ScalarKind::F16,
            ..Default::default()
        })?;
        if !photo_keys.is_empty() {
            photo_index.view(&dir.join("photos.usearch").to_string_lossy())?;
        }
        Ok(Self {
            mode,
            b3,
            dense,
            siglip,
            photo_index,
            photo_keys,
            meta,
            calibration: mode.needs_calibration().then(Calibration::public_default),
            today: today_ym(),
            metrics,
        })
    }

    pub fn stage_id(&self) -> &'static str {
        self.mode.stage_id()
    }

    pub fn build_metrics(&self) -> &HybridBuildMetrics {
        &self.metrics
    }

    pub fn calibration(&self) -> Option<&Calibration> {
        self.calibration.as_ref()
    }

    /// Fits per-channel Platt scaling. Callers must pass **dev-split** queries only, each with the
    /// set of relevant `content_blake3` (grade ≥ 1), so the frozen `test` split never leaks in.
    pub fn fit_calibration(&mut self, dev: &[(String, HashSet<String>)]) -> Result<&Calibration> {
        let mut cal = Calibration {
            fitted_on_queries: dev.len(),
            ..Default::default()
        };
        let mut data: HashMap<Channel, Vec<(f32, f32)>> = HashMap::new();
        for (q, relevant) in dev {
            for (ch, hits) in self.channels(q)? {
                for (hash, score) in hits {
                    let y = if relevant.contains(&hash) { 1.0 } else { 0.0 };
                    data.entry(ch).or_default().push((ch.feature(score), y));
                }
            }
        }
        for ch in CHANNELS {
            let xs = data.remove(&ch).unwrap_or_default();
            let pos = xs.iter().filter(|(_, y)| *y > 0.5).count();
            cal.samples.insert(ch, (xs.len(), pos));
            cal.params.insert(ch, fit_platt(&xs));
        }
        Ok(self.calibration.insert(cal))
    }

    fn channels(&self, query: &str) -> Result<Vec<(Channel, Vec<(String, f32)>)>> {
        let to_pairs =
            |hits: Vec<SearchResultHit>| hits.into_iter().map(|h| (h.content_blake3, h.score)).collect();
        let bm25 = to_pairs(self.b3.search(query, CHANNEL_DEPTH)?);
        let dense = to_pairs(self.dense.search(query, CHANNEL_DEPTH)?);
        let mut photo = Vec::new();
        if !self.photo_keys.is_empty() {
            let q = self.siglip.embed_text(query)?;
            let m = self.photo_index.search(&q, CHANNEL_DEPTH.min(self.photo_keys.len()))?;
            for (k, d) in m.keys.iter().zip(&m.distances) {
                photo.push((self.photo_keys[*k as usize].clone(), 1.0 - d));
            }
        }
        Ok(vec![(Channel::Bm25, bm25), (Channel::Dense, dense), (Channel::Photo, photo)])
    }

    pub fn search(&self, query: &str, top_k: usize) -> Result<Vec<SearchResultHit>> {
        let channels = self.channels(query)?;
        let mut fused: HashMap<String, f32> = HashMap::new();

        if self.mode == HybridMode::Rrf {
            for (_, hits) in &channels {
                for (rank, (h, _)) in hits.iter().enumerate() {
                    *fused.entry(h.clone()).or_default() += 1.0 / (RRF_K + rank as f32 + 1.0);
                }
            }
        } else {
            let cal = self
                .calibration
                .as_ref()
                .context("calibrated hybrid stage used before fit_calibration()")?;
            let modality = parse_modality(query);
            // noisy-OR: accumulate Π(1 - g·p) per doc, convert at the end.
            let mut miss: HashMap<String, f32> = HashMap::new();
            for (ch, hits) in &channels {
                let (a, b) = cal.params[ch];
                let g = ch.gate(modality);
                for (h, s) in hits {
                    let p = sigmoid(a * ch.feature(*s) + b);
                    *miss.entry(h.clone()).or_insert(1.0) *= 1.0 - g * p;
                }
            }
            let time = parse_time(query, self.today);
            let places = query_place_candidates(query);
            for (h, m) in miss {
                let p = (1.0 - m).clamp(1e-6, 1.0 - 1e-6);
                let mut logit = (p / (1.0 - p)).ln();
                if let Some(meta) = self.meta.get(&h) {
                    match self.mode {
                        HybridMode::PriorsMtime => {
                            logit += TIME_PRIOR_LOGIT * f32::from(time_agreement(&time, meta.mtime_date.as_deref()));
                        }
                        HybridMode::PriorsEvent => {
                            logit += TIME_PRIOR_LOGIT * f32::from(time_agreement(&time, meta.event_date.as_deref()));
                            if places.iter().any(|t| meta.places.contains(t)) {
                                logit += GEO_PRIOR_LOGIT;
                            }
                        }
                        _ => {}
                    }
                }
                fused.insert(h, logit);
            }
        }

        let mut ranked: Vec<(String, f32)> = fused.into_iter().collect();
        ranked.sort_by(|a, b| b.1.total_cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
        Ok(ranked
            .into_iter()
            .take(top_k)
            .filter_map(|(h, score)| {
                let m = self.meta.get(&h)?;
                Some(SearchResultHit {
                    abs_path: m.abs_path.clone().into(),
                    content_blake3: h,
                    filename: m.filename.clone(),
                    score,
                    badge: m.badge.clone(),
                })
            })
            .collect())
    }
}

fn today_ym() -> (i32, u32) {
    let now = indexer_search::priors::unix_secs_to_ymd(
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_secs() as i64),
    );
    (now[0..4].parse().unwrap_or(2026), now[5..7].parse().unwrap_or(1))
}

fn sigmoid(x: f32) -> f32 {
    1.0 / (1.0 + (-x).exp())
}

/// 1-D logistic regression (Newton–Raphson with a tiny ridge term). Falls back to identity-ish
/// params when the channel saw no positives.
fn fit_platt(xs: &[(f32, f32)]) -> (f32, f32) {
    if xs.is_empty() || !xs.iter().any(|(_, y)| *y > 0.5) {
        return (1.0, -4.0);
    }
    let (mut a, mut b) = (0.0f64, 0.0f64);
    for _ in 0..100 {
        let (mut ga, mut gb, mut haa, mut hab, mut hbb) = (0.0, 0.0, 1e-3, 0.0, 1e-3);
        for &(x, y) in xs {
            let (x, y) = (f64::from(x), f64::from(y));
            let p = 1.0 / (1.0 + (-(a * x + b)).exp());
            let w = (p * (1.0 - p)).max(1e-9);
            ga += (p - y) * x;
            gb += p - y;
            haa += w * x * x;
            hab += w * x;
            hbb += w;
        }
        ga += 1e-3 * a;
        let det = haa * hbb - hab * hab;
        if det.abs() < 1e-12 {
            break;
        }
        let da = (hbb * ga - hab * gb) / det;
        let db = (haa * gb - hab * ga) / det;
        a -= da;
        b -= db;
        if da.abs() + db.abs() < 1e-6 {
            break;
        }
    }
    (a as f32, b as f32)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn platt_learns_monotone_mapping_and_survives_no_positives() {
        let xs: Vec<(f32, f32)> = (0..200)
            .map(|i| {
                let x = i as f32 / 200.0;
                (x, if x > 0.8 { 1.0 } else { 0.0 })
            })
            .collect();
        let (a, b) = fit_platt(&xs);
        assert!(a > 0.0);
        assert!(sigmoid(a * 0.95 + b) > 0.5 && sigmoid(a * 0.2 + b) < 0.05);
        assert_eq!(fit_platt(&[(0.3, 0.0)]), (1.0, -4.0));
    }

    /// Persist → reopen must give identical rankings (skipped if `setup` has not run).
    #[test]
    fn persisted_index_reopens_with_identical_ranking() {
        let ws = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
        if !ws.join("models/qwen3-embedding/Qwen3-Embedding-0.6B-Q8_0.gguf").is_file() {
            eprintln!("skipping: models not downloaded");
            return;
        }
        let corpus = tempfile::tempdir().unwrap();
        std::fs::write(corpus.path().join("miete.txt"), "Mietvertrag Wohnung Lissabon, Kaution 1200 Euro").unwrap();
        std::fs::write(corpus.path().join("rezept.txt"), "Apfelkuchen mit Zimt und Streuseln backen").unwrap();
        let store = tempfile::tempdir().unwrap();

        let built = HybridIndex::build_for_roots(
            &[corpus.path().to_path_buf()],
            &ws,
            HybridMode::PriorsEvent,
            Some(store.path()),
        )
        .unwrap();
        let mut built = built;
        built.calibration = Some(Calibration::public_default());
        let reopened = HybridIndex::open(store.path(), &ws).unwrap();

        let names = |idx: &HybridIndex| -> Vec<String> {
            idx.search("lease contract Lisbon flat", 2).unwrap().into_iter().map(|h| h.filename).collect()
        };
        assert_eq!(names(&built), names(&reopened));
        assert_eq!(names(&reopened)[0], "miete.txt");
    }

    #[test]
    fn modality_gate_damps_photos_for_document_queries() {
        assert!(Channel::Photo.gate(QueryModality::Document) < Channel::Photo.gate(QueryModality::Photo));
        assert_eq!(Channel::Bm25.gate(QueryModality::Document), 1.0);
    }
}
