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

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

use anyhow::{Context, Result};
use lailaps_core::{compute_file_blake3_hex, IndexKey};
use lailaps_os::{
    current_memory_footprint_bytes, default_ocr_engine, default_provenance_reader,
    enter_background_indexing_mode, is_network_path, is_on_battery_power, OcrEngine, ProvenanceReader,
};
use lailaps_search::{
    ascii_fold_lowercase, is_stopword, provenance_domain_tokens, read_fast_exif,
    temporal_date_tokens, OfflineGeoResolver, SearchResultHit,
};
use lailaps_search::priors::unix_secs_to_ymd;
use rayon::prelude::*;
use serde::{Deserialize, Serialize};
use tantivy::collector::{Count, DocSetCollector, TopDocs};
use tantivy::query::{BooleanQuery, BoostQuery, ConstScoreQuery, DisjunctionMaxQuery, Occur, Query, QueryParser, RangeQuery, RegexQuery};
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
    /// Images and PDFs whose text recognition failed (an image without text is no failure).
    #[serde(default)]
    pub ocr_failures: usize,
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
    /// Not tried again until the file changes or `build --full`: a file that stays broken would
    /// otherwise make every update write a new index, and the daemon start the next update.
    #[serde(default)]
    pub(crate) ocr_failed: bool,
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
    /// Could not be read this time, e.g. the connection dropped. Never recorded as read.
    Unreadable,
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
        let mut ocr_failures = 0usize;

        for outcome in outcomes {
            match outcome {
                FileProcessOutcome::BlockedSecret => blocked_secrets += 1,
                FileProcessOutcome::SkippedCloudStub => skipped_cloud_stubs += 1,
                FileProcessOutcome::Unreadable | FileProcessOutcome::Ignored => {}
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
                    if d.ocr_failed {
                        ocr_failures += 1;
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
            ocr_failures,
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
        Ok(self.search_covering(raw_query, "", top_k, folders)?.into_iter().map(|(h, _)| h).collect())
    }

    /// Like [`Self::search_in`], plus how much of `words` each hit contains: 0 … 1, rare words
    /// count more (IDF). Without a word to look for it is 1.
    pub(crate) fn search_covering(
        &self,
        raw_query: &str,
        words: &str,
        top_k: usize,
        folders: &[String],
    ) -> Result<Vec<(SearchResultHit, f32)>> {
        let sanitized = sanitize_query_for_bm25f(raw_query);
        if sanitized.is_empty() {
            return Ok(Vec::new());
        }
        let mut query = self.any_word_query(&sanitized)?;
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

        let n = searcher.num_docs() as f32;
        let mut found = Vec::new();
        for word in split_raw_identifier_parts(&sanitize_query_for_bm25f(words)) {
            if is_stopword(&ascii_fold_lowercase(&word)) {
                continue;
            }
            let docs = searcher.search(&self.any_word_query(&word)?, &DocSetCollector)?;
            let df = docs.len() as f32;
            found.push((((n - df + 0.5) / (df + 0.5)).ln_1p(), docs));
        }
        let all: f32 = found.iter().map(|(idf, _)| idf).sum();

        let mut hits = Vec::with_capacity(top_docs.len());
        for (score, addr) in top_docs {
            let covered: f32 = found.iter().filter(|(_, docs)| docs.contains(&addr)).map(|(idf, _)| idf).sum();
            let share = if all > 0.0 { covered / all } else { 1.0 };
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

            let hit = SearchResultHit {
                abs_path: PathBuf::from(abs_path),
                content_blake3,
                filename,
                score,
                badge,
            };
            hits.push((hit, share));
        }
        Ok(hits)
    }

    /// `query` with, behind each misspelled word, the word that was probably meant: one typo away
    /// and in the most files ("Kucehn" becomes "Kucehn kuchen"). A word that some file contains is
    /// never misspelled; for the others `is_typo(typed, similar)` decides. The typed word stays, in
    /// case that is wrong.
    /// shortcut: one typo per word and never in its first letter, so only that letter's part of the
    /// vocabulary is read on a keystroke.
    pub(crate) fn with_similar_words(&self, query: &str, is_typo: impl Fn(&str, &str) -> Result<bool>) -> Result<String> {
        let searcher = self.reader.searcher();
        let mut out = query.to_string();
        for typed in split_raw_identifier_parts(query) {
            let Some(word) = compound_parts(&typed).pop() else { continue };
            if searcher.search(&self.any_word_query(&word)?, &Count)? > 0 {
                continue;
            }
            let first: String = word.chars().take(1).collect();
            let mut similar: HashMap<String, u32> = HashMap::new();
            for field in [self.f_filename, self.f_folder_path, self.f_geo_provenance, self.f_header, self.f_body] {
                for segment in searcher.segment_readers() {
                    let index = segment.inverted_index(field)?;
                    let mut terms = index.terms().range().ge(first.as_bytes()).into_stream()?;
                    while terms.advance() && terms.key().starts_with(first.as_bytes()) {
                        let Ok(term) = std::str::from_utf8(terms.key()) else { continue };
                        if one_typo_apart(&word, term) {
                            *similar.entry(term.to_string()).or_default() += terms.value().doc_freq;
                        }
                    }
                }
            }
            if let Some((best, _)) = similar.into_iter().max_by(|a, b| a.1.cmp(&b.1).then_with(|| b.0.cmp(&a.0))) {
                if is_typo(&typed, &best)? {
                    out = out.replacen(&typed, &format!("{typed} {best}"), 1);
                }
            }
        }
        Ok(out)
    }

    /// Content hashes of the files that hold a number or code of the query exactly as typed
    /// ("4711-22", "RE-90817"), unless too many do: then it is no code. A year is a time, not a code.
    pub(crate) fn files_with_code(&self, query: &str) -> Result<HashSet<String>> {
        let searcher = self.reader.searcher();
        let mut out = HashSet::new();
        for word in sanitize_query_for_bm25f(query).split_whitespace() {
            let digits = word.chars().filter(char::is_ascii_digit).count();
            let year = word.len() == 4 && digits == 4 && (word.starts_with("19") || word.starts_with("20"));
            if digits < 3 || year {
                continue;
            }
            // The parser turns the parts of one word ("4711", "22") into a phrase.
            let docs = searcher.search(&self.parse(word), &DocSetCollector)?;
            if docs.len() > CODE_MAX_FILES {
                continue;
            }
            for addr in docs {
                let doc: TantivyDocument = searcher.doc(addr)?;
                out.extend(doc.get_first(self.f_blake3).and_then(|v| v.as_str()).map(str::to_string));
            }
        }
        Ok(out)
    }

    /// Files with at least one of the words, in any field.
    fn any_word_query(&self, sanitized: &str) -> Result<Box<dyn Query>> {
        let mut any_of = vec![self.parse(sanitized)];
        for word in compound_parts(sanitized) {
            let inside = RegexQuery::from_pattern(&format!(".*{word}.*"), self.f_filename)?;
            any_of.push(Box::new(BoostQuery::new(Box::new(inside), COMPOUND_SCORE)));
        }
        // The best of them plus a tenth of the rest: BM25 scores above COMPOUND_SCORE hardly move
        // (the fusion is calibrated on them), and the whole word stays ahead of a part.
        Ok(Box::new(DisjunctionMaxQuery::with_tie_breaker(any_of, 0.1)))
    }

    fn parse(&self, sanitized: &str) -> Box<dyn Query> {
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

        parser.parse_query_lenient(sanitized).0
    }
}

/// A number that more files contain does not tell them apart ("100").
const CODE_MAX_FILES: usize = 20;

/// BM25 score for a file name that holds a query word, also inside a longer word. The shipped
/// calibration reads it as p ≈ 0.1: ahead of unrelated files, behind a file named like the query.
const COMPOUND_SCORE: f32 = 40.0;

/// The query words worth looking for inside longer words of a file name ("Kaution" in
/// `Mietkautionsbürgschaft.pdf`). Short ones would hit by chance ("Rad" in "Kamerad").
/// shortcut: file names only; the vocabulary of all texts is too large to scan for every keystroke.
fn compound_parts(query: &str) -> Vec<String> {
    split_raw_identifier_parts(query)
        .iter()
        .map(|w| ascii_fold_lowercase(w))
        .filter(|w| w.chars().count() >= 5 && w.chars().all(char::is_alphabetic) && !is_stopword(w))
        .collect()
}

/// One letter too many, missing or wrong, or two neighbours swapped.
fn one_typo_apart(a: &str, b: &str) -> bool {
    if a.len().abs_diff(b.len()) > char::MAX_LEN_UTF8 {
        return false;
    }
    let (a, b): (Vec<char>, Vec<char>) = (a.chars().collect(), b.chars().collect());
    let head = a.iter().zip(&b).take_while(|(x, y)| x == y).count();
    let (a, b) = (&a[head..], &b[head..]);
    let tail = a.iter().rev().zip(b.iter().rev()).take_while(|(x, y)| x == y).count();
    match (&a[..a.len() - tail], &b[..b.len() - tail]) {
        ([], [_]) | ([_], [] | [_]) => true,
        ([p, q], [r, s]) => p == s && q == r,
        _ => false,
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
    let mut unreadable: HashSet<PathBuf> = HashSet::new();
    let mut blocked_secrets = 0usize;
    let mut stack = vec![canonical_root.to_path_buf()];

    while let Some(dir) = stack.pop() {
        let Some(rd) = read_dir_or_warn(&dir) else {
            // Locked (no Full Disk Access) or a lost connection: an update keeps what an earlier build
            // could read. "Not found" proves nothing, an ejected drive says that too; a folder that is
            // really gone is missing from its parent's listing next time.
            unreadable.insert(dir);
            continue;
        };
        let mut children: Vec<PathBuf> = Vec::new();
        for entry in rd {
            match entry {
                Ok(e) => children.push(e.path()),
                // The listing is incomplete.
                Err(_) => {
                    unreadable.insert(dir.clone());
                }
            }
        }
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
                unreadable.insert(path);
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

    let listed: HashSet<String> = candidates.iter().map(|(_, (abs, ..))| abs.clone()).collect();
    for (abs, k) in known {
        if !listed.contains(abs) && Path::new(abs).ancestors().any(|p| unreadable.contains(p)) {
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

    let results: Vec<(FileProcessOutcome, FileStamp, bool)> = pool.install(|| {
        candidates
            .par_iter()
            .map(|(path, stamp @ (abs, mtime_ns, size))| {
                let reuse = |k: &KnownFile| {
                    let outcome = k.doc.clone().map_or(FileProcessOutcome::BlockedSecret, |mut d| {
                        d.folder_path = relative_folder(path, canonical_root); // the roots may have changed
                        FileProcessOutcome::Indexed(d)
                    });
                    (outcome, (abs.clone(), k.mtime_ns, k.size), true)
                };
                let before = known.get(abs);
                // An mtime of 0 means "unknown", never "unchanged".
                if let Some(k) = before.filter(|k| *mtime_ns != 0 && (k.mtime_ns, k.size) == (*mtime_ns, *size)) {
                    return reuse(k);
                }
                let outcome = process_unless_unreadable(
                    path,
                    canonical_root,
                    &geocoder,
                    ocr_engine.as_ref(),
                    prov_reader.as_ref(),
                );
                match before {
                    // With its old stamp, so the next update tries again.
                    Some(k) if matches!(outcome, FileProcessOutcome::Unreadable) => reuse(k),
                    _ => (outcome, stamp.clone(), false),
                }
            })
            .collect()
    });
    let mut x = Extraction { blocked: blocked_secrets, ..Default::default() };
    for (outcome, stamp, reused) in results {
        x.outcomes.push(outcome);
        x.stamps.push(stamp);
        x.reused += usize::from(reused);
    }
    Ok(x)
}

/// Reads a file; on a network drive only one at a time, followed by a pause as long as the read, so
/// that indexing takes at most half of the line on average.
/// shortcut: one huge file still fills the line while it is read, pause inside the read loop if
/// large videos on a share get in the way.
pub(crate) fn read_gently<T>(on_network: bool, read: impl FnOnce() -> T) -> T {
    static LINE: Mutex<()> = Mutex::new(());
    // Windows counts standby as elapsed time: a read across a night must not pause for a night.
    const MAX_PAUSE: Duration = Duration::from_secs(600);
    if !on_network {
        return read();
    }
    let _one_at_a_time = LINE.lock().unwrap_or_else(PoisonError::into_inner);
    let t = Instant::now();
    let out = read();
    std::thread::sleep(t.elapsed().min(MAX_PAUSE));
    out
}

/// Folder of `path` relative to its index root, always with `/`.
fn relative_folder(path: &Path, canonical_root: &Path) -> String {
    let rel = path.strip_prefix(canonical_root).unwrap_or(path).to_string_lossy().replace('\\', "/");
    Path::new(&rel).parent().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default()
}

/// A connection lost after the hash looks like a scan without text or a photo without text and date.
/// Recorded like that, the file would count as read and never be tried again.
fn process_unless_unreadable(
    path: &Path,
    canonical_root: &Path,
    geocoder: &OfflineGeoResolver,
    ocr_engine: &dyn OcrEngine,
    prov_reader: &dyn ProvenanceReader,
) -> FileProcessOutcome {
    let outcome = process_single_file_for_b3(path, canonical_root, geocoder, ocr_engine, prov_reader);
    if matches!(outcome, FileProcessOutcome::Indexed(_)) && std::fs::File::open(path).is_err() {
        return FileProcessOutcome::Unreadable;
    }
    outcome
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
        return FileProcessOutcome::Unreadable;
    };
    if prov.cloud_state.is_cloud_stub() {
        return FileProcessOutcome::SkippedCloudStub;
    }

    // shortcut: parser and OCR read the file again, normally from the file cache; hand them these
    // bytes if a share turns out not to be cached.
    let Ok((b3, _size)) = read_gently(is_network_path(path), || compute_file_blake3_hex(path)) else {
        return FileProcessOutcome::Unreadable;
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
                let gone = std::fs::File::open(path).is_err();
                return if gone { FileProcessOutcome::Unreadable } else { FileProcessOutcome::Ignored };
            };

            let mut was_ocr_pdf = false;
            let mut ocr_failed = false;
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
                } else {
                    ocr_failed = true;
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
                ocr_failed,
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
            let mut ocr_failed = false;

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
            } else {
                ocr_failed = true;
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
                ocr_failed,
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
                ocr_failed: false,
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

    fn as_known(x: Extraction) -> HashMap<String, KnownFile> {
        x.stamps
            .into_iter()
            .zip(x.outcomes)
            .map(|((path, mtime_ns, size), o)| {
                let FileProcessOutcome::Indexed(d) = o else { panic!("indexed") };
                (path, KnownFile { mtime_ns, size, doc: Some(d) })
            })
            .collect()
    }

    #[test]
    fn a_broken_image_is_counted_and_not_read_again() {
        let dir = tempfile::tempdir().unwrap();
        let root = std::fs::canonicalize(dir.path()).unwrap();
        std::fs::write(root.join("kaputt.png"), "not an image").unwrap();
        image::RgbImage::from_pixel(64, 64, image::Rgb([20, 20, 220])).save(root.join("ohne_text.png")).unwrap();
        std::fs::write(root.join("brief.txt"), "Rechnung Fahrrad").unwrap();
        let repo_root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");

        let first = extract_corpus_docs(&root, &repo_root, &HashMap::new()).unwrap();
        let idx = B3FulltextIndex::build_from_outcomes(first.outcomes.clone(), 0, None, Instant::now()).unwrap();
        assert_eq!((idx.build_metrics().ocr_failures, idx.build_metrics().indexed_files), (1, 3));
        assert_eq!(idx.search("Rechnung", 5).unwrap()[0].filename, "brief.txt");
        assert_eq!(idx.search("kaputt", 5).unwrap()[0].filename, "kaputt.png", "still findable by name");

        // All three count as unchanged (else the daemon updates forever), and the failure stays known.
        let again = extract_corpus_docs(&root, &repo_root, &as_known(first)).unwrap();
        assert_eq!(again.reused, 3);
        let idx = B3FulltextIndex::build_from_outcomes(again.outcomes, 0, None, Instant::now()).unwrap();
        assert_eq!(idx.build_metrics().ocr_failures, 1);
    }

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
        let known = as_known(extract_corpus_docs(&root, &repo_root, &HashMap::new()).unwrap());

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
    fn a_hit_knows_how_much_of_the_query_it_covers() {
        let dir = tempfile::tempdir().unwrap();
        for (name, text) in [("a.txt", "Hund im Schnee"), ("b.txt", "Hund am Strand"), ("c.txt", "Rechnung")] {
            std::fs::write(dir.path().join(name), text).unwrap();
        }
        let repo_root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
        let idx = B3FulltextIndex::build_for_corpus(dir.path(), &repo_root, None).unwrap();
        let shares = |words: &str| {
            let mut v: Vec<_> = idx.search_covering("Hund im Schnee", words, 5, &[]).unwrap();
            v.sort_by(|a, b| a.0.filename.cmp(&b.0.filename));
            v.into_iter().map(|(_, share)| share).collect::<Vec<_>>()
        };
        let all = shares("Hund im Schnee");
        assert_eq!(all[0], 1.0, "stopwords do not count");
        assert!(all[1] > 0.0 && all[1] < 0.5, "the common word is worth less than the rare one");
        assert_eq!(shares(""), [1.0, 1.0]);
    }

    #[test]
    fn a_code_finds_only_the_files_that_hold_it_as_typed() {
        let dir = tempfile::tempdir().unwrap();
        for (name, text) in [
            ("a.txt", "Rechnung Nr. 4711-22 vom Mai 2024"),
            ("b.txt", "Rechnung Nr. 22-4711 vom Mai 2024"),
            ("RE-90817.txt", "Angebot"),
        ] {
            std::fs::write(dir.path().join(name), text).unwrap();
        }
        for i in 0..=CODE_MAX_FILES {
            std::fs::write(dir.path().join(format!("n{i}.txt")), format!("Seite{i} kostet 100 Euro")).unwrap();
        }
        let repo_root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
        let idx = B3FulltextIndex::build_for_corpus(dir.path(), &repo_root, None).unwrap();
        let hash = |name: &str| compute_file_blake3_hex(&dir.path().join(name)).unwrap().0;
        for (query, files) in [
            ("4711-22", vec!["a.txt"]),
            ("Rechnung 4711-22", vec!["a.txt"]),
            ("90817", vec!["RE-90817.txt"]),
            ("4711", vec!["a.txt", "b.txt"]),
            ("4711-23", vec![]),
            ("Rechnung 2024", vec![]),
            ("Seite 22", vec![]),
            ("100 Euro", vec![]),
        ] {
            assert_eq!(idx.files_with_code(query).unwrap(), files.into_iter().map(hash).collect(), "{query}");
        }
    }

    #[test]
    fn a_misspelled_word_brings_the_similar_one_along() {
        let dir = tempfile::tempdir().unwrap();
        for (name, text) in [("a.txt", "Kuchen und Kündigungsfrist"), ("b.txt", "Kuchen"), ("c.txt", "Küchen Kasse 2019")] {
            std::fs::write(dir.path().join(name), text).unwrap();
        }
        let repo_root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
        let idx = B3FulltextIndex::build_for_corpus(dir.path(), &repo_root, None).unwrap();
        for (typed, searched) in [
            ("Kucehn backen", "Kucehn kuchen backen"),
            ("Kuchn", "Kuchn kuchen"),
            ("Kündigngsfrist", "Kündigngsfrist kundigungsfrist"),
            ("Kuchen", "Kuchen"),
            ("Kuhcne", "Kuhcne"),
            ("Kase 2018", "Kase 2018"),
        ] {
            assert_eq!(idx.with_similar_words(typed, |_, _| Ok(true)).unwrap(), searched);
        }
        assert_eq!(idx.with_similar_words("Kuchn", |_, _| Ok(false)).unwrap(), "Kuchn");
        assert!(one_typo_apart("strand", "stand") && one_typo_apart("strasse", "strassen"));
        assert!(!one_typo_apart("abcd", "badc") && !one_typo_apart("kuchen", "kuchen"));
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
    fn a_word_is_found_inside_a_longer_word_of_a_file_name() {
        let dir = tempfile::tempdir().unwrap();
        for (name, text) in [
            ("Mietkautionsbürgschaft_2023.txt", "Bank an Vermieter"),
            ("Kaution.txt", "Überweisung"),
            ("Kamerad.txt", "Brief"),
        ] {
            std::fs::write(dir.path().join(name), text).unwrap();
        }
        let repo_root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
        let idx = B3FulltextIndex::build_for_corpus(dir.path(), &repo_root, None).unwrap();
        let names = |q: &str| idx.search(q, 5).unwrap().into_iter().map(|h| h.filename).collect::<Vec<_>>();

        assert_eq!(names("Kaution"), ["Kaution.txt", "Mietkautionsbürgschaft_2023.txt"]);
        assert_eq!(names("Buergschaft"), ["Mietkautionsbürgschaft_2023.txt"]);
        assert!(names("Rad").is_empty());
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

    fn known_from(x: Extraction) -> HashMap<String, KnownFile> {
        let entry = |((path, mtime_ns, size), o)| match o {
            FileProcessOutcome::Indexed(doc) => Some((path, KnownFile { mtime_ns, size, doc: Some(doc) })),
            _ => None,
        };
        x.stamps.into_iter().zip(x.outcomes).filter_map(entry).collect()
    }

    #[cfg(unix)]
    #[test]
    fn a_read_error_keeps_the_known_file_and_is_tried_again() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let root = std::fs::canonicalize(dir.path()).unwrap();
        let repo_root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
        let mode = |p: &Path, m| std::fs::set_permissions(p, std::fs::Permissions::from_mode(m)).unwrap();
        let run = |known: &HashMap<String, KnownFile>| extract_corpus_docs(&root, &repo_root, known).unwrap();
        let body = |known: &HashMap<String, KnownFile>, p: &Path| known[p.to_str().unwrap()].doc.as_ref().unwrap().body.clone();
        let (folder, old, new) = (root.join("Server"), root.join("Server/alt.txt"), root.join("neu.txt"));
        std::fs::create_dir(&folder).unwrap();
        std::fs::write(&old, "Hund im Schnee").unwrap();
        let known = known_from(run(&HashMap::new()));

        // One known file changed and one new, both unreadable for now.
        std::fs::write(&old, "Hund am Strand mit Ball").unwrap();
        std::fs::write(&new, "Rechnung").unwrap();
        mode(&old, 0o000);
        mode(&new, 0o000);
        let mut kept = known;
        for _ in 0..2 {
            let x = run(&kept);
            assert_eq!(x.reused, 1, "kept and not counted as a change, or the daemon updates forever");
            kept = known_from(x);
            assert_eq!((kept.len(), body(&kept, &old).as_str()), (1, "Hund im Schnee"));
        }
        // The folder lists its names, but not even their dates can be read.
        mode(&folder, 0o400);
        let x = run(&kept);
        mode(&folder, 0o700);
        assert_eq!(x.reused, 1);

        mode(&old, 0o600);
        mode(&new, 0o600);
        let x = run(&kept);
        assert_eq!(x.reused, 0);
        let read = known_from(x);
        assert_eq!((body(&read, &old).as_str(), body(&read, &new).as_str()), ("Hund am Strand mit Ball", "Rechnung"));

        std::fs::remove_file(&old).unwrap();
        assert_eq!(known_from(run(&read)).len(), 1, "deleted is deleted");
    }

    #[test]
    fn a_connection_lost_before_ocr_is_not_a_photo_without_text() {
        struct Unplugs;
        impl OcrEngine for Unplugs {
            fn engine_name(&self) -> &'static str {
                "unplugs"
            }
            fn recognize_image(&self, path: &Path) -> Result<lailaps_os::OcrOutput> {
                std::fs::remove_file(path)?;
                anyhow::bail!("connection lost")
            }
            fn recognize_pdf_pages(&self, path: &Path, _: &[u32]) -> Result<lailaps_os::OcrOutput> {
                self.recognize_image(path)
            }
        }
        let dir = tempfile::tempdir().unwrap();
        let photo = dir.path().join("foto.png");
        std::fs::write(&photo, "x").unwrap();
        let geo = OfflineGeoResolver::load_from_workspace(&PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")).unwrap();
        let outcome = process_unless_unreadable(&photo, dir.path(), &geo, &Unplugs, default_provenance_reader().as_ref());
        assert!(matches!(outcome, FileProcessOutcome::Unreadable));
    }

    #[test]
    fn network_reads_take_turns_and_half_of_the_time() {
        let read = Duration::from_millis(20);
        let busy = Mutex::new(());
        let t = Instant::now();
        std::thread::scope(|s| {
            for _ in 0..3 {
                s.spawn(|| {
                    read_gently(true, || {
                        let _alone = busy.try_lock().expect("one at a time");
                        std::thread::sleep(read);
                    })
                });
            }
        });
        assert!(t.elapsed() >= read * 6, "three reads and three pauses");
        // Local reads share no lock: nested ones would hang.
        assert_eq!(read_gently(false, || read_gently(false, || 1)), 1);
    }
}
