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

use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::time::Instant;

use anyhow::{Context, Result};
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

pub struct DenseTextIndex {
    cfg: DenseStageConfig,
    embedder: TextEmbedder,
    index: Index,
    /// usearch key → doc index.
    chunk_doc: Vec<u32>,
    docs: Vec<DenseDoc>,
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
        let embedder = TextEmbedder::load(workspace_root, cfg.model, cfg.dims)?;
        let (outcomes, _blocked) = extract_corpus_docs(&canonical_root, workspace_root)?;
        Self::build_from_outcomes(&outcomes, embedder, cfg, t0)
    }

    /// Embeds already-extracted documents (shared with the hybrid `S4`/`S5` stages).
    pub(crate) fn build_from_outcomes(
        outcomes: &[FileProcessOutcome],
        embedder: TextEmbedder,
        cfg: DenseStageConfig,
        t0: Instant,
    ) -> Result<Self> {

        let mut seen = HashSet::new();
        let mut docs = Vec::new();
        let mut units: Vec<(u32, String)> = Vec::new();
        let mut indexed_files = 0usize;
        for o in outcomes {
            let FileProcessOutcome::Indexed(d) = o else { continue };
            let d = d.as_ref().clone();
            indexed_files += 1;
            // Dense = text only; text-free photos are left to SigLIP 2 (S4).
            if d.body.trim().is_empty() || !seen.insert(d.content_blake3.clone()) {
                continue;
            }
            let texts = representation_units(cfg.repr, &d.header, &d.body);
            let doc_idx = docs.len() as u32;
            units.extend(texts.iter().map(|t| (doc_idx, t.clone())));
            docs.push(DenseDoc {
                abs_path: d.abs_path,
                content_blake3: d.content_blake3,
                filename: d.filename,
                badge: d.badge,
                n_chunks: texts.len(),
            });
        }

        let dims = embedder.dims();
        let index = Index::new(&IndexOptions {
            dimensions: dims,
            metric: MetricKind::Cos,
            quantization: ScalarKind::F16,
            ..Default::default()
        })?;
        index.reserve(units.len().max(1))?;

        let te = Instant::now();
        let mut chunk_doc = Vec::with_capacity(units.len());
        for (key, (doc_idx, text)) in units.iter().enumerate() {
            if key % 250 == 0 {
                tracing::info!("text embeddings: {key}/{} chunks ({} docs)", units.len(), docs.len());
            }
            let v = embedder.embed_document(text)?;
            index.add(key as u64, &v)?;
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

        Ok(Self {
            cfg,
            embedder,
            index,
            chunk_doc,
            docs,
            metrics,
        })
    }

    /// Writes vectors (`dense.usearch`) + chunk→doc map and doc metadata (`dense.json`) into `dir`.
    pub(crate) fn save(&self, dir: &Path) -> Result<()> {
        self.index.save(&dir.join("dense.usearch").to_string_lossy())?;
        let state = (&self.chunk_doc, &self.docs, &self.metrics);
        std::fs::write(dir.join("dense.json"), serde_json::to_vec(&state)?)?;
        Ok(())
    }

    /// Re-opens a saved index; vectors are memory-mapped (`view`) to keep the warm RAM low.
    pub(crate) fn open(dir: &Path, workspace_root: &Path, cfg: DenseStageConfig) -> Result<Self> {
        let (chunk_doc, docs, metrics): (Vec<u32>, Vec<DenseDoc>, DenseBuildMetrics) =
            serde_json::from_slice(&std::fs::read(dir.join("dense.json"))?)?;
        let embedder = TextEmbedder::load_for_queries(workspace_root, cfg.model, cfg.dims)?;
        anyhow::ensure!(embedder.dims() == metrics.dims, "dense index dims mismatch");
        let index = Index::new(&IndexOptions {
            dimensions: metrics.dims,
            metric: MetricKind::Cos,
            quantization: ScalarKind::F16,
            ..Default::default()
        })?;
        index.view(&dir.join("dense.usearch").to_string_lossy())?;
        Ok(Self {
            cfg,
            embedder,
            index,
            chunk_doc,
            docs,
            metrics,
        })
    }

    pub fn stage_id(&self) -> &'static str {
        self.cfg.stage_id
    }

    pub fn build_metrics(&self) -> &DenseBuildMetrics {
        &self.metrics
    }

    pub fn search(&self, query: &str, top_k: usize) -> Result<Vec<SearchResultHit>> {
        if self.chunk_doc.is_empty() {
            return Ok(Vec::new());
        }
        let q = self.embedder.embed_query(query)?;
        // Over-fetch chunks so multi-chunk docs cannot crowd single-chunk docs out of top_k.
        let k = (top_k * 8).max(100).min(self.chunk_doc.len());
        let m = self.index.search(&q, k)?;
        let mut per_doc: HashMap<u32, Vec<f32>> = HashMap::new();
        for (key, dist) in m.keys.iter().zip(&m.distances) {
            per_doc
                .entry(self.chunk_doc[*key as usize])
                .or_default()
                .push(1.0 - dist);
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
    fn aggregation_damps_top2_bonus_for_long_docs() {
        let s = [0.8, 0.7];
        let two = aggregate(DenseRepresentation::SplitContext, &s, 2);
        let ten = aggregate(DenseRepresentation::SplitContext, &s, 10);
        assert!(two > ten && ten > 0.8);
        assert_eq!(aggregate(DenseRepresentation::NaiveChunks, &s, 2), 0.8);
    }
}
