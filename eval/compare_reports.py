#!/usr/bin/env python3
"""Renders a side-by-side Markdown ablation comparison table from EvalRunReport JSON files."""

from __future__ import annotations

import argparse
import json
from pathlib import Path

MANDATORY_SLICES = (
    "cross_lingual",
    "opaque_name",
    "scans_and_doc_photos",
    "photos_visual",
    "temporal_and_geo",
    "exact_nav",
)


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
        "| Stage | " + " | ".join(f"`{s}`" for s in MANDATORY_SLICES) + " |",
        "| :--- | " + " | ".join("---:" for _ in MANDATORY_SLICES) + " |",
    ])
    for r in reports:
        bm = r.get("by_multi_slice") or {}
        vals = [f"{bm.get(s, {}).get('recall_at_1', 0.0):.3f}" for s in MANDATORY_SLICES]
        lines.append(f"| `{r['stage_id']}` | " + " | ".join(vals) + " |")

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
