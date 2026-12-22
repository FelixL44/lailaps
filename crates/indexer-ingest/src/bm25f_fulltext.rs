//! `B3` Baseline: Fulltext + Native Fast-OCR + Offline EXIF-Geo + Provenance Multi-Field BM25F.
//!
//! Field weights follow `PLAN.md` §3.3 verbatim:
//! - `filename_exact^5.0` & `filename^3.0`
//! - `folder_path^1.5`
//! - `geo_provenance^2.0` (Offline GeoNames K-D-Tree + EXIF `DateTimeOriginal` + `WhereFroms` / `Zone.Identifier`)
//! - `header^2.0` (Page-1 Identity Header + deterministic `event_date` temporal tokens)
//! - `body^1.0` (Stage-1 Fast-Path text + Stage-2 Native OCR for `< 50`-char PDF pages & `>= 10`-word Dual-Indexed photos)
//!
//! Strictly 0 vectors / 0 neural embeddings — isolates the exact retrieval gain of high-craft
//! parsing, OCR, EXIF reverse-geocoding, and OS provenance over `B0`–`B2`.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::Instant;

use anyhow::{Context, Result};
use indexer_core::{compute_file_blake3_hex, IndexKey};
use indexer_os::{
    current_memory_footprint_bytes, default_ocr_engine, default_provenance_reader,
    enter_background_indexing_mode, is_on_battery_power, OcrEngine, ProvenanceReader,
};
use indexer_search::{
    ascii_fold_lowercase, is_stopword, provenance_domain_tokens, read_fast_exif,
    temporal_date_tokens, OfflineGeoResolver, SearchResultHit,
};
use indexer_search::priors::unix_secs_to_ymd;
use rayon::prelude::*;
use serde::{Deserialize, Serialize};
use tantivy::collector::TopDocs;
use tantivy::query::{BooleanQuery, ConstScoreQuery, Occur, Query, QueryParser, RangeQuery};
use tantivy::schema::{
    Field, IndexRecordOption, Schema, TextFieldIndexing, TextOptions, Value, STORED, STRING,
};
use tantivy::directory::{Directory, RamDirectory};
use tantivy::tokenizer::{Token, TokenStream, Tokenizer};
use tantivy::{doc, Index, IndexReader, IndexSettings, ReloadPolicy, TantivyDocument};

use crate::parsers::{
    build_identity_header_and_chunks, classify_modality, detect_language_deterministic,
    extract_content_event_date, parse_fast_path_document, FileModality, ParsedPage,
};
use crate::secret_guard::{
    classify_secret_path, is_excluded_binary_artifact, scan_text_for_secrets,
    read_dir_or_warn, should_prune_directory,
};

/// Minimum recognized OCR word count to dual-index a photo into the text/BM25F index (`PLAN.md` §3.2).
pub const DUAL_INDEX_MIN_OCR_WORDS: usize = 10;

const TOK_EXACT_ID: &str = "b3_exact_id";
const B3_METRICS_FILE: &str = "b3_metrics.json";
const TOK_MULTILINGUAL_INDEX: &str = "b3_multilingual_index";
const TOK_MULTILINGUAL_QUERY: &str = "b3_multilingual_query";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct B3BuildMetrics {
    pub indexed_files: usize,
    pub parsed_fast_docs: usize,
    pub ocr_scanned_pdfs: usize,
    pub dual_indexed_doc_photos: usize,
    pub visual_only_photos: usize,
    pub geocoded_photos: usize,
    pub provenance_files: usize,
    pub blocked_secrets: usize,
    pub skipped_cloud_stubs: usize,
    pub elapsed_secs: f64,
    pub docs_per_min: f64,
    pub photos_per_min: Option<f64>,
    pub index_disk_bytes: u64,
    pub kb_per_file: f64,
    pub peak_ram_mib: Option<f64>,
}

#[derive(Clone)]
struct ExactIdTokenizer;

impl Tokenizer for ExactIdTokenizer {
    type TokenStream<'a> = VecStream;

    fn token_stream<'a>(&'a mut self, text: &'a str) -> Self::TokenStream<'a> {
        let mut tokens = Vec::new();
        let mut pos = 0usize;
        for raw in text.split_whitespace() {
            let trimmed = raw.trim_matches(|c: char| {
                !c.is_alphanumeric() && c != '_' && c != '.' && c != '-'
            });
            if trimmed.is_empty() {
                continue;
            }
            let folded = ascii_fold_lowercase(trimmed);
            if !folded.is_empty() {
                tokens.push(Token {
                    offset_from: 0,
                    offset_to: trimmed.len(),
                    position: pos,
                    text: folded,
                    position_length: 1,
                });
                pos += 1;
            }
        }
        VecStream { tokens, idx: 0 }
    }
}

#[derive(Clone)]
struct MultilingualFulltextTokenizer {
    expand_german_digraphs: bool,
}

impl Tokenizer for MultilingualFulltextTokenizer {
    type TokenStream<'a> = VecStream;

