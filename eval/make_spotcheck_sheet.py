#!/usr/bin/env python3
"""Generates a 30-query stratified manual UI Spot-Check sheet for Spotlight / Windows Search (PLAN.md §2).

For `eval/personal/queries.jsonl`, output MUST stay inside gitignored `eval/personal/`!
"""

from __future__ import annotations

import argparse
import json
from collections import defaultdict
from pathlib import Path

MANDATORY_SLICES = (
    "cross_lingual",
    "opaque_name",
    "scans_and_doc_photos",
    "photos_visual",
    "temporal_and_geo",
    "exact_nav",
)


def build_spotcheck_sheet(queries_path: Path, out_md: Path, per_slice: int = 5, split: str = "dev") -> None:
    if "personal" in str(queries_path) and "personal" not in str(out_md):
        raise RuntimeError(
            "PRIVACY ABORT: Spot-check sheet derived from `eval/personal/` MUST be written inside `eval/personal/`!"
        )

    rows = [
        json.loads(line)
        for line in queries_path.read_text(encoding="utf-8").splitlines()
        if line.strip() and not line.strip().startswith("#")
    ]
    by_slice: dict[str, list[dict]] = defaultdict(list)
    for r in rows:
        if r.get("split") == split:
            by_slice[r["primary_slice"]].append(r)

    lines = [
        f"# Manual Interactive OS-UI Spot-Check (30 Queries · split `{split}`)",
        "",
        "Ergänzung zu `B1` (`mdfind` / Windows Search Index) gemäß `PLAN.md` §2:",
        "Teste jede Query unverändert in der interaktiven **macOS Spotlight-UI (`⌘+Space`)** bzw. **Windows-Suche** und trage ein, auf welchem Rang (`1`, `2–5`, `>5 / miss`) die gesuchte `grade=2`-Datei erscheint.",
        "",
        "| # | Query-ID | Slice | Lang | Query | Spotlight UI Rang | Windows Search Rang | Notiz |",
        "| ---: | :--- | :--- | :--- | :--- | :---: | :---: | :--- |",
    ]
    idx = 0
    for sl in MANDATORY_SLICES:
        for r in by_slice[sl][:per_slice]:
            idx += 1
            q_esc = r["query"].replace("|", "\\|")
            lines.append(
                f"| {idx} | `{r['query_id']}` | `{sl}` | `{r['query_lang']}` | {q_esc} | [ ] | [ ] | |"
            )

    lines.extend([
        "",
        "## Auswertung (nach manuellem Durchlauf ausfüllen)",
        "- **Spotlight UI Recall@1:** `__/30` · **Recall@5:** `__/30`",
        "- **Windows Search UI Recall@1:** `__/30` · **Recall@5:** `__/30`",
        "",
    ])
    out_md.parent.mkdir(parents=True, exist_ok=True)
    out_md.write_text("\n".join(lines), encoding="utf-8")
    print(f"Wrote {idx}-query manual UI spot-check sheet -> {out_md}")


def main() -> None:
    ap = argparse.ArgumentParser(description="Generate 30-query manual Spotlight/Windows Search UI spot-check sheet.")
    ap.add_argument("--queries", type=Path, default=Path("eval/public/queries.jsonl"))
    ap.add_argument("--out-md", type=Path, default=Path("eval/public/reports/spotlight_spotcheck_dev.md"))
    ap.add_argument("--split", default="dev", choices=["dev"])
    ap.add_argument("--per-slice", type=int, default=5)
    args = ap.parse_args()
    build_spotcheck_sheet(args.queries, args.out_md, per_slice=args.per_slice, split=args.split)


if __name__ == "__main__":
    main()
