use std::collections::{BTreeMap, HashMap};
use std::fs::OpenOptions;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use anyhow::{bail, Result};
use lailaps_os::{current_memory_footprint_bytes, current_resident_bytes};

use crate::corpus::CorpusHashIndex;
use crate::metrics::{
    evaluate_single_query, LatencySummary, QueryMetrics, SliceMetrics, SystemCostSummary,
};
use crate::report::EvalRunReport;
use crate::schema::{EvalQuery, EvalSlice, EvalSplit};

#[derive(Debug, Clone)]
pub enum RankedFileHit {
    /// Direct content-addressed prediction (used by internal index stages & oracle).
    ContentBlake3(String),
    /// Filesystem path prediction (used by OS baselines `mdfind` / Windows Search).
    FilePath(PathBuf),
}

/// Common interface implemented by all baselines (`B0`–`B3`) and ablation stages (`S1`–`S7`).
pub trait SearchSystem {
    fn stage_id(&self) -> &str;

    fn search(&self, query: &EvalQuery, top_k: usize) -> Result<Vec<RankedFileHit>>;

    /// Optional build/index cost telemetry reported into [`SystemCostSummary`].
    fn system_cost_override(&self) -> Option<SystemCostSummary> {
        None
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SplitSelection {
    DevOnly,
    TestOnly,
    All,
}

impl SplitSelection {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::DevOnly => "dev",
            Self::TestOnly => "test",
            Self::All => "all",
        }
    }

    pub fn includes(&self, split: EvalSplit) -> bool {
        match self {
            Self::DevOnly => split == EvalSplit::Dev,
            Self::TestOnly => split == EvalSplit::Test,
            Self::All => true,
        }
    }
}

#[derive(Debug, Clone)]
pub struct EvalRunConfig {
    pub dataset_name: String,
    pub split: SplitSelection,
    /// Must be explicitly `true` to evaluate `test` or `all` (AGENTS.md Rule 4).
    pub unlock_frozen_test_split: bool,
    pub audit_log_path: Option<PathBuf>,
    pub top_k: usize,
}

