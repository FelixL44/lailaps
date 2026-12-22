//! Narrow OS-specific boundary for `indexer-pur` (AGENTS.md Rule 5).
//!
//! Only the four explicit platform adapters and OS process/security primitives live here:
//! 1. [`FsWatcher`] (macOS `FSEvents` with persistent `EventId` / Windows `ReadDirectoryChangesW` & USN)
//! 2. [`OcrEngine`] (macOS `Apple Vision` / Windows `Windows.Media.Ocr` + `RapidOCR-ONNX` fallback)
//! 3. [`ProvenanceReader`] (macOS `kMDItemWhereFroms` + `SF_DATALESS` iCloud stub guard /
//!    Windows `:Zone.Identifier` ADS + `FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS` OneDrive guard)
//! 4. [`Keystore`] (macOS Keychain / Windows DPAPI & Credential Manager for the `SQLCipher` master key)

pub mod fs_watcher;
pub mod keystore;
pub mod ocr;
pub mod process;
pub mod provenance;

pub use fs_watcher::{
    default_fs_watcher, FsChangeEvent, FsEventKind, FsWatcher, WatcherCheckpoint,
};
pub use keystore::{
    default_keystore, DbMasterKey, InMemoryKeystore, Keystore, DEFAULT_KEYSTORE_ACCOUNT,
    DEFAULT_KEYSTORE_SERVICE,
};
pub use ocr::{decode_image_rgb_square, default_ocr_engine, OcrBlock, OcrEngine, OcrOutput};
pub use process::{
    current_memory_footprint_bytes, current_resident_bytes, enter_background_indexing_mode, is_on_battery_power,
    secure_private_dir,
};
pub use provenance::{default_provenance_reader, CloudStubState, FileProvenance, ProvenanceReader};
