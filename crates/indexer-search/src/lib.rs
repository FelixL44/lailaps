//! Retrieval baselines & indexing engines for `indexer-pur` (FEL-197+: B0–B3, S1–S7).
//!
//! Zero network dependencies: all indexing and search runs 100% locally.

pub mod bm25_metadata;
pub mod exif_fast;
pub mod os_search;
pub mod stopwords;

pub use bm25_metadata::{B2BuildMetrics, B2MetadataIndex, SearchResultHit};
pub use exif_fast::{read_fast_exif, FastExifMeta};
pub use os_search::{OsSearchBaseline, OsSearchMode};
pub use stopwords::{clean_query_tokens, is_stopword, split_identifier_and_ascii_fold};