pub fn run_evaluation(
    system: &dyn SearchSystem,
    queries: &[EvalQuery],
    corpus: &CorpusHashIndex,
    config: &EvalRunConfig,
) -> Result<EvalRunReport> {
    if matches!(config.split, SplitSelection::TestOnly | SplitSelection::All)
        && !config.unlock_frozen_test_split
    {
        bail!(
            "REFUSED (AGENTS.md Rule 4): `test` split is frozen during tuning! \
             Evaluate on `--split dev`, or pass `--unlock-frozen-test-split` for official ablation runs."
        );
    }

    let selected: Vec<&EvalQuery> = queries
        .iter()
        .filter(|q| config.split.includes(q.split))
        .collect();
    if selected.is_empty() {
        bail!(
            "No queries matched split `{}` in dataset `{}`",
            config.split.as_str(),
            config.dataset_name
        );
    }

    let now_unix = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);

    if matches!(config.split, SplitSelection::TestOnly | SplitSelection::All) {
        if let Some(log_path) = &config.audit_log_path {
            if let Some(parent) = log_path.parent() {
                let _ = std::fs::create_dir_all(parent);
            }
            if let Ok(mut f) = OpenOptions::new().create(true).append(true).open(log_path) {
                let _ = writeln!(
                    f,
                    "{now_unix}\tdataset={}\tsplit={}\tstage={}\tqueries={}",
                    config.dataset_name,
                    config.split.as_str(),
                    system.stage_id(),
                    selected.len()
                );
            }
        }
    }

    let mut all_metrics = Vec::with_capacity(selected.len());
    let mut by_primary: HashMap<EvalSlice, Vec<QueryMetrics>> = HashMap::new();
    let mut by_multi: HashMap<EvalSlice, Vec<QueryMetrics>> = HashMap::new();
    let mut latencies_ms = Vec::with_capacity(selected.len());
    // macOS hands freed allocator pages back lazily, so one end-of-run sample swings by
    // ±400 MiB; the median over per-query samples is the stable warm footprint.
    let (mut footprints, mut residents) = (Vec::new(), Vec::new());

    for q in &selected {
        let t0 = Instant::now();
        let raw_hits = system.search(q, config.top_k)?;
        let elapsed_ms = t0.elapsed().as_secs_f64() * 1000.0;
        latencies_ms.push(elapsed_ms);
        footprints.extend(current_memory_footprint_bytes());
        residents.extend(current_resident_bytes());

        let mut resolved_hashes = Vec::with_capacity(raw_hits.len());
        for hit in raw_hits {
            match hit {
                RankedFileHit::ContentBlake3(h) => resolved_hashes.push(h),
                RankedFileHit::FilePath(p) => {
                    if let Some(h) = corpus.resolve_path_to_blake3(&p) {
                        resolved_hashes.push(h.to_string());
                    }
                }
            }
        }

        let m = evaluate_single_query(q, &resolved_hashes);
        all_metrics.push(m);
        by_primary.entry(q.primary_slice).or_default().push(m);
        for slice in q.effective_slices() {
            by_multi.entry(slice).or_default().push(m);
        }
    }

    let mut by_primary_slice = BTreeMap::new();
    let mut by_multi_slice = BTreeMap::new();
    for s in EvalSlice::ALL {
        let p_items = by_primary.get(&s).map(Vec::as_slice).unwrap_or(&[]);
        by_primary_slice.insert(s.as_str().to_string(), SliceMetrics::from_items(p_items));
        let m_items = by_multi.get(&s).map(Vec::as_slice).unwrap_or(&[]);
        by_multi_slice.insert(s.as_str().to_string(), SliceMetrics::from_items(m_items));
    }

    let mut system_cost = system.system_cost_override().unwrap_or_default();
    system_cost.phys_footprint_mib = median_mib(&mut footprints);
    system_cost.resident_mib = median_mib(&mut residents);
    system_cost.corpus_files = corpus.len();

    Ok(EvalRunReport {
        stage_id: system.stage_id().to_string(),
        dataset_name: config.dataset_name.clone(),
        split_evaluated: config.split.as_str().to_string(),
        timestamp_unix: now_unix,
        overall: SliceMetrics::from_items(&all_metrics),
        per_query: BTreeMap::from([
            ("recall_at_1".into(), all_metrics.iter().map(|m| m.recall_at_1).collect()),
            ("recall_at_5".into(), all_metrics.iter().map(|m| m.recall_at_5).collect()),
            ("mrr_at_10".into(), all_metrics.iter().map(|m| m.mrr_at_10).collect()),
        ]),
        by_primary_slice,
        by_multi_slice,
        latency: LatencySummary::from_durations_ms(&latencies_ms),
        system_cost,
    })
}

/// Floor sanity-check baseline: returns 0 results for every query.
pub struct NullSearchSystem;

impl SearchSystem for NullSearchSystem {
    fn stage_id(&self) -> &str {
        "null-floor"
    }

    fn search(&self, _query: &EvalQuery, _top_k: usize) -> Result<Vec<RankedFileHit>> {
        Ok(Vec::new())
    }
}

/// Ceiling sanity-check system: returns only ground-truth `qrels` that actually exist on disk
/// in `corpus`, ordered by descending relevance grade (`2` then `1`).
/// Verifies 100% corpus-to-qrel integrity (`NDCG@5 == 1.000` iff every qrel file exists on disk).
pub struct OracleSearchSystem<'a> {
    pub corpus: &'a CorpusHashIndex,
}

impl SearchSystem for OracleSearchSystem<'_> {
    fn stage_id(&self) -> &str {
        "oracle-ceiling"
    }

    fn search(&self, query: &EvalQuery, top_k: usize) -> Result<Vec<RankedFileHit>> {
        let mut present: Vec<(u8, String)> = query
            .qrels
            .iter()
            .filter(|q| q.grade > 0 && self.corpus.contains_blake3(&q.content_blake3))
            .map(|q| (q.grade, q.content_blake3.clone()))
            .collect();
        present.sort_by(|a, b| b.0.cmp(&a.0));
        Ok(present
            .into_iter()
            .take(top_k)
            .map(|(_, h)| RankedFileHit::ContentBlake3(h))
            .collect())
    }
}

/// Diagnostic lexical filename/path substring probe (verifies anti-leakage hardness of non-nav slices).
pub struct FilenameProbeSystem<'a> {
    pub corpus: &'a CorpusHashIndex,
}