    fn token_stream<'a>(&'a mut self, text: &'a str) -> Self::TokenStream<'a> {
        let parts = split_raw_identifier_parts(text);
        let mut tokens = Vec::with_capacity(parts.len());
        let mut pos = 0usize;
        for raw_part in parts {
            let folded = ascii_fold_lowercase(&raw_part);
            if folded.is_empty() || is_stopword(&folded) {
                continue;
            }
            tokens.push(Token {
                offset_from: 0,
                offset_to: raw_part.len(),
                position: pos,
                text: folded.clone(),
                position_length: 1,
            });

            if self.expand_german_digraphs {
                // 1. If original word had ä/ö/ü, also index ae/oe/ue so query "Muenchen" matches "München".
                if raw_part
                    .chars()
                    .any(|c| matches!(c, 'ä' | 'Ä' | 'ö' | 'Ö' | 'ü' | 'Ü'))
                {
                    let digraph = german_umlaut_to_digraph_lower(&raw_part);
                    if digraph != folded && !digraph.is_empty() {
                        tokens.push(Token {
                            offset_from: 0,
                            offset_to: raw_part.len(),
                            position: pos,
                            text: digraph,
                            position_length: 1,
                        });
                    }
                }
                // 2. If ASCII word has ae/oe/ue (e.g. "MUENCHEN", "HAUSGERAETE"), also index folded "munchen"/"hausgerate"
                //    so query "München" (folded -> "munchen") matches ASCII-transliterated German documents!
                if folded.contains("ae") || folded.contains("oe") || folded.contains("ue") {
                    let collapsed = folded
                        .replace("ae", "a")
                        .replace("oe", "o")
                        .replace("ue", "u");
                    if collapsed != folded && collapsed.len() >= 3 {
                        tokens.push(Token {
                            offset_from: 0,
                            offset_to: raw_part.len(),
                            position: pos,
                            text: collapsed,
                            position_length: 1,
                        });
                    }
                }
            }

            pos += 1;
        }
        VecStream { tokens, idx: 0 }
    }
}

fn split_raw_identifier_parts(input: &str) -> Vec<String> {
    let mut parts = Vec::new();
    let mut current = String::new();
    let mut prev_lower = false;
    let mut prev_alpha = false;
    let mut prev_digit = false;

    for ch in input.chars() {
        if !ch.is_alphanumeric() {
            if !current.is_empty() {
                parts.push(std::mem::take(&mut current));
            }
            prev_lower = false;
            prev_alpha = false;
            prev_digit = false;
            continue;
        }
        let split_camel = prev_lower && ch.is_uppercase();
        let split_num =
            (prev_alpha && ch.is_ascii_digit()) || (prev_digit && ch.is_alphabetic());
        if (split_camel || split_num) && !current.is_empty() {
            parts.push(std::mem::take(&mut current));
        }
        current.push(ch);
        prev_lower = ch.is_lowercase();
        prev_alpha = ch.is_alphabetic();
        prev_digit = ch.is_ascii_digit();
    }
    if !current.is_empty() {
        parts.push(current);
    }
    parts
}

fn german_umlaut_to_digraph_lower(input: &str) -> String {
    let mut out = String::with_capacity(input.len() + 4);
    for ch in input.chars() {
        match ch {
            'ä' | 'Ä' => out.push_str("ae"),
            'ö' | 'Ö' => out.push_str("oe"),
            'ü' | 'Ü' => out.push_str("ue"),
            'ß' => out.push_str("ss"),
            c => out.push_str(&ascii_fold_lowercase(&c.to_string())),
        }
    }
    out
}

struct VecStream {
    tokens: Vec<Token>,
    idx: usize,
}

impl TokenStream for VecStream {
    fn advance(&mut self) -> bool {
        if self.idx < self.tokens.len() {
            self.idx += 1;
            true
        } else {
            false
        }
    }

    fn token(&self) -> &Token {
        &self.tokens[self.idx - 1]
    }

    fn token_mut(&mut self) -> &mut Token {
        &mut self.tokens[self.idx - 1]
    }
}

#[derive(Clone, Serialize, Deserialize)]
pub(crate) struct ExtractedB3Doc {
    pub(crate) abs_path: String,
    pub(crate) content_blake3: String,
    pub(crate) filename: String,
    pub(crate) folder_path: String,
    pub(crate) geo_provenance: String,
    pub(crate) header: String,
    pub(crate) body: String,
    pub(crate) badge: String,
    pub(crate) was_fast_doc: bool,
    pub(crate) was_ocr_pdf: bool,
    pub(crate) was_dual_doc_photo: bool,
    pub(crate) was_visual_photo: bool,
    pub(crate) was_geocoded: bool,
    pub(crate) had_provenance: bool,
    /// Content date (`YYYY-MM-DD`): page-1/OCR date for docs, EXIF `DateTimeOriginal` for photos.
    pub(crate) event_date: Option<String>,
    /// File-system `mtime` as `YYYY-MM-DD` (the naive, often copy-corrupted date; `S5` ablation).
    pub(crate) mtime_date: Option<String>,
    /// Place tokens only (offline geocoder / download domain) for the geo prior.
    pub(crate) place_tokens: String,
}

/// One file as read by an earlier build. Same path, mtime and size = same content, so the next
/// build takes the text from here instead of parsing or running OCR again (FEL-240).
#[derive(Serialize, Deserialize)]
pub(crate) struct KnownFile {
    pub(crate) mtime_ns: u64,
    pub(crate) size: u64,
    /// `None`: blocked by the content secret guard.
    pub(crate) doc: Option<Box<ExtractedB3Doc>>,
}

/// Bump whenever extraction yields different text, badges or dates, so old entries are not reused.
pub(crate) const EXTRACTION_VERSION: u32 = 1;

/// `(abs_path, mtime_ns, size)` of a file on disk.
pub(crate) type FileStamp = (String, u64, u64);

#[derive(Default)]
pub(crate) struct Extraction {
    pub(crate) outcomes: Vec<FileProcessOutcome>,
    /// Parallel to `outcomes`.
    pub(crate) stamps: Vec<FileStamp>,
    pub(crate) blocked: usize,
    /// How many outcomes came from `known`.
    pub(crate) reused: usize,
}

#[derive(Clone)]
pub(crate) enum FileProcessOutcome {
    Indexed(Box<ExtractedB3Doc>),
    BlockedSecret,
    SkippedCloudStub,
    Ignored,
}

