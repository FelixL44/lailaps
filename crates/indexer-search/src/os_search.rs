//! OS Search baselines `B0` (Raw) and `B1` (Fair: stopword-cleaned + AND/OR fallback + recency).
//!
//! - **macOS:** invokes local Spotlight index via `mdfind -onlyin <corpus_root>`
//! - **Windows:** invokes local Windows Search `SystemIndex` via PowerShell OLEDB (`Search.CollatorDSO`)
//!
//! Zero outbound network traffic.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::UNIX_EPOCH;

use anyhow::{Context, Result};

use crate::stopwords::{ascii_fold_lowercase, clean_query_tokens};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OsSearchMode {
    /// `B0`: unmodified natural-language query passed straight to `mdfind` / Windows Search.
    Raw,
    /// `B1`: DE/EN/ES/PT stopword cleanup + strict `AND` + `OR` fallback + overlap & recency tie-break.
    Fair,
}

pub struct OsSearchBaseline {
    corpus_root: PathBuf,
    mode: OsSearchMode,
}

impl OsSearchBaseline {
    pub fn new(corpus_root: &Path, mode: OsSearchMode) -> Result<Self> {
        let canonical = std::fs::canonicalize(corpus_root)
            .with_context(|| format!("Failed to canonicalize {}", corpus_root.display()))?;
        Ok(Self {
            corpus_root: canonical,
            mode,
        })
    }

    pub fn stage_id(&self) -> &'static str {
        match self.mode {
            OsSearchMode::Raw => "B0-os-raw",
            OsSearchMode::Fair => "B1-os-fair",
        }
    }

    pub fn search(&self, query: &str, top_k: usize) -> Result<Vec<PathBuf>> {
        match self.mode {
            OsSearchMode::Raw => self.search_raw(query, top_k),
            OsSearchMode::Fair => self.search_fair(query, top_k),
        }
    }

    fn search_raw(&self, query: &str, top_k: usize) -> Result<Vec<PathBuf>> {
        #[cfg(target_os = "macos")]
        {
            let mut hits = run_mdfind(&self.corpus_root, query)?;
            hits.truncate(top_k);
            return Ok(hits);
        }

        #[cfg(target_os = "windows")]
        {
            let mut hits = run_windows_search(&self.corpus_root, query, top_k, false)?;
            hits.truncate(top_k);
            return Ok(hits);
        }

        #[cfg(not(any(target_os = "macos", target_os = "windows")))]
        {
            let _ = (query, top_k);
            Ok(Vec::new())
        }
    }

    fn search_fair(&self, query: &str, top_k: usize) -> Result<Vec<PathBuf>> {
        let tokens = clean_query_tokens(query);
        if tokens.is_empty() {
            return Ok(Vec::new());
        }

        #[cfg(target_os = "macos")]
        {
            let mut ranked: Vec<PathBuf> = Vec::new();
            let mut seen: HashSet<PathBuf> = HashSet::new();

            // Pass 1: Strict Spotlight AND across content, display name, and WhereFroms provenance.
            let and_expr = tokens
                .iter()
                .map(|t| spotlight_token_clause(t))
                .collect::<Vec<_>>()
                .join(" && ");
            let mut and_hits = run_mdfind(&self.corpus_root, &and_expr)?;
            sort_by_filename_then_recency(&mut and_hits, &tokens);
            for p in and_hits {
                if seen.insert(p.clone()) {
                    ranked.push(p);
                    if ranked.len() >= top_k {
                        return Ok(ranked);
                    }
                }
            }

            // Pass 2: Fair single-call OR fallback with filename + recency (`mtime`) tie-breaking.
            if tokens.len() >= 2 {
                let mut probe_tokens = tokens.clone();
                probe_tokens.sort_by(|a, b| b.len().cmp(&a.len()));
                probe_tokens.truncate(6);

                let or_expr = probe_tokens
                    .iter()
                    .map(|t| spotlight_token_clause(t))
                    .collect::<Vec<_>>()
                    .join(" || ");
                if let Ok(mut or_hits) = run_mdfind(&self.corpus_root, &or_expr) {
                    sort_by_filename_then_recency(&mut or_hits, &tokens);
                    for p in or_hits {
                        if seen.insert(p.clone()) {
                            ranked.push(p);
                            if ranked.len() >= top_k {
                                break;
                            }
                        }
                    }
                }
            }

            return Ok(ranked);
        }

        #[cfg(target_os = "windows")]
        {
            let cleaned_query = tokens.join(" ");
            let mut hits = run_windows_search(&self.corpus_root, &cleaned_query, top_k, true)?;
            sort_by_filename_then_recency(&mut hits, &tokens);
            hits.truncate(top_k);
            return Ok(hits);
        }

        #[cfg(not(any(target_os = "macos", target_os = "windows")))]
        {
            let _ = top_k;
            Ok(Vec::new())
        }
    }
}

