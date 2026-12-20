//! `B2` Baseline & Pass-1 Foundation: Metadata-Only Multi-Field BM25 in `Tantivy`.
//!
//! Indexes ONLY extrinsic metadata (0 bytes of document body / 0 pixel ML):
//! - `filename_exact` (^5.0): exact lowercase/ASCII-folded filename & dot/hyphen identifiers
//! - `filename_tokens` (^3.0): delimiter + CamelCase split filename tokens
//! - `folder_path` (^1.5): folder hierarchy tokens (DE/EN/ES/PT stopword-filtered)
//! - `exif_meta` (^2.0): raw EXIF `DateTimeOriginal` (`YYYY`, `YYYY-MM`, `YYYY-MM-DD`) & camera tags
//! - `extension` (^0.8): normalized file extension (`pdf`, `jpg`, `rs`, `json`, ...)

use std::path::{Path, PathBuf};
use std::time::Instant;

use anyhow::{Context, Result};
use indexer_core::compute_file_blake3_hex;
use indexer_os::{current_memory_footprint_bytes, default_provenance_reader};
use serde::{Deserialize, Serialize};
use tantivy::collector::TopDocs;
use tantivy::query::QueryParser;
use tantivy::schema::{
    Field, IndexRecordOption, Schema, TextFieldIndexing, TextOptions, Value, STORED, STRING,
};
use tantivy::tokenizer::{Token, TokenStream, Tokenizer};
use tantivy::{doc, Index, IndexReader, ReloadPolicy, TantivyDocument};

use crate::exif_fast::{is_exif_capable_extension, read_fast_exif};
use crate::stopwords::{ascii_fold_lowercase, is_stopword, split_identifier_and_ascii_fold};

const TOKENIZER_EXACT_ID: &str = "idx_exact_id";
const TOKENIZER_META_TEXT: &str = "idx_meta_text";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SearchResultHit {
    pub abs_path: PathBuf,
    pub content_blake3: String,
    pub filename: String,
    pub score: f32,
    pub badge: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct B2BuildMetrics {
    pub indexed_files: usize,
    pub indexed_photos_with_exif: usize,
    pub skipped_cloud_stubs: usize,
    pub elapsed_secs: f64,
    pub docs_per_min: f64,
    pub photos_per_min: Option<f64>,
    pub index_disk_bytes: u64,
    pub kb_per_file: f64,
    pub peak_ram_mib: Option<f64>,
}

/// Custom Tantivy tokenizer preserving exact identifiers/filenames (dots, dashes, underscores)
/// while applying lowercase + Latin ASCII folding.
#[derive(Clone)]
struct ExactIdentifierTokenizer;

impl Tokenizer for ExactIdentifierTokenizer {
    type TokenStream<'a> = VecTokenStream;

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
        VecTokenStream { tokens, idx: 0 }
    }
}

/// Custom Tantivy tokenizer splitting delimiters + CamelCase + ASCII-folding + DE/EN/ES/PT stopwords.
#[derive(Clone)]
struct MultilingualMetaTokenizer {
    strip_stopwords: bool,
}

impl Tokenizer for MultilingualMetaTokenizer {
    type TokenStream<'a> = VecTokenStream;

    fn token_stream<'a>(&'a mut self, text: &'a str) -> Self::TokenStream<'a> {
        let parts = split_identifier_and_ascii_fold(text);
        let mut tokens = Vec::with_capacity(parts.len());
        let mut pos = 0usize;
        for part in parts {
            if self.strip_stopwords && part.len() < 4 && is_stopword(&part) {
                continue;
            }
            if self.strip_stopwords && is_stopword(&part) {
                continue;
            }
            tokens.push(Token {
                offset_from: 0,
                offset_to: part.len(),
                position: pos,
                text: part,
                position_length: 1,
            });
            pos += 1;
        }
        VecTokenStream { tokens, idx: 0 }
    }
}

struct VecTokenStream {
    tokens: Vec<Token>,
    idx: usize,
}