pub struct B3FulltextIndex {
    index: Index,
    reader: IndexReader,
    f_abs_path: Field,
    f_blake3: Field,
    f_filename_display: Field,
    f_badge_stored: Field,
    f_filename_exact: Field,
    f_filename: Field,
    f_folder_path: Field,
    f_geo_provenance: Field,
    f_header: Field,
    f_body: Field,
    metrics: B3BuildMetrics,
}

impl B3FulltextIndex {
    /// Builds the `B3` Multi-Field BM25F index over `corpus_root` using `workspace_root` to load
    /// the pinned offline `GeoNames cities15000` K-D-Tree. The index lives in RAM; with `persist`
    /// it is also written to that one file, sealed with the index key (FEL-226).
    pub fn build_for_corpus(
        corpus_root: &Path,
        workspace_root: &Path,
        persist: Option<(&Path, &IndexKey)>,
    ) -> Result<Self> {
        let canonical_root = std::fs::canonicalize(corpus_root)
            .with_context(|| format!("Failed to canonicalize {}", corpus_root.display()))?;
        let t0 = Instant::now();
        let x = extract_corpus_docs(&canonical_root, workspace_root, &HashMap::new())?;
        Self::build_from_outcomes(x.outcomes, x.blocked, persist, t0)
    }

    /// Commits already-extracted documents (shared with the hybrid `S4`/`S5` stages).
    pub(crate) fn build_from_outcomes(
        outcomes: Vec<FileProcessOutcome>,
        mut blocked_secrets: usize,
        persist: Option<(&Path, &IndexKey)>,
        t0: Instant,
    ) -> Result<Self> {
        let mut sb = Schema::builder();
        let exact_opts = TextFieldIndexing::default()
            .set_tokenizer(TOK_EXACT_ID)
            .set_index_option(IndexRecordOption::WithFreqsAndPositions);
        let text_opts = TextFieldIndexing::default()
            .set_tokenizer(TOK_MULTILINGUAL_INDEX)
            .set_index_option(IndexRecordOption::WithFreqsAndPositions);

        let f_abs_path = sb.add_text_field("abs_path", STRING | STORED);
        let f_blake3 = sb.add_text_field("content_blake3", STRING | STORED);
        let f_filename_display = sb.add_text_field("filename_display", STORED);
        let f_badge_stored = sb.add_text_field("badge_stored", STORED);

        let f_filename_exact = sb.add_text_field(
            "filename_exact",
            TextOptions::default().set_indexing_options(exact_opts),
        );
        let f_filename = sb.add_text_field(
            "filename",
            TextOptions::default().set_indexing_options(text_opts.clone()),
        );
        let f_folder_path = sb.add_text_field(
            "folder_path",
            TextOptions::default().set_indexing_options(text_opts.clone()),
        );
        let f_geo_provenance = sb.add_text_field(
            "geo_provenance",
            TextOptions::default().set_indexing_options(text_opts.clone()),
        );
        let f_header = sb.add_text_field(
            "header",
            TextOptions::default().set_indexing_options(text_opts.clone()),
        );
        let f_body = sb.add_text_field(
            "body",
            TextOptions::default().set_indexing_options(text_opts),
        );

        let schema = sb.build();
        // In RAM, never a plaintext temp dir: eval over eval/personal would leave private text there.
        let ram = RamDirectory::create();
        let index = Index::create(ram.clone(), schema, IndexSettings::default())?;
        register_tokenizers(&index);

        // 3. Commit non-secret documents to Tantivy
        let mut writer = index.writer(48 * 1024 * 1024)?;
        let mut indexed_files = 0usize;
        let mut parsed_fast_docs = 0usize;
        let mut ocr_scanned_pdfs = 0usize;
        let mut dual_indexed_doc_photos = 0usize;
        let mut visual_only_photos = 0usize;
        let mut geocoded_photos = 0usize;
        let mut provenance_files = 0usize;
        let mut skipped_cloud_stubs = 0usize;

        for outcome in outcomes {
            match outcome {
                FileProcessOutcome::BlockedSecret => blocked_secrets += 1,
                FileProcessOutcome::SkippedCloudStub => skipped_cloud_stubs += 1,
                FileProcessOutcome::Ignored => {}
                FileProcessOutcome::Indexed(d) => {
                    indexed_files += 1;
                    if d.was_fast_doc {
                        parsed_fast_docs += 1;
                    }
                    if d.was_ocr_pdf {
                        ocr_scanned_pdfs += 1;
                    }
                    if d.was_dual_doc_photo {
                        dual_indexed_doc_photos += 1;
                    }
                    if d.was_visual_photo {
                        visual_only_photos += 1;
                    }
                    if d.was_geocoded {
                        geocoded_photos += 1;
                    }
                    if d.had_provenance {
                        provenance_files += 1;
                    }

                    writer.add_document(doc!(
                        f_abs_path => d.abs_path,
                        f_blake3 => d.content_blake3,
                        f_filename_display => d.filename.clone(),
                        f_badge_stored => d.badge,
                        f_filename_exact => d.filename.clone(),
                        f_filename => d.filename,
                        f_folder_path => d.folder_path,
                        f_geo_provenance => d.geo_provenance,
                        f_header => d.header,
                        f_body => d.body,
                    ))?;
                }
            }
        }

        writer.commit()?;
        // Merges after the commit rewrite segments; wait so the snapshot below is consistent.
        writer.wait_merging_threads()?;
        let elapsed_secs = t0.elapsed().as_secs_f64().max(1e-6);
        let disk_bytes = ram.total_mem_usage() as u64;
        let peak_ram_mib = current_memory_footprint_bytes().map(|b| b as f64 / (1024.0 * 1024.0));

        let reader = index
            .reader_builder()
            .reload_policy(ReloadPolicy::Manual)
            .try_into()?;

        let total_photos = dual_indexed_doc_photos + visual_only_photos;
        let metrics = B3BuildMetrics {
            indexed_files,
            parsed_fast_docs,
            ocr_scanned_pdfs,
            dual_indexed_doc_photos,
            visual_only_photos,
            geocoded_photos,
            provenance_files,
            blocked_secrets,
            skipped_cloud_stubs,
            elapsed_secs,
            docs_per_min: (indexed_files as f64) * 60.0 / elapsed_secs,
            photos_per_min: (total_photos > 0)
                .then(|| (total_photos as f64) * 60.0 / elapsed_secs),
            index_disk_bytes: disk_bytes,
            kb_per_file: if indexed_files > 0 {
                (disk_bytes as f64 / 1024.0) / (indexed_files as f64)
            } else {
                0.0
            },
            peak_ram_mib,
        };
        if let Some((file, key)) = persist {
            let mut files = vec![(B3_METRICS_FILE.to_string(), serde_json::to_vec(&metrics)?)];
            let mut names: Vec<PathBuf> = index.directory().list_managed_files().into_iter().collect();
            names.push(PathBuf::from("meta.json"));
            for name in names {
                if ram.exists(&name)? {
                    files.push((name.to_string_lossy().into_owned(), ram.atomic_read(&name)?));
                }
            }
            key.write_file(file, &pack_files(&files))?;
        }

        Ok(Self {
            index,
            reader,
            f_abs_path,
            f_blake3,
            f_filename_display,
            f_badge_stored,
            f_filename_exact,
            f_filename,
            f_folder_path,
            f_geo_provenance,
            f_header,
            f_body,
            metrics,
        })
    }

