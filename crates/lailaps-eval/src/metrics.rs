use std::collections::{HashMap, HashSet};

use serde::{Deserialize, Serialize};

use crate::schema::EvalQuery;

#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize)]
pub struct QueryMetrics {
    /// Strict Known-Item Recall@1 (`grade == 2` at rank 1).
    pub recall_at_1: f64,
    /// Strict Known-Item Recall@5 (at least one `grade == 2` in top 5).
    pub recall_at_5: f64,
    /// Strict Known-Item Recall@20 (reranker candidate ceiling: `grade == 2` in top 20).
    pub recall_at_20: f64,
    /// Lenient Recall@5 (any `grade >= 1`, e.g. older version or burst photo in top 5).
    pub lenient_recall_at_5: f64,
    /// Strict Mean Reciprocal Rank@10 (`1 / rank` of first `grade == 2` in top 10).
    pub mrr_at_10: f64,
    /// Graded NDCG@5 with exponential gain `2^grade - 1` (`grade 2 -> 3`, `grade 1 -> 1`).
    pub ndcg_at_5: f64,
    /// Graded NDCG@10 with exponential gain `2^grade - 1`.
    pub ndcg_at_10: f64,
}

#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize)]
pub struct SliceMetrics {
    pub query_count: usize,
    pub recall_at_1: f64,
    pub recall_at_5: f64,
    pub recall_at_20: f64,
    pub lenient_recall_at_5: f64,
    pub mrr_at_10: f64,
    pub ndcg_at_5: f64,
    pub ndcg_at_10: f64,
}

impl SliceMetrics {
    pub fn from_items(items: &[QueryMetrics]) -> Self {
        if items.is_empty() {
            return Self::default();
        }
        let n = items.len() as f64;
        Self {
            query_count: items.len(),
            recall_at_1: items.iter().map(|m| m.recall_at_1).sum::<f64>() / n,
            recall_at_5: items.iter().map(|m| m.recall_at_5).sum::<f64>() / n,
            recall_at_20: items.iter().map(|m| m.recall_at_20).sum::<f64>() / n,
            lenient_recall_at_5: items.iter().map(|m| m.lenient_recall_at_5).sum::<f64>() / n,
            mrr_at_10: items.iter().map(|m| m.mrr_at_10).sum::<f64>() / n,
            ndcg_at_5: items.iter().map(|m| m.ndcg_at_5).sum::<f64>() / n,
            ndcg_at_10: items.iter().map(|m| m.ndcg_at_10).sum::<f64>() / n,
        }
    }
}

#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize)]
pub struct LatencySummary {
    pub query_count: usize,
    /// First-query latency (cold caches / daemon wake).
    pub cold_wake_ms: f64,
    pub warm_p50_ms: f64,
    pub warm_p95_ms: f64,
    pub warm_p99_ms: f64,
    pub warm_mean_ms: f64,
}

impl LatencySummary {
    pub fn from_durations_ms(samples_ms: &[f64]) -> Self {
        if samples_ms.is_empty() {
            return Self::default();
        }
        let cold_wake_ms = samples_ms[0];
        let warm_slice = if samples_ms.len() > 1 {
            &samples_ms[1..]
        } else {
            samples_ms
        };
        let mut sorted = warm_slice.to_vec();
        sorted.sort_by(|a, b| a.total_cmp(b));
        let warm_mean_ms = sorted.iter().sum::<f64>() / (sorted.len() as f64);

        Self {
            query_count: samples_ms.len(),
            cold_wake_ms,
            warm_p50_ms: percentile_sorted(&sorted, 0.50),
            warm_p95_ms: percentile_sorted(&sorted, 0.95),
            warm_p99_ms: percentile_sorted(&sorted, 0.99),
            warm_mean_ms,
        }
    }
}