impl SearchSystem for FilenameProbeSystem<'_> {
    fn stage_id(&self) -> &str {
        "filename-probe"
    }

    fn search(&self, query: &EvalQuery, top_k: usize) -> Result<Vec<RankedFileHit>> {
        let tokens: Vec<String> = query
            .query
            .to_lowercase()
            .split(|c: char| !c.is_alphanumeric() && c != '_' && c != '.' && c != '-')
            .filter(|t| t.len() >= 3)
            .map(ToString::to_string)
            .collect();

        if tokens.is_empty() {
            return Ok(Vec::new());
        }

        let mut scored: Vec<(usize, &Path)> = self
            .corpus
            .entries()
            .iter()
            .filter_map(|e| {
                let mut pts = 0usize;
                let rel_low = e.rel_path.to_lowercase();
                for tok in &tokens {
                    if e.filename_lower == *tok {
                        pts += 10;
                    } else if e.filename_lower.contains(tok) {
                        pts += 4;
                    } else if rel_low.contains(tok) {
                        pts += 1;
                    }
                }
                (pts > 0).then_some((pts, e.abs_path.as_path()))
            })
            .collect();

        scored.sort_by(|a, b| b.0.cmp(&a.0));
        Ok(scored
            .into_iter()
            .take(top_k)
            .map(|(_, p)| RankedFileHit::FilePath(p.to_path_buf()))
            .collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::report::render_markdown_report;
    use crate::schema::QrelEntry;

    #[test]
    fn test_split_is_blocked_unless_explicitly_unlocked_and_report_never_leaks_private_strings() {
        let dir = tempfile::tempdir().unwrap();
        let secret_file = dir.path().join("SUPER_SECRET_FILENAME_991.pdf");
        std::fs::write(&secret_file, b"secret-body").unwrap();
        let corpus = CorpusHashIndex::scan_root(dir.path()).unwrap();
        let b3 = corpus.entries()[0].content_blake3.clone();

        let queries = vec![
            EvalQuery {
                query_id: "pers_1".into(),
                split: EvalSplit::Dev,
                query: "MY_PRIVATE_QUERY_STRING_771".into(),
                query_lang: "de".into(),
                primary_slice: EvalSlice::OpaqueName,
                slices: vec![],
                source: "memory_diary".into(),
                scope: Vec::new(),
                qrels: vec![QrelEntry {
                    content_blake3: b3.clone(),
                    grade: 2,
                    doc_id: None,
                }],
            },
            EvalQuery {
                query_id: "pers_2".into(),
                split: EvalSplit::Test,
                query: "FROZEN_TEST_QUERY_882".into(),
                query_lang: "de".into(),
                primary_slice: EvalSlice::ExactNav,
                slices: vec![],
                source: "flashcard_5s".into(),
                scope: Vec::new(),
                qrels: vec![QrelEntry {
                    content_blake3: b3.clone(),
                    grade: 2,
                    doc_id: None,
                }],
            },
        ];

        let oracle = OracleSearchSystem { corpus: &corpus };

        // 1. Evaluating TestOnly without unlock MUST fail closed!
        let locked_cfg = EvalRunConfig {
            dataset_name: "personal".into(),
            split: SplitSelection::TestOnly,
            unlock_frozen_test_split: false,
            audit_log_path: None,
            top_k: 20,
        };
        assert!(run_evaluation(&oracle, &queries, &corpus, &locked_cfg).is_err());

        // 2. Evaluating DevOnly succeeds and leaks 0 private strings in JSON & Markdown!
        let dev_cfg = EvalRunConfig {
            dataset_name: "personal".into(),
            split: SplitSelection::DevOnly,
            unlock_frozen_test_split: false,
            audit_log_path: None,
            top_k: 20,
        };
        let report = run_evaluation(&oracle, &queries, &corpus, &dev_cfg).unwrap();
        assert_eq!(report.overall.query_count, 1);
        assert_eq!(report.overall.recall_at_1, 1.0);

        let json_out = serde_json::to_string_pretty(&report).unwrap();
        let md_out = render_markdown_report(&report);
        for leaked_probe in [
            "SUPER_SECRET_FILENAME_991",
            "MY_PRIVATE_QUERY_STRING_771",
            "FROZEN_TEST_QUERY_882",
            b3.as_str(),
        ] {
            assert!(!json_out.contains(leaked_probe), "JSON leaked {leaked_probe}");
            assert!(!md_out.contains(leaked_probe), "Markdown leaked {leaked_probe}");
        }
    }
}

fn median_mib(samples: &mut [u64]) -> Option<f64> {
    samples.sort_unstable();
    samples.get(samples.len() / 2).map(|&b| b as f64 / (1024.0 * 1024.0))
}