    /// Re-opens a B3 index persisted via `build_from_outcomes(.., Some((file, key)), ..)`; it is
    /// decrypted completely into RAM.
    pub(crate) fn open(file: &Path, key: &IndexKey) -> Result<Self> {
        let ram = RamDirectory::create();
        for (name, data) in unpack_files(&key.read_file(file)?)? {
            ram.atomic_write(Path::new(name), data)?;
        }
        let index = Index::open(ram.clone()).with_context(|| format!("Failed to open B3 index {}", file.display()))?;
        register_tokenizers(&index);
        let schema = index.schema();
        let f = |name: &str| schema.get_field(name).with_context(|| format!("B3 field {name}"));
        let metrics: B3BuildMetrics =
            serde_json::from_slice(&ram.atomic_read(Path::new(B3_METRICS_FILE))?)?;
        let reader = index
            .reader_builder()
            .reload_policy(ReloadPolicy::Manual)
            .try_into()?;
        Ok(Self {
            f_abs_path: f("abs_path")?,
            f_blake3: f("content_blake3")?,
            f_filename_display: f("filename_display")?,
            f_badge_stored: f("badge_stored")?,
            f_filename_exact: f("filename_exact")?,
            f_filename: f("filename")?,
            f_folder_path: f("folder_path")?,
            f_geo_provenance: f("geo_provenance")?,
            f_header: f("header")?,
            f_body: f("body")?,
            index,
            reader,
            metrics,
        })
    }

    pub fn build_metrics(&self) -> &B3BuildMetrics {
        &self.metrics
    }

    pub fn search(&self, raw_query: &str, top_k: usize) -> Result<Vec<SearchResultHit>> {
        self.search_in(raw_query, top_k, &[])
    }

    /// `folders`: absolute folder paths (subfolders included) as a hard filter; empty = everywhere.
    /// The filter scores 0, so BM25 scores (and with them the fusion calibration) stay unchanged.
    pub fn search_in(&self, raw_query: &str, top_k: usize, folders: &[String]) -> Result<Vec<SearchResultHit>> {
        let sanitized = sanitize_query_for_bm25f(raw_query);
        if sanitized.is_empty() {
            return Ok(Vec::new());
        }

        let mut parser = QueryParser::for_index(
            &self.index,
            vec![
                self.f_filename_exact,
                self.f_filename,
                self.f_folder_path,
                self.f_geo_provenance,
                self.f_header,
                self.f_body,
            ],
        );
        // Exact PLAN.md §3.3 Multi-Field BM25F boosts:
        parser.set_field_boost(self.f_filename_exact, 5.0);
        parser.set_field_boost(self.f_filename, 3.0);
        parser.set_field_boost(self.f_folder_path, 1.5);
        parser.set_field_boost(self.f_geo_provenance, 2.0);
        parser.set_field_boost(self.f_header, 2.0);
        parser.set_field_boost(self.f_body, 1.0);

        let (mut query, _errs) = parser.parse_query_lenient(&sanitized);
        if !folders.is_empty() {
            let in_scope: Vec<(Occur, Box<dyn Query>)> =
                folders.iter().map(|f| (Occur::Should, folder_range(f))).collect();
            query = Box::new(BooleanQuery::new(vec![
                (Occur::Must, query),
                (Occur::Must, Box::new(ConstScoreQuery::new(Box::new(BooleanQuery::new(in_scope)), 0.0))),
            ]));
        }
        let searcher = self.reader.searcher();
        let top_docs = searcher.search(&query, &TopDocs::with_limit(top_k))?;

        let mut hits = Vec::with_capacity(top_docs.len());
        for (score, addr) in top_docs {
            let doc: TantivyDocument = searcher.doc(addr)?;
            let abs_path = doc
                .get_first(self.f_abs_path)
                .and_then(|v| v.as_str())
                .unwrap_or_default();
            let content_blake3 = doc
                .get_first(self.f_blake3)
                .and_then(|v| v.as_str())
                .unwrap_or_default()
                .to_string();
            let filename = doc
                .get_first(self.f_filename_display)
                .and_then(|v| v.as_str())
                .unwrap_or_default()
                .to_string();
            let badge = doc
                .get_first(self.f_badge_stored)
                .and_then(|v| v.as_str())
                .unwrap_or("B3 BM25F")
                .to_string();

            hits.push(SearchResultHit {
                abs_path: PathBuf::from(abs_path),
                content_blake3,
                filename,
                score,
                badge,
            });
        }
        Ok(hits)
    }
}

