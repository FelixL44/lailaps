use std::collections::HashMap;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use lailaps_core::compute_file_blake3_hex;
use lailaps_os::default_provenance_reader;

#[derive(Debug, Clone)]
pub struct CorpusEntry {
    pub abs_path: PathBuf,
    pub rel_path: String,
    pub filename_lower: String,
    pub content_blake3: String,
    pub byte_size: u64,
}

/// Maps corpus file paths <-> `content_blake3` so OS baselines (`mdfind`, Windows Search)
/// and internal retrieval stages can all be scored identically without leaking paths.
#[derive(Debug, Default)]
pub struct CorpusHashIndex {
    entries: Vec<CorpusEntry>,
    path_to_hash: HashMap<PathBuf, String>,
    hash_to_first_path: HashMap<String, PathBuf>,
}

impl CorpusHashIndex {
    /// Recursively scans `corpus_root`, skipping `.git`, `.lailaps`, and cloud dataless stubs
    /// (so scanning a personal folder never triggers iCloud / OneDrive downloads!).
    pub fn scan_root(corpus_root: &Path) -> Result<Self> {
        let canonical_root = std::fs::canonicalize(corpus_root)
            .with_context(|| format!("Failed to canonicalize corpus root {}", corpus_root.display()))?;
        let prov_reader = default_provenance_reader();

        let mut entries = Vec::new();
        let mut stack = vec![canonical_root.clone()];

        while let Some(dir) = stack.pop() {
            let rd = match std::fs::read_dir(&dir) {
                Ok(r) => r,
                Err(_) => continue,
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
                    ".git" | ".lailaps" | "node_modules" | ".venv" | "target" | "__pycache__" | ".DS_Store"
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
                } else if meta.is_file() {
                    if let Ok(prov) = prov_reader.inspect(&path) {
                        if prov.cloud_state.is_cloud_stub() {
                            continue;
                        }
                    }
                    let (b3, size) = compute_file_blake3_hex(&path)?;
                    let rel_path = path
                        .strip_prefix(&canonical_root)
                        .unwrap_or(&path)
                        .to_string_lossy()
                        .replace('\\', "/");
                    entries.push(CorpusEntry {
                        abs_path: path,
                        rel_path,
                        filename_lower: name.to_lowercase(),
                        content_blake3: b3,
                        byte_size: size,
                    });
                }
            }
        }

        let mut path_to_hash = HashMap::with_capacity(entries.len());
        let mut hash_to_first_path = HashMap::with_capacity(entries.len());
        for e in &entries {
            path_to_hash.insert(e.abs_path.clone(), e.content_blake3.clone());
            hash_to_first_path
                .entry(e.content_blake3.clone())
                .or_insert_with(|| e.abs_path.clone());
        }

        Ok(Self {
            entries,
            path_to_hash,
            hash_to_first_path,
        })
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn entries(&self) -> &[CorpusEntry] {
        &self.entries
    }

    pub fn resolve_path_to_blake3(&self, path: &Path) -> Option<&str> {
        if let Some(h) = self.path_to_hash.get(path) {
            return Some(h.as_str());
        }
        let canon = std::fs::canonicalize(path).ok()?;
        self.path_to_hash.get(&canon).map(String::as_str)
    }

    pub fn contains_blake3(&self, blake3_hex: &str) -> bool {
        self.hash_to_first_path.contains_key(blake3_hex)
    }
}
