//! `S1`–`S3` Dense Text-Only retrieval (FEL-200, `PLAN.md` §3.3 / §4).
//!
//! One-variable ladder over the exact same extracted text as `B3` (fast-path + OCR):
//! - `S1`  `bge-m3`, naive ~500-token chunks, file score = max chunk.
//! - `S2`  `Qwen3-Embedding-0.6B` + query instruction, naive chunks, 1024d vs. 512d Matryoshka.
//! - `S3`  Qwen3: `1 vector/document` vs. Split-Context Identity Header chunks + file aggregation
//!   (`top1 + 0.15 · top2` with length damping).
//!
//! Vectors live in a `USearch` HNSW (cosine, fp16). Only *content* is embedded and keyed by
//! `content_blake3`: file names/paths stay in BM25F/SQLite, so `mv`/renames never re-embed and
//! byte-identical copies are embedded once.

use std::cell::OnceCell;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::Instant;

use anyhow::{Context, Result};
use indexer_core::IndexKey;
use indexer_os::current_memory_footprint_bytes;
use indexer_search::{EmbeddingModelKind, SearchResultHit, TextEmbedder};
use serde::{Deserialize, Serialize};
use usearch::{Index, IndexOptions, MetricKind, ScalarKind};

use crate::bm25f_fulltext::{extract_corpus_docs, FileProcessOutcome};

/// `~500` tokens ≈ 385 words (same estimate as the ingest chunker: 1.3 tokens/word).
const WINDOW_WORDS: usize = 385;
const SPLIT_STEP_WORDS: usize = 345;
const SHORT_DOC_MAX_TOKENS: usize = 800;
const TOP2_WEIGHT: f32 = 0.15;
/// ~6k words: enough for known-item identity, keeps mbox/CSV/textbook dumps from dominating build time.
const MAX_DENSE_CHUNKS_PER_DOC: usize = 16;
const MAX_WORD_CHARS: usize = 64;
/// In a folder scope with at most this many vectors only those are read, not the whole index.
pub(crate) const EXACT_SCAN_MAX: usize = 4096;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum DenseRepresentation {
    /// Body only, fixed 385-word windows, no header, no overlap; file = max chunk.
    NaiveChunks,
    /// Identity header + whole body as one vector (truncated at the model's token cap).
    DocVector,
    /// Identity header prefixed to every chunk; `≤ 800` tokens = 1 chunk; damped top-2 aggregation.
    SplitContext,
}

#[derive(Debug, Clone, Copy)]
pub struct DenseStageConfig {
    pub stage_id: &'static str,
    pub model: EmbeddingModelKind,
    pub dims: Option<usize>,
    pub repr: DenseRepresentation,
}

impl DenseStageConfig {
    pub const S1_BGE_M3: Self = Self {
        stage_id: "S1-dense-bge-m3",
        model: EmbeddingModelKind::BgeM3,
        dims: None,
        repr: DenseRepresentation::NaiveChunks,
    };
    pub const S2_QWEN3_1024: Self = Self {
        stage_id: "S2-dense-qwen3-1024d",
        model: EmbeddingModelKind::Qwen3Embedding06B,
        dims: None,
        repr: DenseRepresentation::NaiveChunks,
    };
    pub const S2_QWEN3_512: Self = Self {
        stage_id: "S2-dense-qwen3-512d",
        model: EmbeddingModelKind::Qwen3Embedding06B,
        dims: Some(512),
        repr: DenseRepresentation::NaiveChunks,
    };
    pub const S3_DOC_VECTOR: Self = Self {
        stage_id: "S3-qwen3-1vec-per-doc",
        model: EmbeddingModelKind::Qwen3Embedding06B,
        dims: None,
        repr: DenseRepresentation::DocVector,
    };
    pub const S3_SPLIT_CONTEXT: Self = Self {
        stage_id: "S3-qwen3-split-context",
        model: EmbeddingModelKind::Qwen3Embedding06B,
        dims: None,
        repr: DenseRepresentation::SplitContext,
    };
    /// `S7` ceiling: identical to `S3_SPLIT_CONTEXT` except the 4B model (native 2560d).
    pub const S7_QWEN3_4B: Self = Self {
        stage_id: "S7-qwen3-4b-split-context",
        model: EmbeddingModelKind::Qwen3Embedding4B,
        dims: None,
        repr: DenseRepresentation::SplitContext,
    };