impl TokenStream for VecTokenStream {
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

pub struct B2MetadataIndex {
    index: Index,
    reader: IndexReader,
    f_abs_path: Field,
    f_blake3: Field,
    f_filename_display: Field,
    f_filename_exact: Field,
    f_filename_tokens: Field,
    f_folder_path: Field,
    f_exif_meta: Field,
    f_extension: Field,
    metrics: B2BuildMetrics,
    _temp_dir: Option<tempfile::TempDir>,
}

impl B2MetadataIndex {
    /// Builds a fresh `B2` metadata-only Tantivy BM25 index over `corpus_root`.
    /// Reads 0 bytes of document body text and performs 0 pixel ML; skips cloud stubs safely.
    pub fn build_for_corpus(corpus_root: &Path, persist_dir: Option<&Path>) -> Result<Self> {
        let canonical_root = std::fs::canonicalize(corpus_root)
            .with_context(|| format!("Failed to canonicalize {}", corpus_root.display()))?;

        let (index_dir, temp_guard) = match persist_dir {
            Some(dir) => {
                if dir.exists() {
                    std::fs::remove_dir_all(dir)?;
                }
                std::fs::create_dir_all(dir)?;
                (dir.to_path_buf(), None)
            }
            None => {
                let td = tempfile::Builder::new().prefix("idxpur-b2-").tempdir()?;
                let p = td.path().to_path_buf();
                (p, Some(td))
            }
        };

        let mut schema_builder = Schema::builder();
        let exact_indexing = TextFieldIndexing::default()
            .set_tokenizer(TOKENIZER_EXACT_ID)
            .set_index_option(IndexRecordOption::WithFreqsAndPositions);
        let meta_indexing = TextFieldIndexing::default()
            .set_tokenizer(TOKENIZER_META_TEXT)
            .set_index_option(IndexRecordOption::WithFreqsAndPositions);

        let f_abs_path = schema_builder.add_text_field("abs_path", STRING | STORED);
        let f_blake3 = schema_builder.add_text_field("content_blake3", STRING | STORED);
        let f_filename_display = schema_builder.add_text_field("filename_display", STORED);
        let f_filename_exact = schema_builder.add_text_field(
            "filename_exact",
            TextOptions::default().set_indexing_options(exact_indexing),
        );
        let f_filename_tokens = schema_builder.add_text_field(
            "filename_tokens",
            TextOptions::default().set_indexing_options(meta_indexing.clone()),
        );
        let f_folder_path = schema_builder.add_text_field(
            "folder_path",
            TextOptions::default().set_indexing_options(meta_indexing.clone()),
        );
        let f_exif_meta = schema_builder.add_text_field(
            "exif_meta",
            TextOptions::default()
                .set_indexing_options(meta_indexing)
                .set_stored(),
        );
        let f_extension = schema_builder.add_text_field("extension", STRING);

        let schema = schema_builder.build();
        let index = Index::create_in_dir(&index_dir, schema)?;
        index
            .tokenizers()
            .register(TOKENIZER_EXACT_ID, ExactIdentifierTokenizer);
        index.tokenizers().register(
            TOKENIZER_META_TEXT,
            MultilingualMetaTokenizer {
                strip_stopwords: true,
            },
        );

        let t0 = Instant::now();
        let mut writer = index.writer(32 * 1024 * 1024)?;
        let prov_reader = default_provenance_reader();

        let mut indexed_files = 0usize;
        let mut indexed_photos = 0usize;
        let mut indexed_photos_with_exif = 0usize;
        let mut skipped_cloud_stubs = 0usize;

        let mut stack = vec![canonical_root.clone()];
        while let Some(dir) = stack.pop() {
            let Ok(rd) = std::fs::read_dir(&dir) else {
                continue;
            };
            let mut children: Vec<PathBuf> = rd.filter_map(|e| e.ok().map(|x| x.path())).collect();
            children.sort();

            for path in children {
                let name = path
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default();
                if matches!(
                    name.as_str(),
                    ".git"
                        | ".indexer"
                        | "node_modules"
                        | ".venv"
                        | "target"
                        | "__pycache__"
                        | ".DS_Store"
                ) {
                    continue;
                }
                let Ok(meta) = std::fs::symlink_metadata(&path) else {
                    continue;
                };
                if meta.file_type().is_symlink() {
                    continue;
                }
                if meta.is_dir() {
                    stack.push(path);
                    continue;
                }
                if !meta.is_file() {
                    continue;
                }

                // Never open cloud stubs!
                let is_stub = prov_reader
                    .inspect(&path)
                    .map(|p| p.cloud_state.is_cloud_stub())
                    .unwrap_or(false);
                if is_stub {
                    skipped_cloud_stubs += 1;
                    continue;
                }

                let (b3, _size) = compute_file_blake3_hex(&path)?;
                let rel_path = path
                    .strip_prefix(&canonical_root)
                    .unwrap_or(&path)
                    .to_string_lossy()
                    .replace('\\', "/");
                let folder_str = Path::new(&rel_path)
                    .parent()
                    .map(|p| p.to_string_lossy().into_owned())
                    .unwrap_or_default();
                let ext = path
                    .extension()
                    .map(|e| e.to_string_lossy().to_ascii_lowercase())
                    .unwrap_or_default();

                let mut exif_text = String::new();
                if is_exif_capable_extension(&ext) {
                    indexed_photos += 1;
                    if let Some(exif_meta) = read_fast_exif(&path) {
                        exif_text = exif_meta.to_b2_metadata_text();
                        if !exif_text.is_empty() {
                            indexed_photos_with_exif += 1;
                        }
                    }
                }

                writer.add_document(doc!(
                    f_abs_path => path.to_string_lossy().into_owned(),
                    f_blake3 => b3,
                    f_filename_display => name.clone(),
                    f_filename_exact => name.clone(),
                    f_filename_tokens => name,
                    f_folder_path => folder_str,
                    f_exif_meta => exif_text,
                    f_extension => ext,
                ))?;
                indexed_files += 1;
            }
        }

        writer.commit()?;
        let elapsed_secs = t0.elapsed().as_secs_f64().max(1e-6);
        let disk_bytes = directory_size_bytes(&index_dir);
        let peak_ram_mib = current_memory_footprint_bytes().map(|b| b as f64 / (1024.0 * 1024.0));

        let reader = index
            .reader_builder()
            .reload_policy(ReloadPolicy::Manual)
            .try_into()?;

        let metrics = B2BuildMetrics {
            indexed_files,
            indexed_photos_with_exif,
            skipped_cloud_stubs,
            elapsed_secs,
            docs_per_min: (indexed_files as f64) * 60.0 / elapsed_secs,
            photos_per_min: (indexed_photos > 0)
                .then(|| (indexed_photos as f64) * 60.0 / elapsed_secs),
            index_disk_bytes: disk_bytes,
            kb_per_file: if indexed_files > 0 {
                (disk_bytes as f64 / 1024.0) / (indexed_files as f64)
            } else {
                0.0
            },
            peak_ram_mib,
        };

        Ok(Self {
            index,
            reader,
            f_abs_path,
            f_blake3,
            f_filename_display,
            f_filename_exact,
            f_filename_tokens,
            f_folder_path,
            f_exif_meta,
            f_extension,
            metrics,
            _temp_dir: temp_guard,
        })
    }

