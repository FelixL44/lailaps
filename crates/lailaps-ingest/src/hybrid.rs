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
//! - `S5-priors`      `S4-calibrated` + time prior on content/EXIF date + offline-geo prior +
//!                    newest first among versions of one document (FEL-256) + file type prior,
//!                    keyword hits weighted by the share of the query they cover (FEL-257),
//!                    a number or code found exactly as typed is strong evidence (FEL-259)
//! - `S6-rerank-kN`   `S5-priors` + `Qwen3-Reranker-0.6B` over the top-N fused candidates; its
//!                    calibrated probability replaces the dense bi-encoder evidence of those
//!                    candidates (BM25 lexical evidence, photo evidence and priors are kept)
//! - `S6-routed-kN`   `S6-rerank-kN` behind a confidence router: if the first-stage top-1 leads
//!                    by ≥ τ logits, the reranker is skipped (τ fitted on `dev`)

use std::cell::OnceCell;
use std::collections::{hash_map, BTreeMap, HashMap, HashSet};
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};
use std::time::Instant;

use anyhow::{Context, Result};
use lailaps_core::IndexKey;
use lailaps_os::{current_memory_footprint_bytes, is_network_path};
use lailaps_search::priors::{
    parse_file_type, parse_modality, parse_time, query_place_candidates, time_agreement, without_year, FileType,
    QueryModality, TimeHint,
};
use lailaps_search::{ascii_fold_lowercase, clean_query_tokens, EmbeddingModelKind, SearchResultHit, SiglipText, SiglipVision, TextEmbedder};
use serde::{Deserialize, Serialize};
use usearch::{Index, IndexOptions, MetricKind, ScalarKind};

use crate::bm25f_fulltext::{
    extract_corpus_docs, read_gently, B3FulltextIndex, ExtractedB3Doc, Extraction, FileProcessOutcome, KnownFile, EXTRACTION_VERSION,
};
use crate::dense_text::{
    get_or_load, scope_keys, search_in_scope, usearch_bytes, DenseStageConfig, DenseTextIndex, KnownVectors,
};

const CHANNEL_DEPTH: usize = 50;
/// Nearest photos looked at before text photos are set aside. shortcut: beyond ~3000 screenshots
/// that all beat the real photos for a query, photos go missing; split the index then.
const PHOTO_SCAN: usize = 3000;
/// Image evidence of a photo that is mostly text (chat screenshot, receipt). SigLIP pulls short
/// German queries towards any German text, and these files are found by that text anyway (FEL-237).
const TEXT_PHOTO_WEIGHT: f32 = 0.2;
/// The same if the query asks for a picture ("Screenshot …"): then it may well be one of them (FEL-257).
const TEXT_PHOTO_WEIGHT_ASKED: f32 = 0.5;
const RRF_K: f32 = 60.0;
/// Log-odds bonus/penalty of the `S5` priors (fixed, not tuned on dev).
const TIME_PRIOR_LOGIT: f32 = 1.2;
const GEO_PRIOR_LOGIT: f32 = 1.0;
const FILE_TYPE_PRIOR_LOGIT: f32 = 1.2;
/// Keyword evidence of a file that holds a number or code of the query exactly as typed, at least.
/// One hit in a text reads as p ≈ 0 in the calibration, so similar files came first (FEL-259).
const CODE_P: f32 = 0.9;
/// Body words stored per file for the cross-encoder (it reads ≤ `RERANK_MAX_DOC_TOKENS` anyway).
const RERANK_TEXT_WORDS: usize = 300;
/// Words in a hit's snippet (one UI line plus the preview column).
const SNIPPET_WORDS: usize = 24;
/// Two texts are versions of one document from this share of common 4-word sequences on (FEL-256) …
const VERSION_SIMILARITY: f32 = 0.9;
/// … if the shorter one has at least this many of them: short texts are alike by chance.
const VERSION_MIN_SHINGLES: usize = 20;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum HybridMode {
    Rrf,
    Calibrated,
    PriorsMtime,
    PriorsEvent,
    /// `S5-priors` + cross-encoder over the top `depth` candidates (5, 10 or 20).
    Rerank { depth: usize, routed: bool },
    /// `S7` ceiling: `S5-priors` with the Qwen3-Embedding-4B dense channel (eval only).
    Ceiling4b,
}

impl HybridMode {
    pub fn stage_id(self) -> &'static str {
        match self {
            Self::Rrf => "S4-hybrid-rrf",
            Self::Calibrated => "S4-hybrid-calibrated",
            Self::PriorsMtime => "S5-priors-mtime",
            Self::PriorsEvent => "S5-priors-event-geo",
            Self::Rerank { depth: 5, routed: false } => "S6-rerank-k5",
            Self::Rerank { depth: 10, routed: false } => "S6-rerank-k10",
            Self::Rerank { routed: false, .. } => "S6-rerank-k20",
            Self::Rerank { depth: 5, routed: true } => "S6-routed-k5",
            Self::Rerank { depth: 10, routed: true } => "S6-routed-k10",
            Self::Rerank { routed: true, .. } => "S6-routed-k20",
            Self::Ceiling4b => "S7-hybrid-4b",
        }
    }

    /// The full `S5` system; earlier stages keep their one-variable definition.
    fn is_s5(self) -> bool {
        matches!(self, Self::PriorsEvent | Self::Rerank { .. } | Self::Ceiling4b)
    }

    pub fn needs_calibration(self) -> bool {
        !matches!(self, Self::Rrf)
    }

    fn dense_config(self) -> DenseStageConfig {
        match self {
            Self::Ceiling4b => DenseStageConfig::S7_QWEN3_4B,
            _ => DenseStageConfig::S3_SPLIT_CONTEXT,
        }
    }
}

/// One part of the hybrid system that the leave-one-out ablation switches off (eval only, FEL-204).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Component {
    Bm25,
    Dense,
    Photo,
    /// Rank fusion instead of Platt probabilities; modality gate and priors stay.
    Calibration,
    ModalityGate,
    TimePrior,
    /// Only the prior bonus. Place names stay in the BM25F `geo_provenance` field.
    GeoPrior,
    /// Newest first among versions of one document (FEL-256).
    Versions,
    /// Bonus for files of the type the query names ("Excel", "slides"; FEL-257).
    FileTypePrior,
    /// Keyword evidence weighted by the share of the query it covers (FEL-257).
    Coverage,
}

impl Component {
    pub const ALL: [Self; 10] = [
        Self::Bm25,
        Self::Dense,
        Self::Photo,
        Self::Calibration,
        Self::ModalityGate,
        Self::TimePrior,
        Self::GeoPrior,
        Self::Versions,
        Self::FileTypePrior,
        Self::Coverage,
    ];