    pub fn with_dims(mut self, dims: Option<usize>) -> Self {
        self.dims = dims;
        self
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DenseBuildMetrics {
    pub model: String,
    pub dims: usize,
    pub repr: DenseRepresentation,
    pub indexed_files: usize,
    pub embedded_docs: usize,
    pub embedded_chunks: usize,
    pub elapsed_secs: f64,
    pub embed_secs: f64,
    pub docs_per_min: f64,
    pub chunks_per_sec: f64,
    pub index_disk_bytes: u64,
    pub kb_per_file: f64,
    pub peak_ram_mib: Option<f64>,
}

#[derive(Serialize, Deserialize)]
struct DenseDoc {
    abs_path: String,
    content_blake3: String,
    filename: String,
    badge: String,
    n_chunks: usize,
}

/// Vectors of an earlier build, by content hash, so only new content is embedded (FEL-240).
pub(crate) struct KnownVectors {
    index: Index,
    /// `content_blake3` → (first key, number of contiguous keys).
    keys: HashMap<String, (u64, usize)>,
}

impl KnownVectors {
    pub(crate) fn new(index: Index, keys: HashMap<String, (u64, usize)>) -> Self {
        Self { index, keys }
    }

    pub(crate) fn get(&self, hash: &str) -> Option<Vec<Vec<f32>>> {
        let &(first, n) = self.keys.get(hash)?;
        (first..first + n as u64)
            .map(|key| {
                let mut v = vec![0f32; self.index.dimensions()];
                (self.index.get(key, &mut v).ok()? > 0).then_some(v)
            })
            .collect()
    }
}

pub struct DenseTextIndex {
    cfg: DenseStageConfig,
    workspace_root: PathBuf,
    /// Loaded on first use: an update without new text needs no model at all.
    embedder: OnceCell<TextEmbedder>,
    index: Index,
    /// usearch key → doc index.
    chunk_doc: Vec<u32>,
    docs: Vec<DenseDoc>,
    /// `content_blake3` → doc index; a doc's chunks are the contiguous keys from `first_chunk[d]`.
    by_hash: HashMap<String, u32>,
    first_chunk: Vec<u64>,
    metrics: DenseBuildMetrics,
}

impl DenseTextIndex {
    pub fn build_for_corpus(
        corpus_root: &Path,
        workspace_root: &Path,
        cfg: DenseStageConfig,
    ) -> Result<Self> {
        let t0 = Instant::now();
        let canonical_root = std::fs::canonicalize(corpus_root)
            .with_context(|| format!("Failed to canonicalize {}", corpus_root.display()))?;
        let x = extract_corpus_docs(&canonical_root, workspace_root, &HashMap::new())?;
        Self::build_from_outcomes(&x.outcomes, workspace_root, cfg, None, t0)
    }

    /// Embeds already-extracted documents (shared with the hybrid `S4`/`S5` stages).
    pub(crate) fn build_from_outcomes(
        outcomes: &[FileProcessOutcome],
        workspace_root: &Path,
        cfg: DenseStageConfig,
        known: Option<&KnownVectors>,
        t0: Instant,
    ) -> Result<Self> {
        let mut seen = HashSet::new();
        let mut docs = Vec::new();
        let mut units: Vec<(u32, String)> = Vec::new();
        let mut indexed_files = 0usize;
        for o in outcomes {
            let FileProcessOutcome::Indexed(d) = o else { continue };
            indexed_files += 1;
            // Dense = text only; text-free photos are left to SigLIP 2 (S4).
            if d.body.trim().is_empty() || !seen.insert(d.content_blake3.clone()) {
                continue;
            }
            let texts = representation_units(cfg.repr, &d.header, &d.body);
            let doc_idx = docs.len() as u32;
            units.extend(texts.iter().map(|t| (doc_idx, t.clone())));
            docs.push(DenseDoc {
                abs_path: d.abs_path.clone(),
                content_blake3: d.content_blake3.clone(),
                filename: d.filename.clone(),
                badge: d.badge.clone(),
                n_chunks: texts.len(),
            });
        }

        let embedder = OnceCell::new();
        let load = || TextEmbedder::load(workspace_root, cfg.model, cfg.dims);
        let dims = match known {
            Some(k) => k.index.dimensions(),
            None => get_or_load(&embedder, load)?.dims(),
        };
        let index = Index::new(&IndexOptions {
            dimensions: dims,
            metric: MetricKind::Cos,
            quantization: ScalarKind::F16,
            ..Default::default()
        })?;
        index.reserve(units.len().max(1))?;

        let te = Instant::now();
        let mut chunk_doc = Vec::with_capacity(units.len());
        let mut kept: (u32, Vec<Vec<f32>>) = (u32::MAX, Vec::new());
        for (key, (doc_idx, text)) in units.iter().enumerate() {
            if key % 250 == 0 {
                tracing::info!("text embeddings: {key}/{} chunks ({} docs)", units.len(), docs.len());
            }
            let doc: &DenseDoc = &docs[*doc_idx as usize];
            if kept.0 != *doc_idx {
                let old = known.and_then(|k| k.get(&doc.content_blake3)).filter(|v| v.len() == doc.n_chunks);
                kept = (*doc_idx, old.unwrap_or_default());
            }
            let nth = chunk_doc.iter().rev().take_while(|d| *d == doc_idx).count();
            match kept.1.get(nth) {
                Some(v) => index.add(key as u64, v)?,
                None => index.add(key as u64, &get_or_load(&embedder, load)?.embed_document(text)?)?,
            }
            chunk_doc.push(*doc_idx);
        }
        let embed_secs = te.elapsed().as_secs_f64().max(1e-6);
        let elapsed_secs = t0.elapsed().as_secs_f64().max(1e-6);
        let disk = index.serialized_length() as u64;

        let metrics = DenseBuildMetrics {
            model: cfg.model.label().to_string(),
            dims,
            repr: cfg.repr,
            indexed_files,
            embedded_docs: docs.len(),
            embedded_chunks: units.len(),
            elapsed_secs,
            embed_secs,
            docs_per_min: docs.len() as f64 * 60.0 / embed_secs,
            chunks_per_sec: units.len() as f64 / embed_secs,
            index_disk_bytes: disk,
            kb_per_file: if docs.is_empty() {
                0.0
            } else {
                disk as f64 / 1024.0 / docs.len() as f64
            },
            peak_ram_mib: current_memory_footprint_bytes().map(|b| b as f64 / 1048576.0),
        };
        tracing::info!(?metrics, stage = cfg.stage_id, "dense index built");

        Ok(Self::assemble(cfg, workspace_root, embedder, index, chunk_doc, docs, metrics))
    }

    /// Writes vectors (`dense.usearch`) + chunk→doc map and doc metadata (`dense.json`) into `dir`,
    /// both sealed with the index key (FEL-226).
    pub(crate) fn save(&self, dir: &Path, key: &IndexKey) -> Result<()> {
        key.write_file(&dir.join("dense.usearch"), &usearch_bytes(&self.index)?)?;
        let state = (&self.chunk_doc, &self.docs, &self.metrics);
        key.write_file(&dir.join("dense.json"), &serde_json::to_vec(&state)?)?;
        Ok(())
    }

    /// Re-opens a saved index, decrypted into RAM (no mmap: the file on disk is ciphertext).
    pub(crate) fn open(dir: &Path, workspace_root: &Path, cfg: DenseStageConfig, key: &IndexKey) -> Result<Self> {
        let (chunk_doc, docs, metrics): (Vec<u32>, Vec<DenseDoc>, DenseBuildMetrics) =
            serde_json::from_slice(&key.read_file(&dir.join("dense.json"))?)?;
        let index = Index::new(&IndexOptions {
            dimensions: metrics.dims,
            metric: MetricKind::Cos,
            quantization: ScalarKind::F16,
            ..Default::default()
        })?;
        index.load_from_buffer(&key.read_file(&dir.join("dense.usearch"))?)?;
        Ok(Self::assemble(cfg, workspace_root, OnceCell::new(), index, chunk_doc, docs, metrics))
    }

    /// The query embedder, loaded on first use.
    pub(crate) fn embedder(&self) -> Result<&TextEmbedder> {
        let e = get_or_load(&self.embedder, || {
            TextEmbedder::load_for_queries(&self.workspace_root, self.cfg.model, self.cfg.dims)
        })?;
        anyhow::ensure!(e.dims() == self.metrics.dims, "dense index dims mismatch");
        Ok(e)
    }

    /// The next query loads the (smaller) query model again.
    pub(crate) fn unload_model(&mut self) {
        self.embedder = OnceCell::new();
    }

    /// Takes over the loaded model of the index this one replaces.
    pub(crate) fn adopt_embedder(&mut self, old: &mut Self) {
        self.embedder = std::mem::take(&mut old.embedder);
    }

    pub(crate) fn into_known_vectors(self) -> KnownVectors {
        let keys = self.by_hash.into_iter().map(|(h, d)| (h, (self.first_chunk[d as usize], self.docs[d as usize].n_chunks))).collect();
        KnownVectors::new(self.index, keys)
    }

    fn assemble(
        cfg: DenseStageConfig,
        workspace_root: &Path,
        embedder: OnceCell<TextEmbedder>,
        index: Index,
        chunk_doc: Vec<u32>,
        docs: Vec<DenseDoc>,
        metrics: DenseBuildMetrics,
    ) -> Self {
        let by_hash = docs.iter().enumerate().map(|(i, d)| (d.content_blake3.clone(), i as u32)).collect();
        let first_chunk = docs
            .iter()
            .scan(0u64, |next, d| {
                let first = *next;
                *next += d.n_chunks as u64;
                Some(first)
            })
            .collect();
        Self { cfg, workspace_root: workspace_root.to_path_buf(), embedder, index, chunk_doc, docs, by_hash, first_chunk, metrics }
    }

    pub fn stage_id(&self) -> &'static str {
        self.cfg.stage_id
    }

    pub fn build_metrics(&self) -> &DenseBuildMetrics {
        &self.metrics
    }

    pub fn search(&self, query: &str, top_k: usize) -> Result<Vec<SearchResultHit>> {
        self.search_in(query, top_k, None)
    }

    /// `allowed`: content hashes inside a folder scope (hard filter, applied during the search).
    pub fn search_in(&self, query: &str, top_k: usize, allowed: Option<&HashSet<String>>) -> Result<Vec<SearchResultHit>> {
        if self.chunk_doc.is_empty() {
            return Ok(Vec::new());
        }
        let small = allowed.and_then(|a| {
            scope_keys(a.iter().filter_map(|h| self.by_hash.get(h)).map(|&d| {
                let first = self.first_chunk[d as usize];
                first..first + self.docs[d as usize].n_chunks as u64
            }))
        });
        if small.as_ref().is_some_and(Vec::is_empty) {
            return Ok(Vec::new()); // nothing with text in scope: skip the query embedding
        }
        let q = self.embedder()?.embed_query(query)?;
        // Over-fetch chunks so multi-chunk docs cannot crowd single-chunk docs out of top_k.
        let k = (top_k * 8).max(100).min(self.chunk_doc.len());
        let sims = search_in_scope(&self.index, &q, k, small.as_deref(), |key| {
            allowed.is_none_or(|a| a.contains(&self.docs[self.chunk_doc[key as usize] as usize].content_blake3))
        })?;
        let mut per_doc: HashMap<u32, Vec<f32>> = HashMap::new();
        for (key, sim) in sims {
            per_doc.entry(self.chunk_doc[key as usize]).or_default().push(sim);
        }
        let mut scored: Vec<(u32, f32)> = per_doc
            .into_iter()
            .map(|(d, sims)| (d, aggregate(self.cfg.repr, &sims, self.docs[d as usize].n_chunks)))
            .collect();
        scored.sort_by(|a, b| b.1.total_cmp(&a.1).then(a.0.cmp(&b.0)));
        Ok(scored
            .into_iter()
            .take(top_k)
            .map(|(d, score)| {
                let doc = &self.docs[d as usize];
                SearchResultHit {
                    abs_path: doc.abs_path.clone().into(),
                    content_blake3: doc.content_blake3.clone(),
                    filename: doc.filename.clone(),
                    score,
                    badge: doc.badge.clone(),
                }
            })
            .collect())
    }
}

/// Collects the vector keys of a folder scope, or `None` once there are more than
/// [`EXACT_SCAN_MAX`] (then scanning everything and filtering is cheaper than reading them one by one).
pub(crate) fn scope_keys(ranges: impl Iterator<Item = std::ops::Range<u64>>) -> Option<Vec<u64>> {
    let mut keys = Vec::new();
    for r in ranges {
        keys.extend(r);
        if keys.len() > EXACT_SCAN_MAX {
            return None;
        }
    }
    Some(keys)
}

/// Nearest neighbours (key, cosine) best-first among the vectors `allow` accepts. Always exact: the
/// HNSW graph walk lost the one right document for every tenth short text query, and the whole true
/// top 5 for every fifth photo query. With the scope's keys (`small`) only those are read.
/// shortcut: linear, 18 ms for 50k text vectors on an M5; needs a better graph from about 200k.
pub(crate) fn search_in_scope(
    index: &Index,
    q: &[f32],
    k: usize,
    small: Option<&[u64]>,
    allow: impl Fn(u64) -> bool,
) -> Result<Vec<(u64, f32)>> {
    let Some(keys) = small else {
        let mut depth = k.min(index.size());
        loop {
            let m = index.exact_search(q, depth)?;
            let hits: Vec<_> =
                m.keys.into_iter().zip(m.distances).filter(|(key, _)| allow(*key)).map(|(key, d)| (key, 1.0 - d)).take(k).collect();
            // `k` is a generous over-fetch: an eighth of it inside the scope is enough.
            if hits.len() >= k.div_ceil(8) || depth == index.size() {
                return Ok(hits);
            }
            depth = (depth * 4).min(index.size());
        }
    };
    let norm = |v: &[f32]| v.iter().map(|x| x * x).sum::<f32>().sqrt().max(1e-12);
    let qn = norm(q);
    let mut buf = vec![0f32; index.dimensions()];
    let mut out = Vec::with_capacity(keys.len());
    for &key in keys {
        if index.get(key, &mut buf)? == 0 {
            continue;
        }
        let dot: f32 = q.iter().zip(&buf).map(|(a, b)| a * b).sum();
        out.push((key, dot / (qn * norm(&buf))));
    }
    out.sort_by(|a, b| b.1.total_cmp(&a.1).then(a.0.cmp(&b.0)));
    out.truncate(k);
    Ok(out)
}

/// `OnceCell::get_or_try_init`, which is not stable yet.
pub(crate) fn get_or_load<T>(cell: &OnceCell<T>, load: impl FnOnce() -> Result<T>) -> Result<&T> {
    if cell.get().is_none() {
        let _ = cell.set(load()?);
    }
    Ok(cell.get().expect("just set"))
}

/// Texts to embed for one document under the given representation.
fn representation_units(repr: DenseRepresentation, header: &str, body: &str) -> Vec<String> {
    // base64 blobs / hashes (e.g. notebook image outputs) are pure noise for the embedder.
    let words: Vec<&str> = body.split_whitespace().filter(|w| w.len() <= MAX_WORD_CHARS).collect();
    // Keep the original layout (newlines) unless something was actually filtered out.
    let clean: std::borrow::Cow<str> = if body.split_whitespace().count() == words.len() {
        body.into()
    } else {
        words.join(" ").into()
    };
    let mut units = match repr {
        DenseRepresentation::NaiveChunks => windows(&words, WINDOW_WORDS, WINDOW_WORDS),
        DenseRepresentation::DocVector => vec![format!("{header}\n{clean}")],
        DenseRepresentation::SplitContext => {
            if words.len() * 13 / 10 <= SHORT_DOC_MAX_TOKENS {
                vec![format!("{header}\n{clean}")]
            } else {
                windows(&words, WINDOW_WORDS, SPLIT_STEP_WORDS)
                    .into_iter()
                    .map(|c| format!("{header}\n{c}"))
                    .collect()
            }
        }
    };
    // shortcut: only the first MAX_DENSE_CHUNKS_PER_DOC chunks are embedded (BM25 keeps the full
    // text); revisit if long-document recall on eval/personal suffers.
    units.truncate(MAX_DENSE_CHUNKS_PER_DOC);
    units
}

fn windows(words: &[&str], window: usize, step: usize) -> Vec<String> {
    let mut out = Vec::new();
    let mut start = 0;
    while start < words.len() {
        let end = (start + window).min(words.len());
        out.push(words[start..end].join(" "));
        if end == words.len() {
            break;
        }
        start += step;
    }
    out
}

/// File-level score from the retrieved chunk similarities (`sims` arrive best-first).
fn aggregate(repr: DenseRepresentation, sims: &[f32], n_chunks: usize) -> f32 {
    let top1 = sims.first().copied().unwrap_or(0.0);
    match repr {
        DenseRepresentation::SplitContext => {
            let top2 = sims.get(1).copied().unwrap_or(0.0).max(0.0);
            // Length damping: long docs get many lottery tickets; shrink their top-2 bonus.
            top1 + TOP2_WEIGHT * top2 / (1.0 + (n_chunks as f32).ln())
        }
        _ => top1,
    }
}

/// A USearch index serialized into memory, ready to be sealed.
pub(crate) fn usearch_bytes(index: &Index) -> Result<Vec<u8>> {
    let mut buf = vec![0u8; index.serialized_length()];
    index.save_to_buffer(&mut buf)?;
    Ok(buf)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn split_context_keeps_short_docs_whole_and_prefixes_header_on_long_ones() {
        let short = representation_units(DenseRepresentation::SplitContext, "[de | x | T]", "a b c");
        assert_eq!(short, vec!["[de | x | T]\na b c".to_string()]);

        let long_body = vec!["w"; 1000].join(" ");
        let long = representation_units(DenseRepresentation::SplitContext, "[H]", &long_body);
        assert_eq!(long.len(), 3); // 0..385, 345..730, 690..1000
        assert!(long.iter().all(|c| c.starts_with("[H]\n")));

        let naive = representation_units(DenseRepresentation::NaiveChunks, "[H]", &long_body);
        assert_eq!(naive.len(), 3); // 385 + 385 + 230, no header
        assert!(naive.iter().all(|c| !c.contains("[H]")));

        // Huge docs are capped; base64-like tokens never reach the embedder.
        let huge = vec!["w"; 100_000].join(" ");
        assert_eq!(representation_units(DenseRepresentation::SplitContext, "[H]", &huge).len(), MAX_DENSE_CHUNKS_PER_DOC);
        let blob = format!("Rechnung {} Betrag", "A".repeat(5000));
        assert_eq!(representation_units(DenseRepresentation::SplitContext, "[H]", &blob), vec!["[H]\nRechnung Betrag".to_string()]);
    }

    #[test]
    fn scoped_vector_search_never_leaves_the_scope() {
        let index = Index::new(&IndexOptions {
            dimensions: 2,
            metric: MetricKind::Cos,
            quantization: ScalarKind::F16,
            ..Default::default()
        })
        .unwrap();
        index.reserve(4).unwrap();
        for (k, v) in [[1.0f32, 0.0], [0.9, 0.1], [0.0, 1.0], [0.7, 0.7]].iter().enumerate() {
            index.add(k as u64, v).unwrap();
        }
        let q = [1.0f32, 0.0];
        // Exact scan over the scope's keys: best-first cosines, nothing else.
        let exact = search_in_scope(&index, &q, 10, Some(&[2, 3]), |_| unreachable!()).unwrap();
        assert_eq!(exact.iter().map(|x| x.0).collect::<Vec<_>>(), [3, 2]);
        assert!((exact[0].1 - std::f32::consts::FRAC_1_SQRT_2).abs() < 1e-2);
        // Large scopes: scan everything and filter, deeper when the best vectors lie outside.
        let filtered = search_in_scope(&index, &q, 10, None, |k| k % 2 == 1).unwrap();
        assert!(!filtered.is_empty() && filtered.iter().all(|x| x.0 % 2 == 1));
        assert_eq!(filtered[0].0, 1);
        assert_eq!(search_in_scope(&index, &q, 1, None, |k| k == 2).unwrap()[0].0, 2);

        assert_eq!(scope_keys([0..3, 7..8].into_iter()), Some(vec![0, 1, 2, 7]));
        assert_eq!(scope_keys(std::iter::once(0..EXACT_SCAN_MAX as u64 + 1)), None);
    }

    #[test]
    fn aggregation_damps_top2_bonus_for_long_docs() {
        let s = [0.8, 0.7];
        let two = aggregate(DenseRepresentation::SplitContext, &s, 2);
        let ten = aggregate(DenseRepresentation::SplitContext, &s, 10);
        assert!(two > ten && ten > 0.8);
        assert_eq!(aggregate(DenseRepresentation::NaiveChunks, &s, 2), 0.8);
    }
}