fn percentile_sorted(sorted: &[f64], q: f64) -> f64 {
    if sorted.is_empty() {
        return 0.0;
    }
    if sorted.len() == 1 {
        return sorted[0];
    }
    let pos = (q.clamp(0.0, 1.0) * ((sorted.len() - 1) as f64)).round() as usize;
    sorted[pos.min(sorted.len() - 1)]
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct SystemCostSummary {
    /// Physical RAM footprint (`ri_phys_footprint` on macOS / Private Working Set on Windows).
    pub phys_footprint_mib: Option<f64>,
    /// Resident set incl. memory-mapped model weights (what the warm models really occupy).
    #[serde(default)]
    pub resident_mib: Option<f64>,
    pub peak_index_ram_mib: Option<f64>,
    pub index_disk_mib: Option<f64>,
    pub kb_per_file: Option<f64>,
    pub corpus_files: usize,
    pub docs_per_min: Option<f64>,
    pub photos_per_min: Option<f64>,
}

/// Evaluates ranked `content_blake3` predictions for a single query.
///
/// Deduplicates `ranked_blake3` preserving first-seen rank order so duplicate copies of the
/// same file on disk cannot double-count DCG gains beyond IDCG.
pub fn evaluate_single_query(query: &EvalQuery, ranked_blake3: &[String]) -> QueryMetrics {
    let mut grade_map: HashMap<&str, u8> = HashMap::with_capacity(query.qrels.len());
    let mut ideal_grades: Vec<u8> = Vec::new();
    let mut total_strict_targets = 0usize;
    let mut total_lenient_targets = 0usize;

    for q in &query.qrels {
        grade_map.insert(q.content_blake3.as_str(), q.grade);
        if q.grade > 0 {
            ideal_grades.push(q.grade);
            total_lenient_targets += 1;
        }
        if q.grade == 2 {
            total_strict_targets += 1;
        }
    }
    ideal_grades.sort_unstable_by(|a, b| b.cmp(a));

    let mut dedup_grades: Vec<u8> = Vec::with_capacity(ranked_blake3.len().min(20));
    let mut seen: HashSet<&str> = HashSet::with_capacity(ranked_blake3.len().min(32));
    for h in ranked_blake3 {
        if seen.insert(h.as_str()) {
            let g = grade_map.get(h.as_str()).copied().unwrap_or(0);
            dedup_grades.push(g);
            if dedup_grades.len() >= 20 {
                break;
            }
        }
    }

    let strict_recall = |k: usize| -> f64 {
        if total_strict_targets == 0 {
            return 0.0;
        }
        let found = dedup_grades
            .iter()
            .take(k)
            .filter(|&&g| g == 2)
            .count();
        // Known-item recall: fraction of grade-2 targets retrieved in top-k (1.0 for single-target known-item).
        (found as f64) / (total_strict_targets as f64)
    };

    let lenient_recall_at_5 = if total_lenient_targets == 0 {
        0.0
    } else {
        let hit = dedup_grades.iter().take(5).any(|&g| g >= 1);
        if hit { 1.0 } else { 0.0 }
    };

    let mrr_at_10 = dedup_grades
        .iter()
        .take(10)
        .position(|&g| g == 2)
        .map(|idx| 1.0 / ((idx + 1) as f64))
        .unwrap_or(0.0);

    QueryMetrics {
        recall_at_1: strict_recall(1),
        recall_at_5: strict_recall(5),
        recall_at_20: strict_recall(20),
        lenient_recall_at_5,
        mrr_at_10,
        ndcg_at_5: compute_ndcg(&dedup_grades, &ideal_grades, 5),
        ndcg_at_10: compute_ndcg(&dedup_grades, &ideal_grades, 10),
    }
}

fn gain(grade: u8) -> f64 {
    match grade {
        0 => 0.0,
        g => ((1u32 << g) - 1) as f64,
    }
}

fn compute_dcg(grades: &[u8], k: usize) -> f64 {
    grades
        .iter()
        .take(k)
        .enumerate()
        .map(|(idx, &g)| {
            if g == 0 {
                0.0
            } else {
                gain(g) / ((idx + 2) as f64).log2()
            }
        })
        .sum()
}

fn compute_ndcg(actual_grades: &[u8], ideal_grades_desc: &[u8], k: usize) -> f64 {
    let idcg = compute_dcg(ideal_grades_desc, k);
    if idcg <= 0.0 {
        return 0.0;
    }
    let val = (compute_dcg(actual_grades, k) / idcg).clamp(0.0, 1.0);
    if val == 0.0 { 0.0 } else { val }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::schema::{EvalSlice, EvalSplit, QrelEntry};

    fn sample_query() -> EvalQuery {
        EvalQuery {
            query_id: "q1".into(),
            split: EvalSplit::Dev,
            query: "Mietvertrag Guadalajara".into(),
            query_lang: "de".into(),
            primary_slice: EvalSlice::CrossLingual,
            slices: vec![],
            source: "synthetic_public".into(),
            scope: Vec::new(),
            qrels: vec![
                QrelEntry {
                    content_blake3: "a".repeat(64),
                    grade: 2,
                    doc_id: None,
                },
                QrelEntry {
                    content_blake3: "b".repeat(64),
                    grade: 1,
                    doc_id: None,
                },
            ],
        }
    }

    #[test]
    fn duplicate_hashes_never_push_ndcg_above_one() {
        let q = sample_query();
        let h2 = "a".repeat(64);
        let h1 = "b".repeat(64);
        let m = evaluate_single_query(&q, &[h2.clone(), h2.clone(), h2, h1]);
        assert!((m.recall_at_1 - 1.0).abs() < 1e-9);
        assert!((m.mrr_at_10 - 1.0).abs() < 1e-9);
        assert!((m.ndcg_at_5 - 1.0).abs() < 1e-9);
    }

    #[test]
    fn older_version_at_rank_1_scores_zero_strict_recall1_but_partial_ndcg() {
        let q = sample_query();
        let h2 = "a".repeat(64);
        let h1 = "b".repeat(64);
        let m = evaluate_single_query(&q, &[h1, "c".repeat(64), h2]);
        assert_eq!(m.recall_at_1, 0.0);
        assert_eq!(m.recall_at_5, 1.0);
        assert!((m.mrr_at_10 - (1.0 / 3.0)).abs() < 1e-9);
        assert!(m.ndcg_at_5 > 0.5 && m.ndcg_at_5 < 0.9);
    }
}
