use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::metrics::{LatencySummary, SliceMetrics, SystemCostSummary};
use crate::schema::EvalSlice;

/// Aggregated evaluation report.
///
/// **Privacy invariant (AGENTS.md Rule 3):** Contains zero query texts, file paths, filenames,
/// or `content_blake3` hashes — safe to commit aggregated tables even from `eval/personal/` runs.
/// `per_query` holds bare scores, so JSON files from `eval/personal/` still stay in that folder.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EvalRunReport {
    pub stage_id: String,
    pub dataset_name: String,
    pub split_evaluated: String,
    pub timestamp_unix: u64,
    pub overall: SliceMetrics,
    /// `recall_at_1`, `recall_at_5` and `mrr_at_10` of every query in query-file order, for bootstrap
    /// intervals and paired comparisons between stages.
    #[serde(default)]
    pub per_query: BTreeMap<String, Vec<f64>>,
    pub by_primary_slice: BTreeMap<String, SliceMetrics>,
    pub by_multi_slice: BTreeMap<String, SliceMetrics>,
    pub latency: LatencySummary,
    pub system_cost: SystemCostSummary,
}

pub fn render_markdown_report(report: &EvalRunReport) -> String {
    let mut out = String::with_capacity(2048);
    out.push_str(&format!(
        "# Evaluation Report — Stage `{}` (`{}` · split `{}`)\n\n",
        report.stage_id, report.dataset_name, report.split_evaluated
    ));

    out.push_str("## 1. Retrieval Quality (Overall & Mandatory Slices)\n\n");
    out.push_str(
        "| Slice | Queries | Recall@1 | Recall@5 | Recall@20 | MRR@10 | NDCG@5 | NDCG@10 |\n",
    );
    out.push_str(
        "| :--- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |\n",
    );

    let fmt_row = |label: &str, m: &SliceMetrics| -> String {
        format!(
            "| **{}** | {} | {:.3} | {:.3} | {:.3} | {:.3} | {:.3} | {:.3} |\n",
            label,
            m.query_count,
            m.recall_at_1,
            m.recall_at_5,
            m.recall_at_20,
            m.mrr_at_10,
            m.ndcg_at_5,
            m.ndcg_at_10
        )
    };

    out.push_str(&fmt_row("OVERALL", &report.overall));
    for slice in EvalSlice::ALL {
        let key = slice.as_str();
        if let Some(m) = report.by_multi_slice.get(key) {
            out.push_str(&fmt_row(key, m));
        }
    }

    out.push_str("\n## 2. Query Latency & System Cost\n\n");
    out.push_str("| Metric | Value | Target Budget |\n");
    out.push_str("| :--- | ---: | :--- |\n");
    out.push_str(&format!(
        "| Warm `p50` latency | {:.2} ms | — |\n",
        report.latency.warm_p50_ms
    ));
    out.push_str(&format!(
        "| Warm `p95` latency | {:.2} ms | `< 120.00 ms` |\n",
        report.latency.warm_p95_ms
    ));
    out.push_str(&format!(
        "| Warm `p99` latency | {:.2} ms | — |\n",
        report.latency.warm_p99_ms
    ));
    out.push_str(&format!(
        "| Cold-Wake latency (1st query) | {:.2} ms | — |\n",
        report.latency.cold_wake_ms
    ));
    if let Some(ram) = report.system_cost.phys_footprint_mib {
        out.push_str(&format!(
            "| `phys_footprint` / Working Set RAM | {:.2} MiB | `<= 1331.20 MiB` (1.3 GB) |\n",
            ram
        ));
    }
    if let Some(ram) = report.system_cost.resident_mib {
        out.push_str(&format!("| Resident incl. mmap'd model weights | {ram:.2} MiB | — |\n"));
    }
    out.push_str(&format!(
        "| Corpus files | {} | — |\n",
        report.system_cost.corpus_files
    ));
    if let Some(disk) = report.system_cost.index_disk_mib {
        out.push_str(&format!("| Index size on disk | {:.2} MiB | — |\n", disk));
    }
    if let Some(kb) = report.system_cost.kb_per_file {
        out.push_str(&format!("| Index cost per file | {:.2} KiB/file | — |\n", kb));
    }
    if let Some(peak) = report.system_cost.peak_index_ram_mib {
        out.push_str(&format!("| Peak indexing RAM | {:.2} MiB | — |\n", peak));
    }
    if let Some(dpm) = report.system_cost.docs_per_min {
        out.push_str(&format!("| Indexing throughput (all files) | {:.0} files/min | — |\n", dpm));
    }
    if let Some(ppm) = report.system_cost.photos_per_min {
        out.push_str(&format!("| Photo EXIF throughput | {:.0} photos/min | — |\n", ppm));
    }

    out
}
