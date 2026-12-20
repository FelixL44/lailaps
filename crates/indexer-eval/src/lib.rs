//! Leak-free evaluation harness for `indexer-pur` (FEL-196, AGENTS.md Rules 3 & 4).
//!
//! Key guarantees:
//! - Ground truth is referenced via `content_blake3` with Graded Relevance (`2`, `1`, `0`),
//!   surviving file moves/renames without breaking annotations.
//! - Ranked predictions are deduplicated by `content_blake3` (highest rank wins) so byte-identical
//!   duplicate files on disk can never inflate `NDCG@k` above `1.0`.
//! - Frozen `test`-split guard: evaluating `test` is refused unless explicitly unlocked and audited.
//! - Privacy by construction: [`EvalRunReport`] contains only aggregated metrics, latency
//!   percentiles, and physical memory/disk numbers — zero query strings, filenames, paths, or hashes.

pub mod corpus;
pub mod harness;
pub mod metrics;
pub mod report;
pub mod schema;

pub use corpus::CorpusHashIndex;
pub use harness::{
    run_evaluation, EvalRunConfig, FilenameProbeSystem, NullSearchSystem, OracleSearchSystem,
    RankedFileHit, SearchSystem, SplitSelection,
};
pub use metrics::{
     evaluate_single_query, LatencySummary, QueryMetrics, SliceMetrics, SystemCostSummary,
};
pub use report::{render_markdown_report, EvalRunReport};
pub use schema::{load_queries_jsonl, EvalQuery, EvalSlice, EvalSplit, QrelEntry};