    pub fn build_metrics(&self) -> &B2BuildMetrics {
        &self.metrics
    }

    pub fn search(&self, raw_query: &str, top_k: usize) -> Result<Vec<SearchResultHit>> {
        let sanitized = sanitize_for_tantivy(raw_query);
        if sanitized.is_empty() {
            return Ok(Vec::new());
        }

        let mut parser = QueryParser::for_index(
            &self.index,
            vec![
                self.f_filename_exact,
                self.f_filename_tokens,
                self.f_folder_path,
                self.f_exif_meta,
                self.f_extension,
            ],
        );
        parser.set_field_boost(self.f_filename_exact, 5.0);
        parser.set_field_boost(self.f_filename_tokens, 3.0);
        parser.set_field_boost(self.f_folder_path, 1.5);
        parser.set_field_boost(self.f_exif_meta, 2.0);
        parser.set_field_boost(self.f_extension, 0.8);

        let (query, _errors) = parser.parse_query_lenient(&sanitized);
        let searcher = self.reader.searcher();
        let top_docs = searcher.search(&query, &TopDocs::with_limit(top_k))?;

        let mut out = Vec::with_capacity(top_docs.len());
        for (score, doc_addr) in top_docs {
            let doc: TantivyDocument = searcher.doc(doc_addr)?;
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
            let exif_val = doc
                .get_first(self.f_exif_meta)
                .and_then(|v| v.as_str())
                .unwrap_or_default();
            let badge = if !exif_val.is_empty() {
                format!("B2 Metadaten · EXIF {}", exif_val.split_whitespace().next().unwrap_or(""))
            } else {
                "B2 Dateiname/Pfad".to_string()
            };

            out.push(SearchResultHit {
                abs_path: PathBuf::from(abs_path),
                content_blake3,
                filename,
                score,
                badge,
            });
        }

        Ok(out)
    }
}

/// Strips Tantivy query syntax operators (`:`, `^`, `+`, `-`, `*`, `(`, `)`, `[`, `]`, `"`)
/// while preserving `.`, `_`, and alphanumerics for exact filename/symbol lookups.
fn sanitize_for_tantivy(raw: &str) -> String {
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

fn directory_size_bytes(root: &Path) -> u64 {
    let mut total = 0u64;
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let Ok(rd) = std::fs::read_dir(&dir) else {
            continue;
        };
        for entry in rd.flatten() {
            let p = entry.path();
            if let Ok(m) = std::fs::symlink_metadata(&p) {
                if m.is_dir() {
                    stack.push(p);
                } else if m.is_file() {
                    total += m.len();
                }
            }
        }
    }
    total
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn b2_indexes_filenames_folders_and_camel_case_with_zero_content_reading() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(dir.path().join("Documents/Steuern_Finanzen")).unwrap();
        std::fs::create_dir_all(dir.path().join("Projects/webapp-frontend/src/hooks")).unwrap();

        std::fs::write(
            dir.path()
                .join("Documents/Steuern_Finanzen/Steuerbescheid_2024.pdf"),
            b"opaque-bytes-never-read-by-b2",
        )
        .unwrap();
        std::fs::write(
            dir.path()
                .join("Projects/webapp-frontend/src/hooks/useQuickLookPreview.ts"),
            b"body-never-read",
        )
        .unwrap();
        std::fs::write(dir.path().join("Projects/webapp-frontend/package.json"), b"{}").unwrap();

        let idx = B2MetadataIndex::build_for_corpus(dir.path(), None).unwrap();
        assert_eq!(idx.build_metrics().indexed_files, 3);

        let r1 = idx.search("Steuerbescheid_2024.pdf", 5).unwrap();
        assert_eq!(r1[0].filename, "Steuerbescheid_2024.pdf");

        let r2 = idx.search("package.json", 5).unwrap();
        assert_eq!(r2[0].filename, "package.json");

        let r3 = idx.search("quick look preview", 5).unwrap();
        assert_eq!(r3[0].filename, "useQuickLookPreview.ts");
    }
}
