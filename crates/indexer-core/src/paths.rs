use std::path::{Path, PathBuf};

use anyhow::Result;
use indexer_os::secure_private_dir;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RuntimePaths {
    pub root_dir: PathBuf,
    pub models_dir: PathBuf,
    pub data_dir: PathBuf,
    pub index_dir: PathBuf,
    pub sqlcipher_db_path: PathBuf,
    pub ipc_endpoint: String,
}

impl RuntimePaths {
    pub fn from_root(root_dir: impl Into<PathBuf>) -> Self {
        let root_dir = root_dir.into();
        let models_dir = root_dir.join("models");
        let data_dir = root_dir.join("data");
        let index_dir = root_dir.join(".indexer");
        let sqlcipher_db_path = index_dir.join("index.sqlcipher.db");
        let ipc_endpoint = default_ipc_endpoint(&index_dir);
        Self {
            root_dir,
            models_dir,
            data_dir,
            index_dir,
            sqlcipher_db_path,
            ipc_endpoint,
        }
    }

    /// Resolves default root directory: if running inside the `indexer-pur` repository checkout
    /// (detected via `Cargo.toml` + `PLAN.md`), keeps `models/`, `data/`, `.indexer/` local to the
    /// workspace; otherwise uses the OS user-local application data directory.
    pub fn discover_default() -> Self {
        if let Ok(cwd) = std::env::current_dir() {
            if cwd.join("PLAN.md").exists() && cwd.join("Cargo.toml").exists() {
                return Self::from_root(cwd);
            }
        }
        let fallback = dirs::data_local_dir()
            .unwrap_or_else(std::env::temp_dir)
            .join("indexer-pur");
        Self::from_root(fallback)
    }

    /// Ensures `.indexer/` exists with `0700` permissions and backup exclusion.
    pub fn ensure_private_index_dir(&self) -> Result<()> {
        secure_private_dir(&self.index_dir)
    }
}

fn default_ipc_endpoint(index_dir: &Path) -> String {
    #[cfg(unix)]
    {
        let candidate = index_dir.join("daemon.sock");
        let candidate_str = candidate.to_string_lossy();
        // macOS `sockaddr_un.sun_path` max length is 104 bytes (including NUL).
        if candidate_str.len() <= 96 {
            return candidate_str.into_owned();
        }
        // SAFETY: geteuid has no preconditions on Unix.
        let uid = unsafe { libc::geteuid() };
        format!("/tmp/indexer-pur-{uid}/daemon.sock")
    }

    #[cfg(windows)]
    {
        let _ = index_dir;
        let user = std::env::var("USERNAME").unwrap_or_else(|_| "localuser".to_string());
        let safe_user: String = user
            .chars()
            .map(|c| if c.is_ascii_alphanumeric() || c == '_' || c == '-' { c } else { '_' })
            .collect();
        format!(r"\\.\pipe\indexer-pur-{safe_user}")
    }
}
