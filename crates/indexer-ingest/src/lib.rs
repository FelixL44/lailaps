//! Safe, throttled 2-pass ingestion pipeline for `indexer-pur` (FEL-198).
//!
//! Zero network dependencies. Enforces:
//! - Directory pruning + double secret guard (path blocklist + content regex/seed-phrase filter)
//! - Cloud-stub hydration guard (`SF_DATALESS` iCloud / OneDrive `RECALL_ON_DATA_ACCESS`)
//! - Resumable SQLite-backed 2-pass queue under `QOS_CLASS_BACKGROUND` + battery throttling
//! - Stage-1 Fast-Path parsers (< 5 ms) for text/code/HTML, Office OpenXML, and digital PDFs
//!   with automatic per-page OCR escalation (`< 50` chars or broken encoding).

pub mod bm25f_fulltext;
pub mod dense_text;
pub mod hybrid;
pub mod parsers;
pub mod pipeline;
pub mod secret_guard;

pub use bm25f_fulltext::{B3BuildMetrics, B3FulltextIndex, DUAL_INDEX_MIN_OCR_WORDS};
pub use dense_text::{DenseBuildMetrics, DenseRepresentation, DenseStageConfig, DenseTextIndex};
pub use hybrid::{Calibration, Component, DetailedHit, HybridBuildMetrics, HybridIndex, HybridMode, SearchOpts};
pub use parsers::{
    build_identity_header_and_chunks, classify_modality, detect_language_deterministic,
    extract_content_event_date, parse_fast_path_document, strip_html_fast, FastParseOutput,
    FileModality, ParsedPage, PreparedChunk,
};
pub use pipeline::{
    run_ingestion_pipeline, run_pass1_crawl, run_pass2_fast_text_worker, run_pass2_ocr_worker,
    IngestionConfig, IngestionSummary, OcrPassReport, Pass1Report, Pass2Report,
};
pub use secret_guard::{
    classify_secret_path, is_excluded_binary_artifact, scan_text_for_secrets,
    should_prune_directory,
};