/// All stored `abs_path`s below `folder`: the byte range `[folder/, folder0)` (`0` follows `/`,
/// `]` follows `\\`), so `/Fotos` never matches `/Fotos2`.
fn folder_range(folder: &str) -> Box<dyn Query> {
    let sep = std::path::MAIN_SEPARATOR;
    let lo = if folder.ends_with(sep) { folder.to_string() } else { format!("{folder}{sep}") };
    let hi = format!("{}{}", &lo[..lo.len() - sep.len_utf8()], char::from(sep as u8 + 1));
    Box::new(RangeQuery::new_str_bounds(
        "abs_path".to_string(),
        std::ops::Bound::Included(lo.as_str()),
        std::ops::Bound::Excluded(hi.as_str()),
    ))
}

/// Walks `canonical_root` (pruning + path secret guard) and runs the shared B3 extraction
/// (fast-path parse, OCR escalation, EXIF-geo, provenance, content secret guard) on a throttled
/// background pool. Shared by `B3` (BM25F) and the dense `S1`–`S3` stages so all stages see
/// byte-identical text. Returns the outcomes plus the number of path-blocked secrets.
pub(crate) fn extract_corpus_docs(
    canonical_root: &Path,
    workspace_root: &Path,
    known: &HashMap<String, KnownFile>,
) -> Result<Extraction> {
    let geocoder = OfflineGeoResolver::load_from_workspace(workspace_root)?;
    let ocr_engine = default_ocr_engine();
    let prov_reader = default_provenance_reader();
    // 1. Collect candidate files (pruning excluded & secret dirs immediately)
    let mut candidates: Vec<(PathBuf, FileStamp)> = Vec::new();
    let mut unreadable: Vec<PathBuf> = Vec::new();
    let mut blocked_secrets = 0usize;
    let mut stack = vec![canonical_root.to_path_buf()];

    while let Some(dir) = stack.pop() {
        let Some(rd) = read_dir_or_warn(&dir) else {
            // Still there but locked, e.g. this process lacks Full Disk Access: an update keeps what
            // an earlier build could read instead of dropping it from the index.
            if std::fs::symlink_metadata(&dir).is_ok() {
                unreadable.push(dir);
            }
            continue;
        };
        let mut children: Vec<PathBuf> = rd.filter_map(|e| e.ok().map(|x| x.path())).collect();
        children.sort();
        for path in children {
            let name = path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            if matches!(name.as_str(), ".DS_Store" | "Thumbs.db") {
                continue;
            }
            let Ok(meta) = std::fs::symlink_metadata(&path) else {
                continue;
            };
            if meta.file_type().is_symlink() {
                continue;
            }
            if meta.is_dir() {
                if should_prune_directory(&path) {
                    continue;
                }
                if classify_secret_path(&path).is_some() {
                    blocked_secrets += 1;
                    continue;
                }
                stack.push(path);
            } else if meta.is_file() {
                if is_excluded_binary_artifact(&path) {
                    continue;
                }
                if classify_secret_path(&path).is_some() {
                    blocked_secrets += 1;
                    continue;
                }
                let mtime_ns = meta
                    .modified()
                    .ok()
                    .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                    .map_or(0, |d| d.as_nanos() as u64);
                let stamp = (path.to_string_lossy().into_owned(), mtime_ns, meta.len());
                candidates.push((path, stamp));
            }
        }
    }

    for (abs, k) in known {
        if unreadable.iter().any(|dir| Path::new(abs).starts_with(dir)) {
            candidates.push((abs.into(), (abs.clone(), k.mtime_ns, k.size)));
        }
    }

    // 2. Bounded background-QoS thread pool (throttled on battery power per AGENTS.md Rule 6)
    let worker_threads = if is_on_battery_power() { 2 } else { 4 };
    let pool = rayon::ThreadPoolBuilder::new()
        .num_threads(worker_threads)
        .start_handler(|_| {
            let _ = enter_background_indexing_mode();
        })
        .build()?;

    let results: Vec<(FileProcessOutcome, bool)> = pool.install(|| {
        candidates
            .par_iter()
            .map(|(path, (abs, mtime_ns, size))| {
                // An mtime of 0 means "unknown", never "unchanged".
                if let Some(k) = known.get(abs).filter(|k| *mtime_ns != 0 && (k.mtime_ns, k.size) == (*mtime_ns, *size)) {
                    let outcome = k.doc.clone().map_or(FileProcessOutcome::BlockedSecret, |mut d| {
                        d.folder_path = relative_folder(path, canonical_root); // the roots may have changed
                        FileProcessOutcome::Indexed(d)
                    });
                    return (outcome, true);
                }
                let outcome = process_single_file_for_b3(
                    path,
                    canonical_root,
                    &geocoder,
                    ocr_engine.as_ref(),
                    prov_reader.as_ref(),
                );
                (outcome, false)
            })
            .collect()
    });
    let reused = results.iter().filter(|(_, known)| *known).count();
    Ok(Extraction {
        outcomes: results.into_iter().map(|(o, _)| o).collect(),
        stamps: candidates.into_iter().map(|(_, stamp)| stamp).collect(),
        blocked: blocked_secrets,
        reused,
    })
}

