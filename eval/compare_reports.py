#!/usr/bin/env python3
"""Renders a side-by-side Markdown ablation comparison table from EvalRunReport JSON files."""

from __future__ import annotations

import argparse
import json
import math
from pathlib import Path

import numpy as np

MANDATORY_SLICES = (
    "cross_lingual",
    "opaque_name",
    "scans_and_doc_photos",
    "photos_visual",
    "temporal_and_geo",
    "exact_nav",
)


REFERENCE = "S5-priors-event-geo"  # the shipped system


def bootstrap_ci(values: np.ndarray, resamples: int = 10_000) -> tuple[float, float]:
    """95 % percentile bootstrap over queries (fixed seed, so tables are reproducible)."""
    idx = np.random.default_rng(204).integers(0, len(values), size=(resamples, len(values)))
    lo, hi = np.percentile(values[idx].mean(axis=1), [2.5, 97.5])
    return float(lo), float(hi)


def sign_test(diff: np.ndarray) -> float:
    """Exact two-sided sign test on paired per-query differences (ties dropped). On 0/1 scores this
    is the exact McNemar test."""
    wins, losses = int((diff > 0).sum()), int((diff < 0).sum())
    n = wins + losses
    return min(1.0, 2 * sum(math.comb(n, k) for k in range(min(wins, losses) + 1)) / 2**n)


def uncertainty_lines(reports: list[dict]) -> list[str]:
    ref = next((r for r in reports if r["stage_id"] == REFERENCE and r.get("per_query")), None)
    if ref is None or not all(r.get("per_query") for r in reports):
        return []
    lines = [
        "",
        f"## 3. Uncertainty (95 % bootstrap over {ref['overall']['query_count']} queries, 10,000 resamples)",
        "",
        f"Δ is paired per query against `{REFERENCE}`. `+/−` counts queries whose top hit is right only here / "
        "only in the reference; `p` is the exact sign test on those (no correction for the number of rows).",
        "",
        "| Stage | R@1 | MRR@10 | Δ R@1 | Δ MRR@10 | R@1 +/− | p |",
        "| :--- | ---: | ---: | ---: | ---: | ---: | ---: |",
    ]
    for r in reports:
        r1, mrr = (np.array(r["per_query"][m]) for m in ("recall_at_1", "mrr_at_10"))
        d1, dm = (np.array(ref["per_query"][m]) for m in ("recall_at_1", "mrr_at_10"))
        d1, dm = r1 - d1, mrr - dm
        cells = ["{:.3f} [{:.2f}, {:.2f}]".format(v.mean(), *bootstrap_ci(v)) for v in (r1, mrr)]
        if r is ref:
            cells += ["—"] * 4
        else:
            cells += ["{:+.3f} [{:+.2f}, {:+.2f}]".format(d.mean(), *bootstrap_ci(d)) for d in (d1, dm)]
            cells += [f"{(d1 > 0).sum()}/{(d1 < 0).sum()}", f"{p:.3f}" if (p := sign_test(d1)) >= 0.001 else "< 0.001"]
        lines.append(f"| `{r['stage_id']}` | " + " | ".join(cells) + " |")
    return lines


def render_comparison_markdown(reports: list[dict]) -> str:
    if not reports:
        raise ValueError("No report JSON files provided.")

    dataset = reports[0]["dataset_name"]
    split = reports[0]["split_evaluated"]
    corpus_files = reports[0]["system_cost"]["corpus_files"]

    lines = [
        f"# Baseline & Ablation Comparison (`{dataset}` · split `{split}` · {corpus_files} files)",
        "",
        "## 1. Overall Quality, Latency & Footprint",
        "",
        "| Stage | R@1 | R@5 | R@20 | MRR@10 | NDCG@5 | Warm p50 | Warm p95 | RAM (MiB) | Resident (MiB) | Index (MiB) |",
        "| :--- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |",
    ]
    for r in reports:
        ov = r["overall"]
        lat = r["latency"]
        sc = r["system_cost"]
        ram = f"{sc['phys_footprint_mib']:.1f}" if sc.get("phys_footprint_mib") is not None else "—"
        res = f"{sc['resident_mib']:.1f}" if sc.get("resident_mib") is not None else "—"
        disk = f"{sc['index_disk_mib']:.2f}" if sc.get("index_disk_mib") is not None else "—"
        lines.append(
            f"| `{r['stage_id']}` | **{ov['recall_at_1']:.3f}** | {ov['recall_at_5']:.3f} | "
            f"{ov['recall_at_20']:.3f} | {ov['mrr_at_10']:.3f} | {ov['ndcg_at_5']:.3f} | "
            f"{lat['warm_p50_ms']:.2f} ms | {lat['warm_p95_ms']:.2f} ms | {ram} | {res} | {disk} |"
        )

    lines.extend([
        "",
        "## 2. Recall@1 Breakdown by Mandatory Slice",
        "",
        "| Stage | "
        + " | ".join(f"`{s}` (n={reports[0]['by_multi_slice'][s]['query_count']})" for s in MANDATORY_SLICES)
        + " |",
        "| :--- | " + " | ".join("---:" for _ in MANDATORY_SLICES) + " |",
    ])
    for r in reports:
        bm = r.get("by_multi_slice") or {}
        vals = [f"{bm.get(s, {}).get('recall_at_1', 0.0):.3f}" for s in MANDATORY_SLICES]
        lines.append(f"| `{r['stage_id']}` | " + " | ".join(vals) + " |")

    lines.extend(uncertainty_lines(reports))
    lines.append("")
    return "\n".join(lines)


def main() -> None:
    ap = argparse.ArgumentParser(description="Build side-by-side Markdown comparison from EvalRunReport JSONs.")
    ap.add_argument("report_jsons", type=Path, nargs="+")
    ap.add_argument("--out-md", type=Path, required=True)
    args = ap.parse_args()

    reports = [json.loads(p.read_text(encoding="utf-8")) for p in args.report_jsons]
    md = render_comparison_markdown(reports)
    args.out_md.parent.mkdir(parents=True, exist_ok=True)
    args.out_md.write_text(md, encoding="utf-8")
    print(md)


if __name__ == "__main__":
    main()
