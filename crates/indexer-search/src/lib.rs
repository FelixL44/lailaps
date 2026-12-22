//! Retrieval baselines & indexing engines for `indexer-pur` (FEL-197+: B0–B3, S1–S7).
//!
//! Zero network dependencies: all indexing and search runs 100% locally.

pub mod bm25_metadata;
pub mod embedder;
pub mod exif_fast;
pub mod geocoder;
pub mod os_search;
pub mod priors;
pub mod siglip;
pub mod stopwords;
pub mod thumbs;

pub use bm25_metadata::{B2BuildMetrics, B2MetadataIndex, SearchResultHit};
pub use embedder::{EmbeddingModelKind, TextEmbedder};
pub use exif_fast::{is_exif_capable_extension, read_fast_exif, FastExifMeta};
pub use geocoder::{
    provenance_domain_tokens, temporal_date_tokens, OfflineGeoResolver, ResolvedGeo,
};
pub use siglip::{SiglipText, SiglipVision, SIGLIP_DIMS};
pub use os_search::{OsSearchBaseline, OsSearchMode};
pub use thumbs::thumbnail_jpeg;
pub use stopwords::{
    ascii_fold_lowercase, clean_query_tokens, is_stopword, split_identifier_and_ascii_fold,
};