    pub fn stage_id(self) -> &'static str {
        match self {
            Self::Bm25 => "S5-no-bm25",
            Self::Dense => "S5-no-dense",
            Self::Photo => "S5-no-photo",
            Self::Calibration => "S5-no-calibration",
            Self::ModalityGate => "S5-no-modality-gate",
            Self::TimePrior => "S5-no-time-prior",
            Self::GeoPrior => "S5-no-geo-prior",
            Self::Versions => "S5-no-versions",
            Self::FileTypePrior => "S5-no-file-type-prior",
            Self::Coverage => "S5-no-coverage",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Channel {
    Bm25,
    Dense,
    Photo,
    /// Cross-encoder yes/no log-odds (`S6` only; fitted after the three first-stage channels).
    Rerank,
}

const CHANNELS: [Channel; 3] = [Channel::Bm25, Channel::Dense, Channel::Photo];

impl Channel {
    /// Feature fed to the Platt sigmoid: BM25 is unbounded, cosines are already in [-1, 1].
    fn feature(self, score: f32) -> f32 {
        match self {
            Self::Bm25 => score.max(0.0).ln_1p(),
            Self::Dense | Self::Photo | Self::Rerank => score,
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
    /// `S6-routed`: skip the reranker when first-stage top-1 leads top-2 by at least this logit gap.
    #[serde(default)]
    pub router_margin: Option<f32>,
}

impl Calibration {
    /// Platt parameters fitted on the public `dev` split (`rehearsal-dev/dev_s6-routed-k5.calibration.json`).
    /// Refitting them on the 37 personal `dev` queries ranked no better there (FEL-257), so one set
    /// serves every corpus. shortcut: BM25 scores scale with corpus size; check again on a library
    /// far beyond the measured 7,885 files.
    pub fn public_default() -> Self {
        Self {
            params: HashMap::from([
                (Channel::Bm25, (6.136_317_7, -25.004_063)),
                (Channel::Dense, (33.883144, -19.633085)),
                (Channel::Photo, (56.135_433, -9.835_616)),
                (Channel::Rerank, (0.450_661_06, -0.112_313_13)),
            ]),
            fitted_on_queries: 30,
            samples: HashMap::new(),
            router_margin: Some(0.056_123_257),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HybridBuildMetrics {
    pub indexed_files: usize,
    pub photos_embedded: usize,
    #[serde(default)]
    pub ocr_failures: usize,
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
    /// Identity header + body start for the `S6` cross-encoder (empty in pre-FEL-202 indexes).
    #[serde(default)]
    rerank_text: String,
    /// Further paths with byte-identical content (a scope may contain only one of the copies).
    #[serde(default)]
    dup_paths: Vec<String>,
}

impl DocMeta {
    fn paths(&self) -> impl Iterator<Item = &String> {
        std::iter::once(&self.abs_path).chain(&self.dup_paths)
    }
}

/// Per-query switches of the live daemon: the removable prior chips of the UI.
#[derive(Debug, Clone, Copy)]
pub struct SearchOpts {
    pub modality_prior: bool,
    pub time_prior: bool,
}

impl Default for SearchOpts {
    fn default() -> Self {
        Self { modality_prior: true, time_prior: true }
    }
}

/// A ranked hit plus the evidence that put it there (the UI's "Gefunden über" chips).
#[derive(Debug, Clone)]
pub struct DetailedHit {
    pub hit: SearchResultHit,
    /// Content/EXIF event date, else file mtime (`YYYY-MM-DD`).
    pub date: Option<String>,
    pub keyword: bool,
    pub semantic: bool,
    pub photo: bool,
    pub time_match: bool,
    /// Query token that matched one of the file's offline-geo places.
    pub place: Option<String>,
    /// Body words around the first query word (`None` for files without text, e.g. photos).
    pub snippet: Option<String>,
}

pub struct HybridIndex {
    mode: HybridMode,
    b3: B3FulltextIndex,
    dense: DenseTextIndex,
    workspace_root: PathBuf,
    /// Loaded on first use, like the text embedder.
    siglip: OnceCell<SiglipText>,
    reranker: Option<TextEmbedder>,
    photo_index: Index,
    photo_keys: Vec<String>,
    photo_key_of: HashMap<String, u64>,
    meta: HashMap<String, DocMeta>,
    folders: Folders,
    calibration: Option<Calibration>,
    without: Option<Component>,
    /// (year, month) used to resolve relative phrases such as "letzten Sommer".
    today: (i32, u32),
    metrics: HybridBuildMetrics,
}

impl HybridIndex {
    pub fn build_for_corpus(corpus_root: &Path, workspace_root: &Path, mode: HybridMode) -> Result<Self> {
        Self::build_for_roots(&[corpus_root.to_path_buf()], workspace_root, mode, None)
    }

    /// Builds over several roots. With `persist`, every component is written into that folder,
    /// sealed with the index key (FEL-226), so [`HybridIndex::open`] can serve searches without
    /// re-indexing.
    pub fn build_for_roots(
        roots: &[PathBuf],
        workspace_root: &Path,
        mode: HybridMode,
        persist: Option<(&Path, &IndexKey)>,
    ) -> Result<Self> {
        Ok(Self::build(roots, workspace_root, mode, persist, None)?.expect("a full build always yields an index"))
    }

    /// Like [`Self::build_for_roots`] into `new_dir`, but takes text and vectors of unchanged files
    /// from the index in `old_dir` (FEL-240). `None`: nothing changed, `new_dir` was not written.
    /// An old index that cannot be reused (missing, other key or version) means a full build.
    pub fn update(
        old_dir: &Path,
        roots: &[PathBuf],
        workspace_root: &Path,
        mode: HybridMode,
        (new_dir, key): (&Path, &IndexKey),
    ) -> Result<Option<Self>> {
        let known = Known::load(old_dir, workspace_root, mode, key)
            .inspect_err(|e| tracing::info!("full build, nothing to reuse: {e:#}"))
            .ok();
        Self::build(roots, workspace_root, mode, Some((new_dir, key)), known)
    }

    fn build(
        roots: &[PathBuf],
        workspace_root: &Path,
        mode: HybridMode,
        persist: Option<(&Path, &IndexKey)>,
        known: Option<Known>,
    ) -> Result<Option<Self>> {
        let t0 = Instant::now();
        let no_files = HashMap::new();
        let known_files = known.as_ref().map_or(&no_files, |k| &k.files);
        let mut x = Extraction::default();
        let mut canonical_roots = Vec::new();
        for root in roots {
            let canonical_root = match std::fs::canonicalize(root) {
                Ok(r) => r,
                // An unplugged or unreachable drive: its files stay in the index as they were.
                Err(_) if known.as_ref().is_some_and(|k| k.roots.contains(root)) => {
                    for (path, f) in known_files.iter().filter(|(p, _)| Path::new(p).starts_with(root)) {
                        x.stamps.push((path.clone(), f.mtime_ns, f.size));
                        x.outcomes.push(f.doc.clone().map_or(FileProcessOutcome::BlockedSecret, FileProcessOutcome::Indexed));
                        x.reused += 1;
                    }
                    canonical_roots.push(root.clone());
                    continue;
                }
                Err(e) => return Err(e).with_context(|| format!("Failed to canonicalize {}", root.display())),
            };
            let one = extract_corpus_docs(&canonical_root, workspace_root, known_files)?;
            x.outcomes.extend(one.outcomes);
            x.stamps.extend(one.stamps);
            x.blocked += one.blocked;
            x.reused += one.reused;
            canonical_roots.push(canonical_root);
        }
        let Extraction { outcomes, stamps, blocked, reused } = x;
        // Files without an entry (ignored, cloud-only) are looked at every time and do not count.
        let readable = outcomes
            .iter()
            .filter(|o| matches!(o, FileProcessOutcome::Indexed(_) | FileProcessOutcome::BlockedSecret))
            .count();
        tracing::info!(files = readable, unchanged = reused, "files read");
        if known.as_ref().is_some_and(|k| k.roots == canonical_roots && reused == readable && reused == k.files.len()) {
            return Ok(None);
        }
        if let Some((dir, key)) = persist {
            let files: HashMap<&String, KnownFile> = stamps
                .iter()
                .zip(&outcomes)
                .filter_map(|((path, mtime_ns, size), o)| {
                    let doc = match o {
                        FileProcessOutcome::Indexed(d) => Some(d.clone()),
                        FileProcessOutcome::BlockedSecret => None,
                        _ => return None,
                    };
                    Some((path, KnownFile { mtime_ns: *mtime_ns, size: *size, doc }))
                })
                .collect();
            key.write_file(&dir.join(FILES_FILE), &serde_json::to_vec(&(EXTRACTION_VERSION, files))?)?;
        }

        let mut meta = HashMap::new();
        let mut photo_paths: Vec<(String, String)> = Vec::new();
        for o in &outcomes {
            let FileProcessOutcome::Indexed(d) = o else { continue };
            if d.was_visual_photo || d.was_dual_doc_photo {
                photo_paths.push((d.content_blake3.clone(), d.abs_path.clone()));
            }
            match meta.entry(d.content_blake3.clone()) {
                hash_map::Entry::Occupied(mut e) => {
                    let m: &mut DocMeta = e.get_mut();
                    if !m.paths().any(|p| *p == d.abs_path) {
                        m.dup_paths.push(d.abs_path.clone());
                    }
                }
                hash_map::Entry::Vacant(e) => {
                    e.insert(DocMeta {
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
                        rerank_text: rerank_text(d),
                        dup_paths: Vec::new(),
                    });
                }
            }
        }
        let indexed_files = meta.len();

        let dense_cfg = mode.dense_config();
        let known_text = known.as_ref().map(|k| &k.text);
        let mut dense = DenseTextIndex::build_from_outcomes(&outcomes, workspace_root, dense_cfg, known_text, Instant::now())?;
        dense.unload_model(); // ~800 MB that the photos would otherwise come on top of (FEL-241)
        let b3_file = persist.map(|(d, k)| (d.join(B3_FILE), k));
        let b3_persist = b3_file.as_ref().map(|(f, k)| (f.as_path(), *k));
        let b3 = B3FulltextIndex::build_from_outcomes(outcomes, blocked, b3_persist, Instant::now())?;

        let vision = OnceCell::new();
        let photo_index = Index::new(&IndexOptions {
            dimensions: lailaps_search::SIGLIP_DIMS,
            metric: MetricKind::Cos,
            quantization: ScalarKind::F16,
            ..Default::default()
        })?;
        photo_index.reserve(photo_paths.len().max(1))?;
        let tp = Instant::now();
        let mut seen = HashSet::new();
        let mut photo_keys = Vec::new();
        let mut unread = HashSet::new();
        let n_photos = photo_paths.len();
        for (i, (b3hash, path)) in photo_paths.into_iter().enumerate() {
            if i % 250 == 0 {
                tracing::info!("photo embeddings: {i}/{n_photos}");
            }
            if !seen.insert(b3hash.clone()) {
                continue;
            }
            if let Some(k) = &known {
                if let Some(v) = k.photos.get(&b3hash) {
                    photo_index.add(photo_keys.len() as u64, &v[0])?;
                    photo_keys.push(b3hash);
                    continue;
                }
                if k.undecodable.contains(&b3hash) {
                    continue;
                }
            }
            let encoder = get_or_load(&vision, || SiglipVision::load(workspace_root))?;
            // Often long after the first read, so the file comes over the line again.
            match read_gently(is_network_path(Path::new(&path)), || encoder.embed_image(Path::new(&path))) {
                Ok(v) => {
                    photo_index.add(photo_keys.len() as u64, &v)?;
                    photo_keys.push(b3hash);
                }
                // The drive is gone: a copy elsewhere may do, else the next update tries again.
                Err(_) if std::fs::File::open(&path).is_err() => {
                    seen.remove(&b3hash);
                    unread.insert(b3hash);
                }
                // Undecodable image (e.g. HEIC on Windows without the Store codec): it stays searchable
                // via BM25 metadata. No path in the log, file names are private.
                Err(e) => tracing::warn!("photo without image vector: {e:#}"),
            }
        }
        let photo_embed_secs = tp.elapsed().as_secs_f64().max(1e-6);
        drop(vision);

        let disk = b3.build_metrics().index_disk_bytes
            + dense.build_metrics().index_disk_bytes
            + photo_index.serialized_length() as u64;
        let metrics = HybridBuildMetrics {
            indexed_files,
            photos_embedded: photo_keys.len(),
            ocr_failures: b3.build_metrics().ocr_failures,
            photo_embed_secs,
            photos_per_min: photo_keys.len() as f64 * 60.0 / photo_embed_secs,
            text_docs_per_min: dense.build_metrics().docs_per_min,
            index_disk_bytes: disk,
            kb_per_file: disk as f64 / 1024.0 / indexed_files.max(1) as f64,
            peak_ram_mib: current_memory_footprint_bytes().map(|b| b as f64 / 1048576.0),
            elapsed_secs: t0.elapsed().as_secs_f64(),
        };
        tracing::info!(?metrics, stage = mode.stage_id(), "hybrid index built");

        if let Some((dir, key)) = persist {
            dense.save(dir, key)?;
            key.write_file(&dir.join("photos.usearch"), &usearch_bytes(&photo_index)?)?;
            let state = (mode, &photo_keys, &meta, &metrics);
            key.write_file(&dir.join("hybrid.json"), &serde_json::to_vec(&state)?)?;
            key.write_file(&dir.join(ROOTS_FILE), &serde_json::to_vec(&canonical_roots)?)?;
            unread.retain(|hash| !seen.contains(hash));
            if !unread.is_empty() {
                let file = dir.join(FILES_FILE);
                let (version, mut files): (u32, HashMap<String, KnownFile>) = serde_json::from_slice(&key.read_file(&file)?)?;
                for f in files.values_mut().filter(|f| f.doc.as_ref().is_some_and(|d| unread.contains(&d.content_blake3))) {
                    f.mtime_ns = 0; // "unknown": read again, but kept while the drive is away
                }
                key.write_file(&file, &serde_json::to_vec(&(version, files))?)?;
            }
        }

        Ok(Some(Self {
            mode,
            b3,
            dense,
            workspace_root: workspace_root.to_path_buf(),
            siglip: OnceCell::new(),
            reranker: load_reranker(mode, workspace_root)?,
            photo_index,
            photo_key_of: key_map(&photo_keys),
            photo_keys,
            folders: Folders::build(&meta, &canonical_roots),
            meta,
            calibration: None,
            without: None,
            today: today_ym(),
            metrics,
        }))
    }

    /// Opens an index written by `build_for_roots(.., Some((dir, key)))` with the public-dev
    /// calibration. Everything is decrypted into RAM; nothing plaintext is written.
    pub fn open(dir: &Path, workspace_root: &Path, key: &IndexKey) -> Result<Self> {
        let idx = Self::read(dir, workspace_root, key)?;
        idx.dense.embedder()?;
        idx.siglip()?;
        Ok(idx)
    }

    /// Replaces the data with a newer index in `dir` and keeps the loaded models, so the daemon
    /// picks up an update without its warm-up. On an error the old data stays in use.
    pub fn reload(&mut self, dir: &Path, key: &IndexKey) -> Result<()> {
        let mut new = Self::read(dir, &self.workspace_root, key)?;
        anyhow::ensure!(new.dense.stage_id() == self.dense.stage_id(), "index was built with another text model");
        new.dense.adopt_embedder(&mut self.dense);
        new.siglip = std::mem::take(&mut self.siglip);
        *self = new;
        Ok(())
    }

    /// The folders an index was built over.
    pub fn read_roots(dir: &Path, key: &IndexKey) -> Result<Vec<PathBuf>> {
        Ok(serde_json::from_slice(&key.read_file(&dir.join(ROOTS_FILE))?)?)
    }

    /// Metrics of the build that wrote `dir`, without loading the index.
    pub fn read_metrics(dir: &Path, key: &IndexKey) -> Result<HybridBuildMetrics> {
        type Skip = serde::de::IgnoredAny;
        let (_, _, _, metrics): (Skip, Skip, Skip, HybridBuildMetrics) =
            serde_json::from_slice(&key.read_file(&dir.join("hybrid.json"))?)?;
        Ok(metrics)
    }

    fn siglip(&self) -> Result<&SiglipText> {
        get_or_load(&self.siglip, || SiglipText::load(&self.workspace_root))
    }

    fn read(dir: &Path, workspace_root: &Path, key: &IndexKey) -> Result<Self> {
        // A pre-FEL-226 index (plaintext `b3/` folder) is useless without a rebuild and leaks paths
        // and text, so it goes now rather than at the next `build`.
        if dir.join("b3").is_dir() {
            std::fs::remove_dir_all(dir)?;
            anyhow::bail!("Unencrypted search index from before FEL-226 deleted – run `lailaps build` again");
        }
        anyhow::ensure!(
            dir.join("hybrid.json").is_file(),
            "No search index in {} – run `lailaps build` first",
            dir.display()
        );
        let (mode, photo_keys, meta, metrics): (HybridMode, Vec<String>, HashMap<String, DocMeta>, HybridBuildMetrics) =
            serde_json::from_slice(&key.read_file(&dir.join("hybrid.json"))?)?;
        let b3 = B3FulltextIndex::open(&dir.join(B3_FILE), key)?;
        let dense = DenseTextIndex::open(dir, workspace_root, mode.dense_config(), key)?;
        let photo_index = Index::new(&IndexOptions {
            dimensions: lailaps_search::SIGLIP_DIMS,
            metric: MetricKind::Cos,
            quantization: ScalarKind::F16,
            ..Default::default()
        })?;
        if !photo_keys.is_empty() {
            photo_index.load_from_buffer(&key.read_file(&dir.join("photos.usearch"))?)?;
        }
        let roots = Self::read_roots(dir, key)?;
        Ok(Self {
            mode,
            b3,
            dense,
            workspace_root: workspace_root.to_path_buf(),
            siglip: OnceCell::new(),
            reranker: load_reranker(mode, workspace_root)?,
            photo_index,
            photo_key_of: key_map(&photo_keys),
            photo_keys,
            folders: Folders::build(&meta, &roots),
            meta,
            calibration: mode.needs_calibration().then(Calibration::public_default),
            without: None,
            today: today_ym(),
            metrics,
        })
    }

    pub fn stage_id(&self) -> &'static str {
        self.without.map_or(self.mode.stage_id(), Component::stage_id)
    }

    /// Eval only: searches without this component until called again. The calibration stays valid,
    /// because every channel is fitted on its own.
    pub fn leave_out(&mut self, component: Option<Component>) {
        self.without = component;
    }

    fn uses(&self, c: Component) -> bool {
        self.without != Some(c)
    }

    /// Switches an opened index to `S6` top-`depth` reranking with the public-dev calibration.
    pub fn enable_rerank(&mut self, workspace_root: &Path, depth: usize, routed: bool) -> Result<()> {
        anyhow::ensure!(
            self.meta.values().any(|m| !m.rerank_text.is_empty()),
            "Index was built before the reranker existed – run `lailaps build` again"
        );
        self.mode = HybridMode::Rerank { depth, routed };
        self.reranker = load_reranker(self.mode, workspace_root)?;
        self.calibration.get_or_insert_with(Calibration::public_default);
        Ok(())
    }

    pub fn build_metrics(&self) -> &HybridBuildMetrics {
        &self.metrics
    }

    pub fn calibration(&self) -> Option<&Calibration> {
        self.calibration.as_ref()
    }

    /// The calibration `open` uses, for evaluating the product as shipped.
    pub fn use_shipped_calibration(&mut self) {
        self.calibration = Some(Calibration::public_default());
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
            for (ch, hits) in self.channels(q, SearchOpts::default(), None)?.0 {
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
        if let HybridMode::Rerank { depth, routed } = self.mode {
            // Second pass: rerank the calibrated first-stage top-`depth`, exactly as at search time.
            self.calibration = Some(cal.clone());
            let mut xs = Vec::new();
            for (q, relevant) in dev {
                let (ranked, _) = self.first_stage(q, SearchOpts::default(), None)?;
                let top: Vec<&String> = ranked.iter().take(depth).map(|(h, _)| h).collect();
                for (h, r) in top.iter().zip(self.rerank(q, &top)?) {
                    xs.push((r, if relevant.contains(*h) { 1.0 } else { 0.0 }));
                }
            }
            let pos = xs.iter().filter(|(_, y)| *y > 0.5).count();
            cal.samples.insert(Channel::Rerank, (xs.len(), pos));
            cal.params.insert(Channel::Rerank, fit_platt(&xs));
            self.calibration = Some(cal.clone());
            if routed {
                // Third pass: per dev query (margin, first stage right?, reranked right?).
                let mut rows = Vec::new();
                for (q, relevant) in dev {
                    let (mut ranked, parts) = self.first_stage(q, SearchOpts::default(), None)?;
                    let m = top_margin(&ranked);
                    let first_ok = ranked.first().is_some_and(|(h, _)| relevant.contains(h));
                    self.apply_rerank(q, &mut ranked, &parts, depth, SearchOpts::default())?;
                    let rerank_ok = ranked.first().is_some_and(|(h, _)| relevant.contains(h));
                    rows.push((m, first_ok, rerank_ok));
                }
                cal.router_margin = fit_router(&rows);
            }
        }
        Ok(self.calibration.insert(cal))
    }

    fn rerank(&self, query: &str, hashes: &[&String]) -> Result<Vec<f32>> {
        let r = self.reranker.as_ref().context("reranker not loaded")?;
        let docs: Vec<&str> = hashes
            .iter()
            .map(|h| self.meta.get(*h).map_or("", |m| m.rerank_text.as_str()))
            .collect();
        r.rerank_logits(query, &docs)
    }

    /// The three first-stage channels; with a `scope`, each one filters while it searches (no
    /// over-fetch + post-filter), so a small folder still fills its `CHANNEL_DEPTH`. Also returns
    /// which share of the query each BM25 hit covers.
    #[allow(clippy::type_complexity)]
    fn channels(
        &self,
        query: &str,
        opts: SearchOpts,
        scope: Option<&Scope>,
    ) -> Result<(Vec<(Channel, Vec<(String, f32)>)>, HashMap<String, f32>)> {
        let query = &if self.mode.is_s5() {
            self.b3.with_similar_words(query, |typed, word| self.siglip()?.looks_misspelled(typed, word))?
        } else {
            query.to_string()
        };
        let words = if self.mode.is_s5() { without_year(query, &self.time_hint(query, opts)) } else { query.to_string() };
        let words = words.as_str();
        let to_pairs =
            |hits: Vec<SearchResultHit>| hits.into_iter().map(|h| (h.content_blake3, h.score)).collect();
        let allowed = scope.map(|s| &s.allowed);
        let small = allowed
            .and_then(|a| scope_keys(a.iter().filter_map(|h| self.photo_key_of.get(h)).map(|&k| k..k + 1)));
        let search_photos = self.uses(Component::Photo) && !self.photo_keys.is_empty() && !small.as_ref().is_some_and(Vec::is_empty);
        let siglip = if search_photos { Some(self.siglip()?) } else { None };
        // SigLIP (ONNX, CPU) runs beside the Qwen3 query embedding (llama.cpp, GPU on macOS), which
        // cannot leave this thread.
        let (bm25, dense, photo_query) = std::thread::scope(|s| -> Result<_> {
            let photo_query = siglip.map(|e| s.spawn(move || e.embed_text(words)));
            let bm25 = if self.uses(Component::Bm25) {
                let covering = if self.mode.is_s5() && self.uses(Component::Coverage) { words } else { "" };
                self.b3.search_covering(query, covering, CHANNEL_DEPTH, scope.map_or(&[], |s| &s.folders[..]))?
            } else {
                Vec::new()
            };
            let dense = if self.uses(Component::Dense) {
                to_pairs(self.dense.search_in(query, CHANNEL_DEPTH, allowed)?)
            } else {
                Vec::new()
            };
            let photo_query = photo_query.map(|t| t.join().expect("SigLIP thread panicked")).transpose()?;
            Ok((bm25, dense, photo_query))
        })?;
        let mut coverage: HashMap<String, f32> = HashMap::new();
        for (h, share) in &bm25 {
            // Identical copies can differ in name and folder: the best one counts.
            let best = coverage.entry(h.content_blake3.clone()).or_default();
            *best = best.max(*share);
        }
        let bm25 = to_pairs(bm25.into_iter().map(|(h, _)| h).collect());
        let mut photo = Vec::new();
        if let Some(q) = photo_query {
            let in_scope = |key: u64| allowed.is_none_or(|a| a.contains(&self.photo_keys[key as usize]));
            let sims = search_in_scope(&self.photo_index, &q, PHOTO_SCAN, small.as_deref(), in_scope)?;
            let (text, plain): (Vec<_>, Vec<_>) = sims
                .into_iter()
                .map(|(key, s)| (self.photo_keys[key as usize].clone(), s))
                .partition(|(h, _)| self.has_text(h));
            // Text photos get their own places, so they cannot push photos out of the channel.
            photo = plain.into_iter().take(CHANNEL_DEPTH).chain(text.into_iter().take(CHANNEL_DEPTH)).collect();
        }
        Ok((vec![(Channel::Bm25, bm25), (Channel::Dense, dense), (Channel::Photo, photo)], coverage))
    }

    fn has_text(&self, hash: &str) -> bool {
        self.meta.get(hash).is_some_and(|m| !body_of(&m.rerank_text).trim().is_empty())
    }

    /// Indexed folders whose last path segments match `prefix` (`Fotos/20` → `…/Fotos/2019`;
    /// case and accents ignored), with their file count including subfolders. An empty prefix
    /// lists the shallowest folders (the index roots first).
    pub fn list_folders(&self, prefix: &str, limit: usize) -> Vec<(String, u64)> {
        self.folders.list(prefix, limit)
    }

    /// What the query parser reads from `query` (shown as prior chips).
    pub fn query_priors(&self, query: &str) -> (QueryModality, Option<FileType>, TimeHint) {
        (parse_modality(query), parse_file_type(query), parse_time(query, self.today))
    }

    fn file_type(&self, query: &str, opts: SearchOpts) -> Option<FileType> {
        if opts.modality_prior && self.uses(Component::FileTypePrior) { parse_file_type(query) } else { None }
    }

    fn modality(&self, query: &str, opts: SearchOpts) -> QueryModality {
        if opts.modality_prior && self.uses(Component::ModalityGate) { parse_modality(query) } else { QueryModality::Unknown }
    }

    fn time_hint(&self, query: &str, opts: SearchOpts) -> TimeHint {
        if opts.time_prior && self.uses(Component::TimePrior) { parse_time(query, self.today) } else { TimeHint::default() }
    }

    pub fn search(&self, query: &str, top_k: usize) -> Result<Vec<SearchResultHit>> {
        Ok(self.search_detailed(query, top_k, SearchOpts::default(), &[])?.into_iter().map(|d| d.hit).collect())
    }

    /// `scope`: absolute folder paths, subfolders included. A hard filter: no hit lies outside
    /// it (unlike the soft time/type priors). Empty = search everywhere.
    pub fn search_detailed(
        &self,
        query: &str,
        top_k: usize,
        opts: SearchOpts,
        scope: &[PathBuf],
    ) -> Result<Vec<DetailedHit>> {
        let scope = (!scope.is_empty()).then(|| self.folders.resolve(scope));
        let (mut ranked, parts) = self.first_stage(query, opts, scope.as_ref())?;
        if let HybridMode::Rerank { depth, routed } = self.mode {
            let tau = self.calibration.as_ref().and_then(|c| c.router_margin);
            let margin = top_margin(&ranked);
            if routed && tau.is_some_and(|t| margin >= t) {
                tracing::info!("reranker skipped: top-1 leads by {margin:.2} ≥ τ {:.2}", tau.unwrap_or_default());
            } else {
                let t = Instant::now();
                self.apply_rerank(query, &mut ranked, &parts, depth, opts)?;
                tracing::info!("reranked top-{depth} in {} ms (top-1 margin was {margin:.2})", t.elapsed().as_millis());
            }
        }
        // A query that names a time wants the version from then, not the newest.
        if self.mode.is_s5() && self.uses(Component::Versions) && self.query_priors(query).2.is_empty() {
            newest_version_first(&mut ranked, &self.meta, query);
        }
        let time = self.time_hint(query, opts);
        let places = query_place_candidates(query);
        // BM25 only returns docs with matching terms, so any BM25 hit counts. Dense and photo always
        // return neighbours: they count when the channel alone says p ≥ 0.5, and without a BM25 hit
        // the stronger of the two is named anyway, so no ranked hit is left without a reason.
        let found = |h: &str, mine: fn(&Evidence) -> f32, other: fn(&Evidence) -> f32| {
            parts.get(h).is_some_and(|e| {
                let (p, q) = (1.0 - mine(e), 1.0 - other(e));
                p >= 0.5 || (!e.bm25_hit && p > 0.0 && p >= q)
            })
        };
        Ok(ranked
            .into_iter()
            .take(top_k)
            .filter_map(|(h, score)| {
                let m = self.meta.get(&h)?;
                // Of identical copies, show one inside the scope.
                let path = m.paths().find(|p| scope.as_ref().is_none_or(|s| s.contains_path(p)))?;
                Some(DetailedHit {
                    date: m.event_date.clone().or_else(|| m.mtime_date.clone()),
                    keyword: parts.get(&h).is_some_and(|e| e.bm25_hit),
                    semantic: found(&h, |e| e.dense_miss, |e| e.photo_miss),
                    photo: found(&h, |e| e.photo_miss, |e| e.dense_miss),
                    time_match: time_agreement(&time, m.event_date.as_deref()) > 0,
                    place: places.iter().find(|t| m.places.contains(*t)).cloned(),
                    snippet: snippet(&m.rerank_text, query),
                    hit: SearchResultHit {
                        abs_path: path.into(),
                        content_blake3: h,
                        filename: m.filename.clone(),
                        score,
                        badge: m.badge.clone(),
                    },
                })
            })
            .collect())
    }

    /// The newest files inside `scope` by content/EXIF date (else mtime): what the UI shows for an
    /// empty query with a chosen folder. Not a relevance ranking, so scores are 0 and no reasons.
    pub fn newest(&self, top_k: usize, scope: &[PathBuf]) -> Vec<DetailedHit> {
        let scope = self.folders.resolve(scope);
        let mut files: Vec<(&String, &DocMeta)> =
            scope.allowed.iter().filter_map(|h| self.meta.get_key_value(h)).collect();
        let date = |m: &DocMeta| m.event_date.clone().or_else(|| m.mtime_date.clone());
        files.sort_by_cached_key(|(_, m)| (std::cmp::Reverse(date(m)), m.filename.clone()));
        files
            .into_iter()
            .take(top_k)
            .filter_map(|(h, m)| {
                Some(DetailedHit {
                    hit: SearchResultHit {
                        abs_path: m.paths().find(|p| scope.contains_path(p))?.into(),
                        content_blake3: h.clone(),
                        filename: m.filename.clone(),
                        score: 0.0,
                        badge: m.badge.clone(),
                    },
                    date: date(m),
                    keyword: false,
                    semantic: false,
                    photo: false,
                    time_match: false,
                    place: None,
                    snippet: snippet(&m.rerank_text, ""),
                })
            })
            .collect()
    }

    fn apply_rerank(
        &self,
        query: &str,
        ranked: &mut [(String, f32)],
        parts: &HashMap<String, Evidence>,
        depth: usize,
        opts: SearchOpts,
    ) -> Result<()> {
        let cal = self.calibration.as_ref().context("S6 used before fit_calibration()")?;
        let (a, b) = *cal.params.get(&Channel::Rerank).context("no reranker calibration")?;
        let g = Channel::Rerank.gate(self.modality(query, opts));
        let n = depth.min(ranked.len());
        let top: Vec<String> = ranked[..n].iter().map(|(h, _)| h.clone()).collect();
        let logits = self.rerank(query, &top.iter().collect::<Vec<_>>())?;
        for ((h, score), r) in ranked[..n].iter_mut().zip(logits) {
            // The cross-encoder read query + document jointly, so it replaces the dense
            // bi-encoder; exact lexical (BM25) and photo evidence plus priors are kept.
            let e = parts[h.as_str()];
            let miss = e.bm25_miss * (1.0 - g * sigmoid(a * r + b)) * e.photo_miss;
            *score = logit(1.0 - miss) + e.prior;
        }
        // Only the reranked head is permuted; the tail keeps its first-stage order below it.
        ranked[..n].sort_by(|x, y| y.1.total_cmp(&x.1).then_with(|| x.0.cmp(&y.0)));
        Ok(())
    }

    /// `S4`/`S5` fused ranking, plus per-doc channel evidence (calibrated modes only) so `S6`
    /// can swap the dense evidence for the cross-encoder's.
    fn first_stage(
        &self,
        query: &str,
        opts: SearchOpts,
        scope: Option<&Scope>,
    ) -> Result<(Vec<(String, f32)>, HashMap<String, Evidence>)> {
        let (channels, coverage) = self.channels(query, opts, scope)?;
        let mut fused: HashMap<String, f32> = HashMap::new();
        let mut parts: HashMap<String, Evidence> = HashMap::new();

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
            let modality = self.modality(query, opts);
            let text_photo = if modality == QueryModality::Photo { TEXT_PHOTO_WEIGHT_ASKED } else { TEXT_PHOTO_WEIGHT };
            let with_code = if self.mode.is_s5() && self.uses(Component::Calibration) { self.b3.files_with_code(query)? } else { HashSet::new() };
            // noisy-OR: accumulate Π(1 - g·p) per doc and channel group, convert at the end.
            for (ch, hits) in &channels {
                let (a, b) = cal.params[ch];
                let g = ch.gate(modality);
                for (rank, (h, s)) in hits.iter().enumerate() {
                    let g = if *ch == Channel::Photo && self.has_text(h) { g * text_photo } else { g };
                    // Without calibration: the RRF weight as p. For such small p the noisy-OR is the RRF
                    // sum, and the logit priors keep multiplying the odds.
                    let p = if self.uses(Component::Calibration) {
                        sigmoid(a * ch.feature(*s) + b)
                    } else {
                        1.0 / (RRF_K + rank as f32 + 1.0)
                    };
                    let e = parts.entry(h.clone()).or_insert(Evidence {
                        bm25_miss: 1.0,
                        dense_miss: 1.0,
                        photo_miss: 1.0,
                        prior: 0.0,
                        bm25_hit: false,
                    });
                    match ch {
                        Channel::Bm25 => {
                            let p = if with_code.contains(h) { p.max(CODE_P) } else { p };
                            e.bm25_miss *= 1.0 - g * p * coverage[h];
                            e.bm25_hit = true;
                        }
                        Channel::Dense => e.dense_miss *= 1.0 - g * p,
                        _ => e.photo_miss *= 1.0 - g * p,
                    }
                }
            }
            let time = self.time_hint(query, opts);
            let places = query_place_candidates(query);
            let file_type = self.file_type(query, opts);
            for (h, e) in &mut parts {
                let prior = &mut e.prior;
                if let Some(meta) = self.meta.get(h) {
                    match self.mode {
                        HybridMode::PriorsMtime => {
                            *prior += TIME_PRIOR_LOGIT * f32::from(time_agreement(&time, meta.mtime_date.as_deref()));
                        }
                        m if m.is_s5() => {
                            *prior += TIME_PRIOR_LOGIT * f32::from(time_agreement(&time, meta.event_date.as_deref()));
                            if self.uses(Component::GeoPrior) && places.iter().any(|t| meta.places.contains(t)) {
                                *prior += GEO_PRIOR_LOGIT;
                            }
                            if let Some(t) = file_type {
                                *prior += if t.matches(&meta.filename) { FILE_TYPE_PRIOR_LOGIT } else { -FILE_TYPE_PRIOR_LOGIT };
                            }
                        }
                        _ => {}
                    }
                }
                fused.insert(h.clone(), logit(1.0 - e.bm25_miss * e.dense_miss * e.photo_miss) + e.prior);
            }
        }

        let mut ranked: Vec<(String, f32)> = fused.into_iter().collect();
        ranked.sort_by(|a, b| b.1.total_cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
        Ok((ranked, parts))
    }
}

const ROOTS_FILE: &str = "roots.json";
/// Text and stamps of every file, for the next update. Only read by an update, never by a search.
const FILES_FILE: &str = "files.json";

/// What an update can take from the previous index.
struct Known {
    files: HashMap<String, KnownFile>,
    roots: Vec<PathBuf>,
    text: KnownVectors,
    photos: KnownVectors,
    /// Photos no decoder could read; not worth loading the image model again.
    undecodable: HashSet<String>,
}

impl Known {
    fn load(dir: &Path, workspace_root: &Path, mode: HybridMode, key: &IndexKey) -> Result<Self> {
        let (version, files): (u32, HashMap<String, KnownFile>) =
            serde_json::from_slice(&key.read_file(&dir.join(FILES_FILE))?)?;
        anyhow::ensure!(version == EXTRACTION_VERSION, "index was built by another version");
        let old = HybridIndex::read(dir, workspace_root, key)?;
        anyhow::ensure!(old.mode.dense_config().stage_id == mode.dense_config().stage_id, "other text model");
        let undecodable = files
            .values()
            .filter(|f| f.mtime_ns != 0) // 0: could not be read, so nobody knows
            .filter_map(|f| f.doc.as_ref())
            .filter(|d| (d.was_visual_photo || d.was_dual_doc_photo) && !old.photo_key_of.contains_key(&d.content_blake3))
            .map(|d| d.content_blake3.clone())
            .collect();
        let photo_keys = old.photo_key_of.into_iter().map(|(h, k)| (h, (k, 1))).collect();
        Ok(Self {
            files,
            roots: HybridIndex::read_roots(dir, key)?,
            text: old.dense.into_known_vectors(),
            photos: KnownVectors::new(old.photo_index, photo_keys),
            undecodable,
        })
    }
}
/// The B3 Tantivy index as one sealed bundle (see `B3FulltextIndex::open`).
const B3_FILE: &str = "b3.tantivy";

fn key_map(keys: &[String]) -> HashMap<String, u64> {
    keys.iter().enumerate().map(|(i, h)| (h.clone(), i as u64)).collect()
}

/// A resolved `/` scope: the folders (for the BM25 path filter) and the content hashes below them
/// (for the vector filters).
struct Scope {
    folders: Vec<String>,
    allowed: HashSet<String>,
}

impl Scope {
    fn contains_path(&self, p: &str) -> bool {
        self.folders.iter().any(|f| Path::new(p).starts_with(f))
    }
}

struct FolderEntry {
    /// Content hashes of the files directly in this folder.
    files: Vec<String>,
    /// File count including subfolders.
    total: u64,
    /// ASCII-folded lower-case path segments (same folding as the index).
    folded: Vec<String>,
}

/// Every folder that holds indexed files, plus its ancestors up to the index roots. Sorted, so a
/// folder and all its subfolders are one contiguous range.
struct Folders(BTreeMap<String, FolderEntry>);

impl Folders {
    fn build(meta: &HashMap<String, DocMeta>, roots: &[PathBuf]) -> Self {
        let fallback;
        let roots = if roots.is_empty() {
            fallback = common_ancestor(meta.values().flat_map(DocMeta::paths).filter_map(|p| Path::new(p).parent()));
            fallback.as_slice()
        } else {
            roots
        };
        let mut map: BTreeMap<String, FolderEntry> = BTreeMap::new();
        for (hash, m) in meta {
            for p in m.paths() {
                let Some(dir) = Path::new(p).parent() else { continue };
                for (i, anc) in dir.ancestors().enumerate() {
                    if i > 0 && !roots.iter().any(|r| anc.starts_with(r)) {
                        break;
                    }
                    let e = map.entry(anc.to_string_lossy().into_owned()).or_insert_with(|| FolderEntry {
                        files: Vec::new(),
                        total: 0,
                        folded: anc
                            .components()
                            .filter_map(|c| match c {
                                std::path::Component::Normal(s) => Some(ascii_fold_lowercase(&s.to_string_lossy())),
                                _ => None,
                            })
                            .collect(),
                    });
                    e.total += 1;
                    if i == 0 {
                        e.files.push(hash.clone());
                    }
                }
            }
        }
        Self(map)
    }

    /// Normalises each scope path (trailing separators, `.`) and collects the hashes below it.
    /// A path that is not an indexed folder matches nothing.
    fn resolve(&self, scope: &[PathBuf]) -> Scope {
        let mut out = Scope { folders: Vec::new(), allowed: HashSet::new() };
        for s in scope {
            let norm: PathBuf = s.components().collect();
            let key = norm.to_string_lossy().into_owned();
            for (_, e) in self
                .0
                .range(key.clone()..)
                .take_while(|(k, _)| k.starts_with(&key))
                .filter(|(k, _)| Path::new(k).starts_with(&norm))
            {
                out.allowed.extend(e.files.iter().cloned());
            }
            out.folders.push(key);
        }
        out
    }

    fn list(&self, prefix: &str, limit: usize) -> Vec<(String, u64)> {
        let folded = ascii_fold_lowercase(prefix);
        let parts: Vec<&str> = folded.split(['/', '\\']).filter(|p| !p.is_empty()).collect();
        let mut hits: Vec<(&String, &FolderEntry)> = self
            .0
            .iter()
            .filter(|(_, e)| {
                let n = parts.len();
                n > 0
                    && e.folded.len() >= n
                    && e.folded[e.folded.len() - n..].iter().zip(&parts).enumerate().all(|(i, (seg, p))| {
                        if i == n - 1 { seg.starts_with(p) } else { seg == p }
                    })
            })
            .collect();
        if parts.is_empty() {
            hits = self.0.iter().collect();
            hits.sort_by_key(|(k, e)| (e.folded.len(), std::cmp::Reverse(e.total), *k));
        } else {
            hits.sort_by_key(|(k, e)| (std::cmp::Reverse(e.total), *k));
        }
        hits.into_iter().take(limit).map(|(k, e)| (k.clone(), e.total)).collect()
    }
}

/// Deepest folder shared by all `dirs` (`None` without any).
fn common_ancestor<'a>(mut dirs: impl Iterator<Item = &'a Path>) -> Option<PathBuf> {
    let mut acc = dirs.next()?.to_path_buf();
    for d in dirs {
        while !d.starts_with(&acc) {
            if !acc.pop() {
                break;
            }
        }
    }
    Some(acc)
}

/// Calibrated noisy-OR "miss" factors `Π(1 - g·p)` per channel plus the `S5` prior logit.
#[derive(Clone, Copy)]
struct Evidence {
    bm25_miss: f32,
    dense_miss: f32,
    photo_miss: f32,
    prior: f32,
    /// BM25 returned the doc at all (its calibrated p can underflow to 0 on tiny corpora).
    bm25_hit: bool,
}

fn top_margin(ranked: &[(String, f32)]) -> f32 {
    match ranked {
        [a, b, ..] => a.1 - b.1,
        [_] => f32::INFINITY,
        [] => 0.0,
    }
}

/// Picks the smallest margin τ that maximises dev top-1 hits when queries with margin ≥ τ skip
/// the reranker (`None` = always rerank). Rows: (margin, first stage right, reranked right).
fn fit_router(rows: &[(f32, bool, bool)]) -> Option<f32> {
    let hits = |tau: f32| rows.iter().filter(|(m, f, r)| if *m >= tau { *f } else { *r }).count();
    let mut best = (hits(f32::INFINITY), None);
    let mut cands: Vec<f32> = rows.iter().map(|r| r.0).filter(|m| m.is_finite()).collect();
    cands.sort_by(|a, b| b.total_cmp(a)); // descending: ties keep the smaller τ (skips more)
    for tau in cands {
        if hits(tau) >= best.0 {
            best = (hits(tau), Some(tau));
        }
    }
    best.1
}

fn load_reranker(mode: HybridMode, workspace_root: &Path) -> Result<Option<TextEmbedder>> {
    match mode {
        HybridMode::Rerank { .. } => Ok(Some(TextEmbedder::load(
            workspace_root,
            EmbeddingModelKind::Qwen3Reranker06B,
            None,
        )?)),
        _ => Ok(None),
    }
}

/// File name + folder (often the strongest cue, e.g. "Steuerbescheid", and missing from the
/// identity header) + identity header (language, date, title/place) + body start.
fn rerank_text(d: &ExtractedB3Doc) -> String {
    let folder = Path::new(&d.abs_path)
        .parent()
        .and_then(Path::file_name)
        .map(|f| f.to_string_lossy())
        .unwrap_or_default();
    // Long tokens (base64, hashes) waste the cross-encoder's small token budget.
    let words: Vec<&str> = d.body.split_whitespace().filter(|w| w.len() <= 64).take(RERANK_TEXT_WORDS).collect();
    format!("File: {}\nFolder: {folder}\n{}\n{}", d.filename, d.header, words.join(" "))
}

/// The body part of [`rerank_text`] (File / Folder / identity header / body).
fn body_of(rerank_text: &str) -> &str {
    rerank_text.splitn(4, '\n').nth(3).unwrap_or_default()
}

/// `SNIPPET_WORDS` body words of `rerank_text` (see [`rerank_text`]) starting a few words before
/// the first query word they contain, else the body start.
/// shortcut: only the stored first `RERANK_TEXT_WORDS` body words are searched, so a match deeper
/// in a long document shows the beginning; store per-chunk offsets if users miss it.
fn snippet(rerank_text: &str, query: &str) -> Option<String> {
    let body = body_of(rerank_text);
    let words: Vec<&str> = body.split_whitespace().collect();
    if words.is_empty() {
        return None;
    }
    let terms: Vec<String> = clean_query_tokens(query).iter().map(|t| ascii_fold_lowercase(t)).collect();
    let first = words
        .iter()
        .position(|w| {
            let w = ascii_fold_lowercase(w);
            terms.iter().any(|t| t.len() >= 3 && w.contains(t.as_str()))
        })
        .unwrap_or(0);
    let start = first.saturating_sub(5);
    let end = (start + SNIPPET_WORDS).min(words.len());
    let mut out = words[start..end].join(" ");
    if start > 0 {
        out.insert_str(0, "… ");
    }
    if end < words.len() {
        out.push_str(" …");
    }
    Some(out)
}

fn folded_words(s: &str) -> Vec<String> {
    ascii_fold_lowercase(s).split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).map(str::to_string).collect()
}

/// Among the top `CHANNEL_DEPTH` hits, versions of one document swap places so that the last saved
/// one comes first. The places and scores they hold together stay the same, all other hits stay put.
/// Files that differ in a query word (name, folder, header, text) are not swapped: the query tells
/// them apart, e.g. invoices from one template with different numbers.
/// shortcut: sees only the first `RERANK_TEXT_WORDS` words and the day of the mtime; versions saved
/// on the same day keep their ranking. Store the full mtime with the next index format change.
fn newest_version_first(ranked: &mut [(String, f32)], meta: &HashMap<String, DocMeta>, query: &str) {
    let terms = folded_words(query);
    let n = ranked.len().min(CHANNEL_DEPTH);
    // Per hit: which query words it has, and its hashed 4-word sequences.
    let docs: Vec<(Vec<bool>, HashSet<u64>)> = ranked[..n]
        .iter()
        .map(|(h, _)| {
            let Some(m) = meta.get(h) else { return Default::default() };
            let shingles = folded_words(body_of(&m.rerank_text))
                .windows(4)
                .map(|w| {
                    let mut s = hash_map::DefaultHasher::new();
                    w.hash(&mut s);
                    s.finish()
                })
                .collect();
            let words: HashSet<String> = folded_words(&m.rerank_text).into_iter().collect();
            (terms.iter().map(|t| words.contains(t)).collect(), shingles)
        })
        .collect();
    let same = |i: usize, j: usize| {
        let ((ti, a), (tj, b)) = (&docs[i], &docs[j]);
        let (small, large) = (a.len().min(b.len()), a.len().max(b.len()));
        // The length check alone rules out most pairs before the sets are compared.
        if ti != tj || small < VERSION_MIN_SHINGLES || (small as f32) < VERSION_SIMILARITY * large as f32 {
            return false;
        }
        let common = a.intersection(b).count();
        common as f32 >= VERSION_SIMILARITY * (a.len() + b.len() - common) as f32
    };
    let mut done = vec![false; n];
    for i in 0..n {
        if done[i] {
            continue;
        }
        let places: Vec<usize> = (i..n).filter(|&j| j == i || (!done[j] && same(i, j))).collect();
        let mut hashes: Vec<String> = places.iter().map(|&j| ranked[j].0.clone()).collect();
        hashes.sort_by_key(|h| std::cmp::Reverse(meta.get(h).and_then(|m| m.mtime_date.as_deref())));
        for (&j, h) in places.iter().zip(hashes) {
            ranked[j].0 = h;
            done[j] = true;
        }
    }
}

fn logit(p: f32) -> f32 {
    let p = p.clamp(1e-6, 1.0 - 1e-6);
    (p / (1.0 - p)).ln()
}

fn today_ym() -> (i32, u32) {
    let now = lailaps_search::priors::unix_secs_to_ymd(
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
        let key = IndexKey::ephemeral().unwrap();

        let built = HybridIndex::build_for_roots(
            &[corpus.path().to_path_buf()],
            &ws,
            HybridMode::PriorsEvent,
            Some((store.path(), &key)),
        )
        .unwrap();
        let mut built = built;
        built.calibration = Some(Calibration::public_default());
        let reopened = HybridIndex::open(store.path(), &ws, &key).unwrap();

        let names = |idx: &HybridIndex| -> Vec<String> {
            idx.search("lease contract Lisbon flat", 2).unwrap().into_iter().map(|h| h.filename).collect()
        };
        assert_eq!(names(&built), names(&reopened));
        assert_eq!(names(&reopened)[0], "miete.txt");

        let fast = reopened
            .search_detailed("Mietvertrag Lissabon", 1, SearchOpts::default(), &[])
            .unwrap();
        assert_eq!(fast[0].hit.filename, "miete.txt");
        assert!(fast[0].keyword, "BM25 matched 'Mietvertrag' literally, so the hit must say so");
    }

    /// Leave-one-out: each switch removes exactly its part and switching back restores the ranking
    /// (skipped if `setup` has not run).
    #[test]
    fn leave_out_removes_one_component_and_restores() {
        let ws = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
        if !ws.join("models/qwen3-embedding/Qwen3-Embedding-0.6B-Q8_0.gguf").is_file()
            || !ws.join("models/siglip2/vision_model_fp16.onnx").is_file()
        {
            eprintln!("skipping: models not downloaded");
            return;
        }
        let corpus = tempfile::tempdir().unwrap();
        let at = |name: &str| corpus.path().join(name);
        std::fs::write(at("miete.txt"), "Mietvertrag Wohnung Lissabon, Datum: 14.03.2019").unwrap();
        std::fs::write(at("rezept.txt"), "Apfelkuchen mit Zimt und Streuseln, Datum: 02.05.2021").unwrap();
        image::RgbImage::from_pixel(64, 64, image::Rgb([20, 20, 220])).save(at("blau.png")).unwrap();
        let mut idx = HybridIndex::build_for_corpus(corpus.path(), &ws, HybridMode::PriorsEvent).unwrap();
        idx.calibration = Some(Calibration::public_default());

        let q = "Foto Mietvertrag Lissabon 2019";
        let scores = |idx: &HybridIndex| -> Vec<(String, f32)> {
            idx.search(q, 10).unwrap().into_iter().map(|h| (h.filename, h.score)).collect()
        };
        let full = scores(&idx);
        for (c, ch) in [(Component::Bm25, 0), (Component::Dense, 1), (Component::Photo, 2)] {
            idx.leave_out(Some(c));
            let hits: Vec<bool> = idx.channels(q, SearchOpts::default(), None).unwrap().0.iter().map(|(_, h)| h.is_empty()).collect();
            assert_eq!(hits, [ch == 0, ch == 1, ch == 2], "{c:?}");
        }
        idx.leave_out(Some(Component::ModalityGate));
        assert_eq!(idx.modality(q, SearchOpts::default()), QueryModality::Unknown);
        idx.leave_out(Some(Component::TimePrior));
        assert!(idx.time_hint(q, SearchOpts::default()).is_empty());
        let prior = |idx: &HybridIndex| {
            let (_, parts) = idx.first_stage(q, SearchOpts::default(), None).unwrap();
            parts.values().map(|e| e.prior).fold(0.0, f32::max)
        };
        // Give the lease a known place, so the time and geo priors apply to the same file.
        idx.meta.values_mut().find(|m| m.filename == "miete.txt").unwrap().places.insert("lissabon".into());
        assert_eq!(prior(&idx), GEO_PRIOR_LOGIT);
        idx.leave_out(Some(Component::GeoPrior));
        assert_eq!(prior(&idx), TIME_PRIOR_LOGIT);
        idx.meta.values_mut().for_each(|m| m.places.clear());
        idx.leave_out(Some(Component::Calibration));
        assert_ne!(scores(&idx), full);
        assert_eq!(idx.stage_id(), "S5-no-calibration");
        idx.leave_out(None);
        assert_eq!(scores(&idx), full);
        assert_eq!(idx.stage_id(), "S5-priors-event-geo");
    }

    /// Measurement for docs/writeup.md, not a check: how much of the true top 5 the HNSW graph finds
    /// for text queries against image vectors. Needs models and `eval/public/screenshots/corpus`:
    /// `cargo test --release -p lailaps-ingest hnsw_vs_exact -- --ignored --nocapture`
    #[test]
    #[ignore = "measurement, needs models and the screenshot corpus"]
    fn hnsw_vs_exact_photo_search() {
        let ws = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
        let bench = ws.join("eval/public/screenshots");
        let idx = HybridIndex::build_for_corpus(&bench.join("corpus"), &ws, HybridMode::PriorsEvent).unwrap();
        let (mut queries, mut found, mut all_missed) = (0, 0, 0);
        for line in std::fs::read_to_string(bench.join("queries.jsonl")).unwrap().lines() {
            let q: serde_json::Value = serde_json::from_str(line).unwrap();
            if q["primary_slice"] != "photos_visual" || q["split"] != "dev" {
                continue;
            }
            let v = idx.siglip().unwrap().embed_text(q["query"].as_str().unwrap()).unwrap();
            let exact = idx.photo_index.exact_search(&v, 5).unwrap().keys;
            let hnsw = idx.photo_index.search(&v, 5).unwrap().keys;
            let hits = exact.iter().filter(|k| hnsw.contains(k)).count();
            queries += 1;
            found += hits;
            all_missed += usize::from(hits == 0);
        }
        println!(
            "{}",
            serde_json::json!({
                "photos": idx.photo_keys.len(), "photo_queries": queries,
                "hnsw_recall_of_exact_top5": found as f64 / (5 * queries) as f64,
                "queries_with_whole_top5_missed": all_missed,
            })
        );
    }

    #[test]
    fn router_skips_reranker_only_where_first_stage_is_reliable() {
        // Confident (large margin) queries are right without the reranker, uncertain ones need it.
        let rows = [(9.0, true, false), (6.0, true, true), (1.0, false, true), (0.5, false, true)];
        assert_eq!(fit_router(&rows), Some(6.0));
        // Reranker never helps → skip it for every query with a finite margin.
        assert_eq!(fit_router(&[(2.0, true, false), (1.0, true, false)]), Some(1.0));
        assert_eq!(fit_router(&[]), None);
    }

    fn meta_at(path: &str, dups: &[&str]) -> DocMeta {
        DocMeta {
            abs_path: path.into(),
            filename: Path::new(path).file_name().unwrap().to_string_lossy().into(),
            badge: String::new(),
            event_date: None,
            mtime_date: None,
            places: HashSet::new(),
            rerank_text: String::new(),
            dup_paths: dups.iter().map(|d| d.to_string()).collect(),
        }
    }

    #[test]
    fn folder_table_resolves_scopes_and_lists_by_trailing_segments() {
        let sep = std::path::MAIN_SEPARATOR;
        let p = |s: &str| format!("{sep}r{sep}{}", s.replace('/', &sep.to_string()));
        let meta = HashMap::from([
            ("h1".to_string(), meta_at(&p("Fotos/2019/a.jpg"), &[])),
            ("h2".to_string(), meta_at(&p("Fotos/b.jpg"), &[])),
            ("h3".to_string(), meta_at(&p("Fotos2/c.jpg"), &[])),
            ("h4".to_string(), meta_at(&p("Backup/d.jpg"), &[&p("Urlaub/Fotos/d.jpg")])),
            ("h5".to_string(), meta_at(&p("Dokumente/Zeugnisse/e.pdf"), &[])),
        ]);
        let f = Folders::build(&meta, &[PathBuf::from(p(""))]);

        let sc = f.resolve(&[PathBuf::from(p("Fotos")), PathBuf::from(format!("{}{sep}", p("Urlaub/Fotos")))]);
        let mut allowed: Vec<_> = sc.allowed.iter().cloned().collect();
        allowed.sort();
        assert_eq!(allowed, ["h1", "h2", "h4"], "subfolders in, `Fotos2` out, copy in scope counts");
        assert!(sc.contains_path(&p("Urlaub/Fotos/d.jpg")) && !sc.contains_path(&p("Backup/d.jpg")));
        assert!(f.resolve(&[PathBuf::from(p("Gibtsnicht"))]).allowed.is_empty());

        // Same-named folders are all offered (the UI unions them); `Fotos/20` → `…/Fotos/2019`.
        let names = |prefix: &str| f.list(prefix, 10);
        assert_eq!(names("fotos"), [(p("Fotos"), 2), (p("Fotos2"), 1), (p("Urlaub/Fotos"), 1)]);
        assert_eq!(names("Fotos/20"), [(p("Fotos/2019"), 1)]);
        assert_eq!(names("zeugnisse"), [(p("Dokumente/Zeugnisse"), 1)]);
        assert_eq!(names("dokumente"), [(p("Dokumente"), 1)], "folders with only subfolders are listed");
        assert_eq!(names("")[0], (format!("{sep}r"), 6), "empty prefix starts with the root (6 paths incl. the copy)");
        assert_eq!(names("r/Fotos"), [(p("Fotos"), 2), (p("Fotos2"), 1)], "last segment is a prefix");
    }

    #[test]
    fn snippet_starts_near_the_first_query_word() {
        let body: Vec<String> = (0..60).map(|i| format!("w{i}")).collect();
        let mut words = body.clone();
        words[40] = "Kaution".into();
        let text = format!("File: x.pdf\nFolder: Miete\n[de | 2024-01-01 | Mietvertrag]\n{}", words.join(" "));
        let s = snippet(&text, "die Kaution für Lissabon").unwrap();
        assert!(s.starts_with("… w35 ") && s.contains("Kaution") && s.ends_with(" …"), "{s}");
        assert_eq!(s.split_whitespace().filter(|w| *w != "…").count(), SNIPPET_WORDS);
        // No match: body start; photos (no body) and pre-FEL-202 indexes (empty text): none.
        assert!(snippet(&text, "Zebra").unwrap().starts_with("w0 "));
        assert_eq!(snippet("File: a.jpg\nFolder: F\n[und | undated | ]\n", "Hund"), None);
        assert_eq!(snippet("", "Hund"), None);
    }

    #[test]
    fn versions_of_one_document_are_ordered_newest_first() {
        let text = |start: usize| (start..start + 100).map(|i| format!("wort{i}")).collect::<Vec<_>>().join(" ");
        let doc = |name: &str, day: &str, body: String| {
            let mut m = meta_at(&format!("/r/{name}"), &[]);
            m.mtime_date = Some(day.into());
            m.rerank_text = format!("File: {name}\nFolder: r\n[de | undated | ]\n{body}");
            (name.to_string(), m)
        };
        let meta = HashMap::from([
            doc("lebenslauf_alt", "2024-01-01", text(0)),
            doc("anderes", "2026-12-01", text(500)),
            doc("lebenslauf_neu", "2026-05-01", text(2)),
            doc("kurz1", "2020-01-01", "Danke".into()),
            doc("kurz2", "2026-01-01", "Danke".into()),
            doc("lebenslauf_mittel", "2025-01-01", text(1)),
        ]);
        let order = |query: &str| {
            let names = ["lebenslauf_alt", "anderes", "lebenslauf_neu", "kurz1", "kurz2", "lebenslauf_mittel"];
            let mut ranked: Vec<(String, f32)> = names.iter().zip([6., 5., 4., 3., 2., 1.]).map(|(n, s)| (n.to_string(), s)).collect();
            newest_version_first(&mut ranked, &meta, query);
            assert_eq!(ranked.iter().map(|r| r.1).collect::<Vec<_>>(), [6., 5., 4., 3., 2., 1.], "scores stay in place");
            ranked.into_iter().map(|r| r.0).collect::<Vec<_>>()
        };
        assert_eq!(order("Lebenslauf"), ["lebenslauf_neu", "anderes", "lebenslauf_mittel", "kurz1", "kurz2", "lebenslauf_alt"]);
        // The query names one version: it stays on top, only the other two are ordered.
        assert_eq!(order("Lebenslauf alt"), ["lebenslauf_alt", "anderes", "lebenslauf_neu", "kurz1", "kurz2", "lebenslauf_mittel"]);
    }

    #[test]
    fn common_ancestor_is_the_deepest_shared_folder() {
        let dirs = [Path::new("/a/b/c"), Path::new("/a/b/d/e"), Path::new("/a/b")];
        assert_eq!(common_ancestor(dirs.into_iter()), Some(PathBuf::from("/a/b")));
        assert_eq!(common_ancestor(std::iter::empty()), None);
    }

    /// The overfetch bug FEL-230 fixes: a 3-file folder must still get vector hits although 60
    /// stronger matches outside it fill every channel's top 50 (skipped if `setup` has not run).
    #[test]
    fn small_scope_gets_vector_hits_and_never_leaks() {
        let ws = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
        if !ws.join("models/qwen3-embedding/Qwen3-Embedding-0.6B-Q8_0.gguf").is_file() {
            eprintln!("skipping: models not downloaded");
            return;
        }
        let corpus = tempfile::tempdir().unwrap();
        let (klein, gross) = (corpus.path().join("Klein"), corpus.path().join("Gross"));
        std::fs::create_dir_all(&klein).unwrap();
        std::fs::create_dir_all(&gross).unwrap();
        for i in 0..60 {
            std::fs::write(gross.join(format!("apfelkuchen_{i}.txt")), format!("Apfelkuchen Rezept Nummer {i}: Äpfel, Zimt, Streusel, backen bei 180 Grad")).unwrap();
        }
        std::fs::write(klein.join("oma.txt"), "Omas Kuchen mit Obst aus dem Garten, im Ofen gebacken").unwrap();
        std::fs::write(klein.join("steuer.txt"), "Einkommensteuerbescheid Finanzamt, Datum: 14.03.2023").unwrap();
        // Byte-identical copy in both folders: the hit must show the copy inside the scope.
        std::fs::write(klein.join("kopie.txt"), "Apfelkuchen Rezept Nummer 7: Äpfel, Zimt, Streusel, backen bei 180 Grad").unwrap();
        let store = tempfile::tempdir().unwrap();
        let key = IndexKey::ephemeral().unwrap();
        let mut idx = HybridIndex::build_for_roots(
            &[corpus.path().to_path_buf()],
            &ws,
            HybridMode::PriorsEvent,
            Some((store.path(), &key)),
        )
        .unwrap();
        idx.calibration = Some(Calibration::public_default());
        let klein = std::fs::canonicalize(&klein).unwrap();
        let opts = SearchOpts::default();

        let hits = idx.search_detailed("Apfelkuchen backen", 10, opts, std::slice::from_ref(&klein)).unwrap();
        assert!(!hits.is_empty());
        assert!(hits.iter().all(|h| h.hit.abs_path.starts_with(&klein)), "a scoped hit left the scope");
        let oma = hits.iter().find(|h| h.hit.filename == "oma.txt").expect("small folder lost its semantic match");
        assert!(oma.semantic && !oma.keyword, "found through the vector channel, not BM25");
        assert!(hits.iter().any(|h| h.hit.abs_path == klein.join("kopie.txt")));

        // Empty query + folder: that folder's files, newest first.
        let newest = idx.newest(10, std::slice::from_ref(&klein));
        assert_eq!(newest.len(), 3);
        assert!(newest.iter().all(|h| h.hit.abs_path.starts_with(&klein)));
        assert!(newest.windows(2).all(|w| w[0].date >= w[1].date), "newest first");
        assert_eq!(idx.newest(1, std::slice::from_ref(&klein)).len(), 1);

        let unscoped = idx.search_detailed("Apfelkuchen backen", 50, opts, &[]).unwrap();
        assert!(!unscoped.iter().take(10).any(|h| h.hit.filename == "oma.txt"), "test premise: oma.txt only wins inside the scope");

        let reopened = HybridIndex::open(store.path(), &ws, &key).unwrap();
        let listed = reopened.list_folders("kle", 5);
        assert_eq!(listed, [(klein.to_string_lossy().into_owned(), 3)]);
    }

    #[test]
    fn modality_gate_damps_photos_for_document_queries() {
        assert!(Channel::Photo.gate(QueryModality::Document) < Channel::Photo.gate(QueryModality::Photo));
        assert_eq!(Channel::Bm25.gate(QueryModality::Document), 1.0);
    }

    /// FEL-240: after files were added, changed, renamed and deleted, an update must rank exactly
    /// like a full build, and it must really take unchanged files from the old index.
    #[test]
    fn update_equals_full_build() {
        let ws = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
        if !ws.join("models/qwen3-embedding/Qwen3-Embedding-0.6B-Q8_0.gguf").is_file()
            || !ws.join("models/siglip2/vision_model_fp16.onnx").is_file()
        {
            eprintln!("skipping: models not downloaded");
            return;
        }
        let corpus = tempfile::tempdir().unwrap();
        let at = |name: &str| corpus.path().join(name);
        let photo = |name: &str, rgb: [u8; 3]| image::RgbImage::from_pixel(64, 64, image::Rgb(rgb)).save(at(name)).unwrap();
        std::fs::write(at("miete.txt"), "Mietvertrag Wohnung Lissabon, Kaution 1200 Euro").unwrap();
        std::fs::write(at("rezept.txt"), "Apfelkuchen mit Zimt und Streuseln backen").unwrap();
        std::fs::write(at("alt.txt"), "Rechnung Fahrrad Werkstatt").unwrap();
        std::fs::write(at("lang.txt"), "Reisebericht Portugal Zugfahrt Küste ".repeat(300)).unwrap();
        photo("rot.png", [220, 20, 20]);
        photo("blau.png", [20, 20, 220]);
        std::fs::write(at("kaputt.png"), "not an image").unwrap();

        let key = IndexKey::ephemeral().unwrap();
        let store = tempfile::tempdir().unwrap();
        let dir = |n: &str| {
            let d = store.path().join(n);
            std::fs::create_dir_all(&d).unwrap();
            d
        };
        let roots = [corpus.path().to_path_buf()];
        let mode = HybridMode::PriorsEvent;
        let update = |old: &Path, new: &Path| HybridIndex::update(old, &roots, &ws, mode, (new, &key)).unwrap();
        let (v1, v2, full) = (dir("v1"), dir("v2"), dir("full"));
        assert!(update(&dir("leer"), &v1).is_some(), "no old index: full build");
        assert!(update(&v1, &v2).is_none(), "nothing changed, also with a broken image");
        assert_eq!(HybridIndex::read_metrics(&v1, &key).unwrap().ocr_failures, 1);
        assert!(!v2.join("hybrid.json").exists());

        // Same size and mtime but other bytes: only a file that is not read again keeps its old text.
        let stamp = std::fs::metadata(at("rezept.txt")).unwrap().modified().unwrap();
        std::fs::write(at("rezept.txt"), "Apfelkuchen mit Zimt und Streuseln essen!").unwrap();
        std::fs::File::options().write(true).open(at("rezept.txt")).unwrap().set_modified(stamp).unwrap();
        assert!(update(&v1, &v2).is_none(), "unchanged files are not opened");
        std::fs::write(at("rezept.txt"), "Apfelkuchen mit Zimt und Streuseln backen").unwrap();
        std::fs::File::options().write(true).open(at("rezept.txt")).unwrap().set_modified(stamp).unwrap();

        std::fs::write(at("miete.txt"), "Mietvertrag Wohnung Porto, Kaution 900 Euro, Balkon").unwrap();
        std::fs::write(at("neu.txt"), "Impfpass Hund Tierarzt").unwrap();
        std::fs::remove_file(at("alt.txt")).unwrap();
        std::fs::rename(at("blau.png"), at("meer.png")).unwrap();
        photo("gruen.png", [20, 200, 20]);
        assert!(update(&v1, &v2).is_some());
        HybridIndex::build_for_roots(&roots, &ws, mode, Some((&full, &key))).unwrap();

        let rank = |idx: &HybridIndex| -> Vec<(String, PathBuf, f32)> {
            ["Mietvertrag Porto", "Kuchen backen", "a blue photo", "Rechnung Fahrrad", "Hund impfen", "Zugreise ans Meer"]
                .iter()
                .flat_map(|q| idx.search(q, 10).unwrap().into_iter().map(|h| (q.to_string(), h.abs_path, h.score)))
                .collect()
        };
        let expected = rank(&HybridIndex::open(&full, &ws, &key).unwrap());
        assert_eq!(rank(&HybridIndex::open(&v2, &ws, &key).unwrap()), expected);
        assert!(expected.iter().any(|(_, p, _)| p.ends_with("meer.png")) && !expected.iter().any(|(_, p, _)| p.ends_with("alt.txt")));

        // A second root on a drive that is gone: its files stay, local changes still arrive.
        let drive = tempfile::tempdir().unwrap();
        std::fs::write(drive.path().join("server.txt"), "Familienstammbaum Urgrossvater Hafenmeister").unwrap();
        let two = [std::fs::canonicalize(corpus.path()).unwrap(), std::fs::canonicalize(drive.path()).unwrap()];
        let (d1, d2) = (dir("d1"), dir("d2"));
        HybridIndex::update(&v2, &two, &ws, mode, (&d1, &key)).unwrap().unwrap();
        drop(drive);
        assert!(HybridIndex::update(&d1, &two, &ws, mode, (&d2, &key)).unwrap().is_none(), "only gone, not changed");
        std::fs::write(at("lokal.txt"), "Gebrauchsanweisung Kaffeemaschine").unwrap();
        HybridIndex::update(&d1, &two, &ws, mode, (&d2, &key)).unwrap().unwrap();
        let idx = HybridIndex::open(&d2, &ws, &key).unwrap();
        assert_eq!(idx.search("Hafenmeister Stammbaum", 1).unwrap()[0].filename, "server.txt");
        assert_eq!(idx.search("Gebrauchsanweisung Kaffeemaschine", 1).unwrap()[0].filename, "lokal.txt");
        assert!(HybridIndex::update(&dir("leer3"), &two, &ws, mode, (&dir("d3"), &key)).is_err(), "nothing known: refuse");

        // The daemon swaps the data under its loaded models.
        let mut live = HybridIndex::open(&v1, &ws, &key).unwrap();
        live.reload(&v2, &key).unwrap();
        assert_eq!(rank(&live), expected);
        assert!(live.reload(&dir("leer2"), &key).is_err());
        assert_eq!(rank(&live), expected, "a failed reload keeps the old data");
    }

    /// The drive goes away after a photo was read but before its image vector was made.
    #[cfg(unix)]
    #[test]
    fn a_photo_lost_before_its_vector_gets_it_later() {
        use std::os::unix::fs::PermissionsExt;
        let ws = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
        if !ws.join("models/qwen3-embedding/Qwen3-Embedding-0.6B-Q8_0.gguf").is_file()
            || !ws.join("models/siglip2/vision_model_fp16.onnx").is_file()
        {
            eprintln!("skipping: models not downloaded");
            return;
        }
        let corpus = tempfile::tempdir().unwrap();
        let photo = corpus.path().join("blau.png");
        image::RgbImage::from_pixel(64, 64, image::Rgb([20, 20, 220])).save(&photo).unwrap();
        std::fs::write(corpus.path().join("miete.txt"), "Mietvertrag Wohnung Lissabon").unwrap();
        let mode = |m| std::fs::set_permissions(&photo, std::fs::Permissions::from_mode(m)).unwrap();
        let key = IndexKey::ephemeral().unwrap();
        let store = tempfile::tempdir().unwrap();
        let update = |old: &str, new: &str| {
            let (old, new) = (store.path().join(old), store.path().join(new));
            std::fs::create_dir_all(&new).unwrap();
            HybridIndex::update(&old, &[corpus.path().to_path_buf()], &ws, HybridMode::PriorsEvent, (&new, &key)).unwrap()
        };
        std::thread::scope(|s| {
            // This file is written between the two steps; loading the text model then takes a while.
            s.spawn(|| {
                while !store.path().join("v1").join(FILES_FILE).exists() {
                    std::thread::sleep(std::time::Duration::from_millis(1));
                }
                mode(0o000);
            });
            assert_eq!(update("none", "v1").unwrap().build_metrics().photos_embedded, 0);
        });
        assert!(update("v1", "v2").is_none(), "still unreadable: kept, no endless updates");
        mode(0o600);
        assert_eq!(update("v1", "v2").unwrap().build_metrics().photos_embedded, 1);
        assert!(update("v2", "v3").is_none());
    }
}
