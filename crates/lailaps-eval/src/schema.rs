use std::collections::HashSet;
use std::fs::File;
use std::io::{BufRead, BufReader};
use std::path::Path;

use anyhow::{bail, Context, Result};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EvalSplit {
    Dev,
    Test,
}

impl EvalSplit {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Dev => "dev",
            Self::Test => "test",
        }
    }
}

/// The 6 mandatory evaluation slices from PLAN.md §1.1, plus `scoped` (`/Ordner` hard filter,
/// FEL-230; its queries live in a separate file so they never enter the dev calibration twice).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EvalSlice {
    CrossLingual,
    OpaqueName,
    ScansAndDocPhotos,
    PhotosVisual,
    TemporalAndGeo,
    ExactNav,
    Scoped,
}

impl EvalSlice {
    pub const ALL: [EvalSlice; 7] = [
        Self::CrossLingual,
        Self::OpaqueName,
        Self::ScansAndDocPhotos,
        Self::PhotosVisual,
        Self::TemporalAndGeo,
        Self::ExactNav,
        Self::Scoped,
    ];

    pub fn as_str(&self) -> &'static str {
        match self {
            Self::CrossLingual => "cross_lingual",
            Self::OpaqueName => "opaque_name",
            Self::ScansAndDocPhotos => "scans_and_doc_photos",
            Self::PhotosVisual => "photos_visual",
            Self::TemporalAndGeo => "temporal_and_geo",
            Self::ExactNav => "exact_nav",
            Self::Scoped => "scoped",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct QrelEntry {
    /// Content-addressed BLAKE3 hex digest (64 lowercase hex characters).
    pub content_blake3: String,
    /// Graded relevance:
    /// - `2`: exact sought known-item file / latest version / hero photo
    /// - `1`: older draft/version or sibling photo from the same scene/burst
    /// - `0`: explicitly judged non-relevant distractor
    pub grade: u8,
    /// Optional synthetic document identifier (used only in `eval/public/`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub doc_id: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EvalQuery {
    pub query_id: String,
    pub split: EvalSplit,
    pub query: String,
    pub query_lang: String,
    pub primary_slice: EvalSlice,
    #[serde(default)]
    pub slices: Vec<EvalSlice>,
    /// Collection method (`memory_diary`, `flashcard_5s`, `photo_nav`, `synthetic_public`).
    #[serde(default = "default_source")]
    pub source: String,
    /// `/Ordner` scope: folder paths relative to the corpus root (subfolders included).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub scope: Vec<String>,
    pub qrels: Vec<QrelEntry>,
}

fn default_source() -> String {
    "unspecified".to_string()
}

impl EvalQuery {
    /// Returns deduplicated slices including `primary_slice`.
    pub fn effective_slices(&self) -> Vec<EvalSlice> {
        let mut out = vec![self.primary_slice];
        for &s in &self.slices {
            if !out.contains(&s) {
                out.push(s);
            }
        }
        out
    }

    pub fn validate(&self) -> Result<()> {
        if self.query_id.trim().is_empty() {
            bail!("query_id must not be empty");
        }
        if self.query.trim().is_empty() {
            bail!("Query {} has empty query text", self.query_id);
        }
        if !matches!(self.query_lang.as_str(), "de" | "en" | "es" | "pt") {
            bail!(
                "Query {} has unsupported query_lang {:?} (expected de|en|es|pt)",
                self.query_id,
                self.query_lang
            );
        }
        if self.qrels.is_empty() {
            bail!("Query {} has no qrels", self.query_id);
        }
        // Relative and without `..`, so a scope can never point outside the evaluated corpus.
        if self.scope.iter().any(|s| {
            let p = Path::new(s);
            p.is_absolute() || p.components().any(|c| !matches!(c, std::path::Component::Normal(_)))
        }) {
            bail!("Query {} has a scope that is not a plain relative folder path", self.query_id);
        }

        let mut seen_hashes = HashSet::new();
        let mut has_grade_2 = false;
        for qrel in &self.qrels {
            if qrel.grade > 2 {
                bail!(
                    "Query {} has invalid relevance grade {} (expected 0, 1, or 2)",
                    self.query_id,
                    qrel.grade
                );
            }
            if qrel.content_blake3.len() != 64
                || !qrel
                    .content_blake3
                    .chars()
                    .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase())
            {
                bail!(
                    "Query {} has invalid lowercase 64-hex content_blake3: {:?}",
                    self.query_id,
                    qrel.content_blake3
                );
            }
            if !seen_hashes.insert(qrel.content_blake3.as_str()) {
                bail!(
                    "Query {} contains duplicate qrel content_blake3 {}",
                    self.query_id,
                    qrel.content_blake3
                );
            }
            if qrel.grade == 2 {
                has_grade_2 = true;
            }
        }

        if !has_grade_2 {
            bail!(
                "Query {} must have at least one primary known-item target with grade == 2",
                self.query_id
            );
        }
        Ok(())
    }
}

/// Loads and strictly validates a `.jsonl` evaluation query file.
pub fn load_queries_jsonl(path: &Path) -> Result<Vec<EvalQuery>> {
    let file = File::open(path)
        .with_context(|| format!("Failed to open queries file {}", path.display()))?;
    let reader = BufReader::new(file);
    let mut queries = Vec::new();
    let mut seen_ids = HashSet::new();

    for (idx, line_res) in reader.lines().enumerate() {
        let line_no = idx + 1;
        let line = line_res?;
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let q: EvalQuery = serde_json::from_str(trimmed)
            .with_context(|| format!("Invalid JSON on {}:{}", path.display(), line_no))?;
        q.validate()
            .with_context(|| format!("Validation failed on {}:{}", path.display(), line_no))?;
        if !seen_ids.insert(q.query_id.clone()) {
            bail!(
                "Duplicate query_id {:?} on {}:{}",
                q.query_id,
                path.display(),
                line_no
            );
        }
        queries.push(q);
    }

    if queries.is_empty() {
        bail!("Queries file {} contained 0 queries", path.display());
    }
    Ok(queries)
}