#[cfg(target_os = "macos")]
fn spotlight_token_clause(token: &str) -> String {
    let escaped = token.replace('\\', "\\\\").replace('"', "\\\"");
    // Use prefix matching (`tok*`) on `kMDItemTextContent` so Spotlight uses its inverted trie
    // instead of a multi-second leading-wildcard scan (`*tok*`).
    format!(
        "(kMDItemTextContent == \"{escaped}*\"cdw || kMDItemDisplayName == \"*{escaped}*\"cdw || kMDItemWhereFroms == \"*{escaped}*\"cdw)"
    )
}

#[cfg(target_os = "macos")]
fn run_mdfind(corpus_root: &Path, query_expr: &str) -> Result<Vec<PathBuf>> {
    let out = Command::new("mdfind")
        .arg("-onlyin")
        .arg(corpus_root)
        .arg(query_expr)
        .output()
        .context("Failed to execute macOS `mdfind`")?;

    let stdout = String::from_utf8_lossy(&out.stdout);
    let mut paths = Vec::new();
    for line in stdout.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let p = PathBuf::from(trimmed);
        if p.is_file() {
            paths.push(p);
        }
    }
    Ok(paths)
}

#[cfg(target_os = "windows")]
fn run_windows_search(
    corpus_root: &Path,
    query: &str,
    top_k: usize,
    use_or: bool,
) -> Result<Vec<PathBuf>> {
    let scope = corpus_root.to_string_lossy().replace('\'', "''");
    let q_esc = query.replace('\'', "''").replace('"', "");
    let predicate = if use_or {
        let terms: Vec<String> = q_esc
            .split_whitespace()
            .map(|t| format!("CONTAINS('\"{t}*\"')"))
            .collect();
        if terms.is_empty() {
            return Ok(Vec::new());
        }
        format!("({})", terms.join(" OR "))
    } else {
        format!("FREETEXT('{q_esc}')")
    };
    let sql = format!(
        "SELECT TOP {top_k} System.ItemPathDisplay FROM SystemIndex \
         WHERE SCOPE='file:{scope}' AND {predicate} ORDER BY System.DateModified DESC"
    );
    let ps_script = format!(
        "$conn = New-Object System.Data.OleDb.OleDbConnection(\"Provider=Search.CollatorDSO;Extended Properties='Application=Windows';\"); \
         $conn.Open(); \
         $cmd = $conn.CreateCommand(); \
         $cmd.CommandText = \"{sql}\"; \
         $r = $cmd.ExecuteReader(); \
         while ($r.Read()) {{ Write-Output $r.GetValue(0) }}; \
         $conn.Close();"
    );
    let out = Command::new("powershell")
        .args(["-NoProfile", "-NonInteractive", "-Command", &ps_script])
        .output()
        .context("Failed to execute Windows Search SystemIndex query")?;
    let stdout = String::from_utf8_lossy(&out.stdout);
    Ok(stdout
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .map(PathBuf::from)
        .filter(|p| p.is_file())
        .collect())
}

fn filename_token_matches(path: &Path, tokens: &[String]) -> usize {
    let fname = path
        .file_name()
        .map(|n| ascii_fold_lowercase(&n.to_string_lossy()))
        .unwrap_or_default();
    tokens
        .iter()
        .filter(|t| {
            let f = ascii_fold_lowercase(t);
            !f.is_empty() && fname.contains(&f)
        })
        .count()
}

fn file_mtime_secs(path: &Path) -> u64 {
    std::fs::metadata(path)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn sort_by_filename_then_recency(paths: &mut [PathBuf], tokens: &[String]) {
    paths.sort_by(|a, b| {
        let fa = filename_token_matches(a, tokens);
        let fb = filename_token_matches(b, tokens);
        fb.cmp(&fa)
            .then_with(|| file_mtime_secs(b).cmp(&file_mtime_secs(a)))
            .then_with(|| a.cmp(b))
    });
}
