//! Shared cross-platform core for `indexer-pur` (>90% shared across macOS & Windows).
//!
//! Intentionally has **zero** HTTP/network client dependencies: all runtime search and indexing
//! paths execute strictly offline (`HF_HUB_OFFLINE=1`) against SHA-256-pinned local artifacts
//! and a `SQLCipher`-encrypted metadata/chunk store.

pub mod artifacts;
pub mod index_crypto;
pub mod offline;
pub mod paths;
pub mod storage;

pub use artifacts::{
    unpack_bundled_gzip_artifact, verify_all_artifacts, verify_file_sha256, ArtifactSource,
    ArtifactSpec, ArtifactStatus, ArtifactVerification, CEILING_ARTIFACTS, PINNED_ARTIFACTS,
};
pub use index_crypto::IndexKey;
pub use offline::{enforce_offline_runtime, verify_offline_env, OfflineRuntimeReport};
pub use paths::RuntimePaths;
pub use storage::{
    compute_blake3_hex, compute_file_blake3_hex, verify_ciphertext_on_disk, ChunkInput,
    ContentBlobInput, EncryptedStore, FileRecordInput, QueueBreakdown, QueueJobRecord, QueuePass,
    QueueStage, QueueStatus, StoreStats,
};

/// Start of the last line `indexer-pur build` prints when text recognition failed; the count follows.
/// The app reads it.
pub const OCR_FAILED_PREFIX: &str = "Text recognition failed for ";