/// Folder of `path` relative to its index root, always with `/`.
fn relative_folder(path: &Path, canonical_root: &Path) -> String {
    let rel = path.strip_prefix(canonical_root).unwrap_or(path).to_string_lossy().replace('\\', "/");
    Path::new(&rel).parent().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default()
}

fn process_single_file_for_b3(
    path: &Path,
    canonical_root: &Path,
    geocoder: &OfflineGeoResolver,
    ocr_engine: &dyn OcrEngine,
    prov_reader: &dyn ProvenanceReader,
) -> FileProcessOutcome {
    let modality = classify_modality(path);
    let is_hidden = path
        .file_name()
        .is_some_and(|n| n.to_string_lossy().starts_with('.'));
    if modality == FileModality::Unsupported && is_hidden {
        return FileProcessOutcome::Ignored;
    }

    let Ok(prov) = prov_reader.inspect(path) else {
        return FileProcessOutcome::Ignored;
    };
    if prov.cloud_state.is_cloud_stub() {
        return FileProcessOutcome::SkippedCloudStub;
    }

    let Ok((b3, _size)) = compute_file_blake3_hex(path) else {
        return FileProcessOutcome::Ignored;
    };

    let filename = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let folder_path = relative_folder(path, canonical_root);

    let had_provenance = prov.origin_domain.is_some() || !prov.where_from_urls.is_empty();
    let mut geo_prov_parts: Vec<String> = Vec::new();
    if had_provenance {
        geo_prov_parts.push(provenance_domain_tokens(
            prov.origin_domain.as_deref(),
            &prov.where_from_urls,
        ));
    }
    let mut place_tokens = geo_prov_parts.first().cloned().unwrap_or_default();
    let mtime_date = std::fs::metadata(path)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| unix_secs_to_ymd(d.as_secs() as i64));

    match modality {
        FileModality::FastPathDocument | FileModality::PdfDocument => {
            let Ok(mut parsed) = parse_fast_path_document(path) else {
                return FileProcessOutcome::Ignored;
            };

            let mut was_ocr_pdf = false;
            if modality == FileModality::PdfDocument && parsed.needs_ocr_escalation {
                let needed_pages: Vec<u32> = parsed
                    .pages
                    .iter()
                    .filter(|p| p.needs_ocr)
                    .map(|p| p.page_number)
                    .collect();
                if let Ok(ocr_out) = ocr_engine.recognize_pdf_pages(path, &needed_pages) {
                    if !ocr_out.full_text.trim().is_empty() {
                        was_ocr_pdf = true;
                        if parsed.full_text.trim().is_empty() {
                            parsed.full_text = ocr_out.full_text.clone();
                        } else {
                            parsed.full_text.push_str("\n\n");
                            parsed.full_text.push_str(&ocr_out.full_text);
                        }
                        parsed.language =
                            detect_language_deterministic(&parsed.full_text).to_string();
                        if parsed.event_date.is_none() {
                            parsed.event_date =
                                extract_content_event_date(&ocr_out.full_text, None);
                        }
                        let ocr_page = ParsedPage {
                            page_number: needed_pages.first().copied().unwrap_or(1),
                            text: parsed.full_text.clone(),
                            alphanum_chars: parsed.full_text.len(),
                            needs_ocr: false,
                        };
                        let (hdr, _) = build_identity_header_and_chunks(
                            &[ocr_page],
                            &parsed.language,
                            parsed.event_date.as_deref(),
                        );
                        parsed.identity_header = hdr;
                    }
                }
            }

            // Layer-2 Content Secret Check (covers both Fast-Path and OCR'd text!)
            if scan_text_for_secrets(&parsed.full_text).is_some() {
                return FileProcessOutcome::BlockedSecret;
            }

            let mut header_text = parsed.identity_header.clone();
            if let Some(ed) = &parsed.event_date {
                let t_toks = temporal_date_tokens(ed, None);
                header_text.push(' ');
                header_text.push_str(&t_toks);
                geo_prov_parts.push(t_toks);
            }

            let badge = format!(
                "{} · {} · {}",
                if was_ocr_pdf { "OCR-PDF" } else { "Dok" },
                parsed.language.to_uppercase(),
                parsed.event_date.as_deref().unwrap_or("o. Datum")
            );

            FileProcessOutcome::Indexed(Box::new(ExtractedB3Doc {
                abs_path: path.to_string_lossy().into_owned(),
                content_blake3: b3,
                filename,
                folder_path,
                geo_provenance: geo_prov_parts.join(" "),
                header: header_text,
                body: parsed.full_text,
                badge,
                was_fast_doc: !was_ocr_pdf,
                was_ocr_pdf,
                was_dual_doc_photo: false,
                was_visual_photo: false,
                was_geocoded: false,
                had_provenance,
                event_date: parsed.event_date,
                mtime_date,
                place_tokens,
            }))
        }

        FileModality::ImageOrPhoto => {
            let mut was_geocoded = false;
            let mut geo_badge_parts: Vec<String> = Vec::new();
            let exif_opt = read_fast_exif(path);

            if let Some(ex) = &exif_opt {
                if let (Some(lat), Some(lon)) = (ex.gps_lat, ex.gps_lon) {
                    if let Some(resolved) = geocoder.resolve(lat, lon) {
                        was_geocoded = true;
                        geo_badge_parts.push(resolved.display_label);
                        place_tokens.push(' ');
                        place_tokens.push_str(&resolved.search_tokens);
                        geo_prov_parts.push(resolved.search_tokens);
                    }
                }
                if let Some(dt_iso) = &ex.date_iso {
                    geo_badge_parts.push(dt_iso.clone());
                    geo_prov_parts.push(temporal_date_tokens(dt_iso, ex.gps_lat));
                }
                let raw_exif = ex.to_b2_metadata_text();
                if !raw_exif.is_empty() {
                    geo_prov_parts.push(raw_exif);
                }
            }

            // Stage-2 Fast-Gated Native OCR: dual-index if `>= 10` words (`PLAN.md` §3.2)
            let mut header_text = String::new();
            let mut body_text = String::new();
            let mut was_dual_doc_photo = false;

            if let Ok(ocr_out) = ocr_engine.recognize_image(path) {
                if !ocr_out.full_text.is_empty()
                    && scan_text_for_secrets(&ocr_out.full_text).is_some()
                {
                    return FileProcessOutcome::BlockedSecret;
                }
                if ocr_out.word_count >= DUAL_INDEX_MIN_OCR_WORDS {
                    was_dual_doc_photo = true;
                    let lang = detect_language_deterministic(&ocr_out.full_text);
                    let ev_date = extract_content_event_date(
                        &ocr_out.full_text,
                        exif_opt.as_ref().and_then(|e| e.date_iso.as_deref()),
                    );
                    let page = ParsedPage {
                        page_number: 1,
                        text: ocr_out.full_text.clone(),
                        alphanum_chars: ocr_out.full_text.len(),
                        needs_ocr: false,
                    };
                    let (hdr, _) =
                        build_identity_header_and_chunks(&[page], lang, ev_date.as_deref());
                    header_text = hdr;
                    if let Some(ed) = &ev_date {
                        let t_toks = temporal_date_tokens(ed, None);
                        header_text.push(' ');
                        header_text.push_str(&t_toks);
                        geo_prov_parts.push(t_toks);
                    }
                    body_text = ocr_out.full_text;
                }
            }

            let badge = if geo_badge_parts.is_empty() {
                if was_dual_doc_photo {
                    "Dok-Foto (OCR)".to_string()
                } else {
                    "Foto".to_string()
                }
            } else {
                format!(
                    "{} · {}",
                    if was_dual_doc_photo { "Dok-Foto" } else { "Foto" },
                    geo_badge_parts.join(" · ")
                )
            };

            FileProcessOutcome::Indexed(Box::new(ExtractedB3Doc {
                abs_path: path.to_string_lossy().into_owned(),
                content_blake3: b3,
                filename,
                folder_path,
                geo_provenance: geo_prov_parts.join(" "),
                header: header_text,
                body: body_text,
                badge,
                was_fast_doc: false,
                was_ocr_pdf: false,
                was_dual_doc_photo,
                was_visual_photo: !was_dual_doc_photo,
                was_geocoded,
                had_provenance,
                event_date: exif_opt
                    .as_ref()
                    .and_then(|e| e.date_iso.as_deref())
                    .map(|d| d.chars().take(10).collect()),
                mtime_date,
                place_tokens,
            }))
        }

        // Unknown formats (.pbix, .zip, .key, .doc …): never parsed, but findable by name/folder.
        FileModality::Unsupported => {
            let ext = path
                .extension()
                .map(|e| e.to_string_lossy().to_uppercase())
                .unwrap_or_else(|| "Datei".to_string());
            FileProcessOutcome::Indexed(Box::new(ExtractedB3Doc {
                abs_path: path.to_string_lossy().into_owned(),
                content_blake3: b3,
                filename,
                folder_path,
                geo_provenance: geo_prov_parts.join(" "),
                header: String::new(),
                body: String::new(),
                badge: format!("{ext} · nur Name"),
                was_fast_doc: false,
                was_ocr_pdf: false,
                was_dual_doc_photo: false,
                was_visual_photo: false,
                was_geocoded: false,
                had_provenance,
                event_date: None,
                mtime_date,
                place_tokens,
            }))
        }
    }
}

fn register_tokenizers(index: &Index) {
    index.tokenizers().register(TOK_EXACT_ID, ExactIdTokenizer);
    index.tokenizers().register(
        TOK_MULTILINGUAL_INDEX,
        MultilingualFulltextTokenizer {
            expand_german_digraphs: true,
        },
    );
    index.tokenizers().register(
        TOK_MULTILINGUAL_QUERY,
        MultilingualFulltextTokenizer {
            expand_german_digraphs: false,
        },
    );
}

fn sanitize_query_for_bm25f(raw: &str) -> String {
    raw.chars()
        .map(|c| {
            if c.is_alphanumeric() || matches!(c, ' ' | '.' | '_' | '-') {
                c
            } else {
                ' '
            }
        })
        .collect::<String>()
        .split_whitespace()
        .map(|tok| tok.trim_start_matches('-'))
        .filter(|tok| !tok.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

/// Several files in one buffer: `[u32 name len][name][u64 data len][data]` per file.
fn pack_files(files: &[(String, Vec<u8>)]) -> Vec<u8> {
    let mut out = Vec::with_capacity(files.iter().map(|(n, d)| 12 + n.len() + d.len()).sum());
    for (name, data) in files {
        out.extend_from_slice(&(name.len() as u32).to_le_bytes());
        out.extend_from_slice(name.as_bytes());
        out.extend_from_slice(&(data.len() as u64).to_le_bytes());
        out.extend_from_slice(data);
    }
    out
}

fn unpack_files(mut buf: &[u8]) -> Result<Vec<(&str, &[u8])>> {
    fn take<'a>(buf: &mut &'a [u8], n: usize) -> Result<&'a [u8]> {
        anyhow::ensure!(buf.len() >= n, "truncated index bundle");
        let (head, rest) = buf.split_at(n);
        *buf = rest;
        Ok(head)
    }
    let mut out = Vec::new();
    while !buf.is_empty() {
        let n = u32::from_le_bytes(take(&mut buf, 4)?.try_into()?) as usize;
        let name = std::str::from_utf8(take(&mut buf, n)?)?;
        let len = usize::try_from(u64::from_le_bytes(take(&mut buf, 8)?.try_into()?))?;
        out.push((name, take(&mut buf, len)?));
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(unix)]
    #[test]
    fn an_update_keeps_files_in_a_folder_it_may_not_read() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let root = std::fs::canonicalize(dir.path()).unwrap();
        let locked = root.join("Mediathek");
        std::fs::create_dir(&locked).unwrap();
        std::fs::write(locked.join("a.txt"), "Hund im Schnee").unwrap();
        std::fs::write(root.join("b.txt"), "Rechnung").unwrap();
        let repo_root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
        let first = extract_corpus_docs(&root, &repo_root, &HashMap::new()).unwrap();
        let known: HashMap<String, KnownFile> = first
            .stamps
            .into_iter()
            .zip(first.outcomes)
            .map(|((path, mtime_ns, size), o)| {
                let FileProcessOutcome::Indexed(d) = o else { panic!("indexed") };
                (path, KnownFile { mtime_ns, size, doc: Some(d) })
            })
            .collect();

        std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o000)).unwrap();
        let locked_run = extract_corpus_docs(&root, &repo_root, &known).unwrap();
        std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o700)).unwrap();
        assert_eq!((locked_run.outcomes.len(), locked_run.reused), (2, 2));

        std::fs::remove_dir_all(&locked).unwrap();
        assert_eq!(extract_corpus_docs(&root, &repo_root, &known).unwrap().outcomes.len(), 1, "deleted is deleted");
    }

    #[test]
    fn b3_folder_scope_is_a_hard_filter_and_keeps_scores() {
        let dir = tempfile::tempdir().unwrap();
        for (folder, file) in [("Fotos", "a.txt"), ("Fotos/2019", "b.txt"), ("Fotos2", "c.txt"), ("Andere", "d.txt")] {
            std::fs::create_dir_all(dir.path().join(folder)).unwrap();
            std::fs::write(dir.path().join(folder).join(file), "Hund im Schnee am Kreuzeck").unwrap();
        }
        let repo_root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
        let idx = B3FulltextIndex::build_for_corpus(dir.path(), &repo_root, None).unwrap();
        let root = std::fs::canonicalize(dir.path()).unwrap();
        let fotos = root.join("Fotos").to_string_lossy().into_owned();

        let all = idx.search("Hund Schnee", 10).unwrap();
        assert_eq!(all.len(), 4);
        let mut scoped: Vec<_> = idx.search_in("Hund Schnee", 10, &[fotos.clone()]).unwrap();
        scoped.sort_by(|a, b| a.filename.cmp(&b.filename));
        let names: Vec<_> = scoped.iter().map(|h| h.filename.as_str()).collect();
        assert_eq!(names, ["a.txt", "b.txt"], "subfolders in, `Fotos2` and other folders out");
        for h in &scoped {
            let unscoped = all.iter().find(|x| x.abs_path == h.abs_path).unwrap();
            assert_eq!(h.score, unscoped.score, "the filter must not change BM25 scores");
        }
        let with_sep = format!("{fotos}{}", std::path::MAIN_SEPARATOR);
        assert_eq!(idx.search_in("Hund Schnee", 10, &[with_sep]).unwrap().len(), 2);
        assert!(idx.search_in("Hund Schnee", 10, &[root.join("Leer").to_string_lossy().into_owned()]).unwrap().is_empty());
    }

    #[test]
    fn b3_matches_german_umlaut_against_ascii_digraph_and_vice_versa() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(
            dir.path().join("bescheid_a.txt"),
            "FINANZAMT MUENCHEN - EINKOMMENSTEUERBESCHEID UND BUERGSCHAFTSURKUNDE 2019",
        )
        .unwrap();
        std::fs::write(
            dir.path().join("praxis_b.txt"),
            "Zahnarztpraxis München - Kostenvoranschlag für Hausgeräte",
        )
        .unwrap();

        let repo_root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .unwrap()
            .parent()
            .unwrap()
            .to_path_buf();

        let idx = B3FulltextIndex::build_for_corpus(dir.path(), &repo_root, None).unwrap();

        let r1 = idx.search("München Bürgschaftsurkunde", 5).unwrap();
        assert_eq!(r1[0].filename, "bescheid_a.txt");

        let r2 = idx.search("Muenchen Hausgeraete", 5).unwrap();
        assert_eq!(r2[0].filename, "praxis_b.txt");
    }

    #[test]
    fn b3_finds_notebook_sources_and_unknown_formats_by_name() {
        let dir = tempfile::tempdir().unwrap();
        let nb = r##"{"cells":[{"cell_type":"markdown","source":["# Walmart Umsatzprognose\n"]},
            {"cell_type":"code","source":"df = load()","outputs":[{"data":{"image/png":"iVBORw0KGgoAAAANSUhEUgAA"}}]}]}"##;
        std::fs::write(dir.path().join("analysis.ipynb"), nb).unwrap();
        std::fs::write(dir.path().join("Energiemonitor_Dashboard.pbix"), [0u8, 1, 2, 3]).unwrap();
        std::fs::write(dir.path().join(".hidden.tmp"), "x").unwrap();
        let repo_root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
        let idx = B3FulltextIndex::build_for_corpus(dir.path(), &repo_root, None).unwrap();

        assert_eq!(idx.search("Walmart Umsatzprognose", 5).unwrap()[0].filename, "analysis.ipynb");
        assert!(idx.search("iVBORw0KGgoAAAANSUhEUgAA", 5).unwrap().is_empty());
        let pb = idx.search("Energiemonitor Dashboard", 5).unwrap();
        assert_eq!(pb[0].filename, "Energiemonitor_Dashboard.pbix");
        assert_eq!(idx.build_metrics().indexed_files, 2);
    }
}
