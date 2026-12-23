#!/usr/bin/env python3
"""Draws Recall@1 against latency and memory from report JSONs as one SVG (FEL-204)."""

from __future__ import annotations

import argparse
import json
import math
from pathlib import Path

import numpy as np

from compare_reports import bootstrap_ci

# `phys_footprint` leaves out memory-mapped GGUF weights, which would make the 4B model look free.
# Sizes in MiB from crates/indexer-core/src/artifacts.rs.
GGUF_MIB = {"s1": 605.2, "s2": 609.5, "s3": 609.5, "s4": 609.5, "s5": 609.5, "s6": 1219.1, "s7": 4081.4}

SHIPPED = "s5-priors"  # always labelled

W, H, PANEL_W, TOP, BOTTOM = 980, 470, 400, 78, 60
LEFTS = (62, 552)
STYLE = """
  svg { background: #fcfcfb; font: 12px system-ui, sans-serif }
  .t { fill: #0b0b0b } .s { fill: #52514e } .grid { stroke: #e4e3df } .budget { stroke: #52514e; stroke-dasharray: 4 4 }
  .on { fill: #2a78d6; stroke: #fcfcfb; stroke-width: 2 } .off { fill: #a3a29c; stroke: #fcfcfb; stroke-width: 2 }
  .front { stroke: #2a78d6; stroke-width: 2; fill: none } .ci { stroke: #2a78d6; opacity: .35; stroke-width: 2 }
  @media (prefers-color-scheme: dark) {
    svg { background: #1a1a19 } .t { fill: #f0efec } .s { fill: #c3c2b7 } .grid { stroke: #383835 } .budget { stroke: #c3c2b7 }
    .on { fill: #3987e5; stroke: #1a1a19 } .off { fill: #7c7b75; stroke: #1a1a19 } .front, .ci { stroke: #3987e5 }
  }
"""  # fmt: skip


def frontier(points: list[tuple[str, float, float]]) -> list[tuple[str, float, float]]:
    """Points no other point beats on both axes: cheaper-or-equal and strictly better."""
    out: list[tuple[str, float, float]] = []
    for p in sorted(points, key=lambda p: (p[1], -p[2])):
        if not out or p[2] > out[-1][2]:
            out.append(p)
    return out


def panel(left: int, title: str, ticks: list[float], budget: float, budget_label: str, points, cis) -> list[str]:
    lo, hi = math.log10(ticks[0]), math.log10(ticks[-1])
    x = lambda v: left + PANEL_W * (math.log10(min(max(v, ticks[0]), ticks[-1])) - lo) / (hi - lo)  # noqa: E731
    y = lambda v: H - BOTTOM - (H - TOP - BOTTOM) * v  # noqa: E731
    svg = [f'<text class="t" x="{left}" y="{TOP - 16}" font-weight="600">{title}</text>']
    for r in (0, 0.2, 0.4, 0.6, 0.8, 1.0):
        svg.append(f'<line class="grid" x1="{left}" x2="{left + PANEL_W}" y1="{y(r):.1f}" y2="{y(r):.1f}"/>')
        svg.append(f'<text class="s" x="{left - 8}" y="{y(r) + 4:.1f}" text-anchor="end">{r:.1f}</text>')
    for t in ticks:
        svg.append(f'<text class="s" x="{x(t):.1f}" y="{H - BOTTOM + 20}" text-anchor="middle">{t:,g}</text>')
    svg.append(f'<line class="budget" x1="{x(budget):.1f}" x2="{x(budget):.1f}" y1="{y(1):.1f}" y2="{y(0):.1f}"/>')
    svg.append(f'<text class="s" x="{x(budget) - 5:.1f}" y="{y(0) - 6:.1f}" text-anchor="end">{budget_label}</text>')

    front = frontier(points)
    path = " ".join(f"{'L' if i else 'M'}{x(c):.1f},{y(r):.1f}" for i, (_, c, r) in enumerate(front))
    svg.append(f'<path class="front" d="{path}"/>')
    for name, c, _ in front:
        if name in cis:
            svg.append(f'<line class="ci" x1="{x(c):.1f}" x2="{x(c):.1f}" y1="{y(cis[name][0]):.1f}" y2="{y(cis[name][1]):.1f}"/>')
    boxes = [(x(c) - 6, y(r) - 6, x(c) + 6, y(r) + 6) for _, c, r in points]
    boxes.append((x(budget) - 2, y(1), x(budget) + 2, y(0)))
    for (_, c0, r0), (_, c1, r1) in zip(front, front[1:]):  # labels stay off the frontier line
        for i in range(41):
            px, py = x(c0) + (x(c1) - x(c0)) * i / 40, y(r0) + (y(r1) - y(r0)) * i / 40
            boxes.append((px - 2, py - 2, px + 2, py + 2))
    for name, c, r in sorted(points, key=lambda p: p in front):  # frontier marks on top
        cls = "on" if (name, c, r) in front else "off"
        svg.append(f'<circle class="{cls}" cx="{x(c):.1f}" cy="{y(r):.1f}" r="5"><title>{name}: {c:,.1f}, R@1 {r:.3f}</title></circle>')
    for name, c, r in sorted(points, key=lambda p: (p[0] != SHIPPED, p not in front)):
        w = 6.4 * len(name)
        # First free spot around the mark; a label without room is left to the tooltip and the table.
        spots = [(9, 4), (-9 - w, 4), (-w / 2, -10), (-w / 2, 19)]
        if (name, c, r) in front:  # diagonal spots could be read as the label of a neighbour
            spots += [(-18, -24), (9, -9), (9, 17), (-9 - w, -9), (-9 - w, 17)]
        for dx, dy in spots:
            bx = (x(c) + dx, y(r) + dy - 10, x(c) + dx + w, y(r) + dy + 2)
            inside = bx[0] > left and bx[2] < left + PANEL_W + 20
            if inside and not any(bx[0] < b[2] and b[0] < bx[2] and bx[1] < b[3] and b[1] < bx[3] for b in boxes):
                boxes.append(bx)
                cls = "t" if (name, c, r) in front else "s"
                svg.append(f'<text class="{cls}" x="{bx[0]:.1f}" y="{y(r) + dy:.1f}">{name}</text>')
                break
    return svg


def render(quality: dict[str, dict], cost: dict[str, dict], note: str) -> str:
    r1 = {n: r["overall"]["recall_at_1"] for n, r in quality.items() if n in cost}
    cis = {n: bootstrap_ci(np.array(q["per_query"]["recall_at_1"])) for n, q in quality.items() if q.get("per_query")}
    latency = [(n, cost[n]["latency"]["warm_p95_ms"], v) for n, v in r1.items()]
    # B0/B1 run inside the OS search service, whose memory is not measured here.
    memory = [
        (n, cost[n]["system_cost"]["phys_footprint_mib"] + GGUF_MIB.get(n[:2], 0.0), v)
        for n, v in r1.items()
        if n not in ("b0", "b1")
    ]
    svg = [
        f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {W} {H}" role="img" aria-label="Recall@1 against latency and memory">',
        f"<style>{STYLE}</style>",
        f'<text class="t" x="{LEFTS[0]}" y="24" font-size="15" font-weight="600">Recall@1 against query cost</text>',
        f'<text class="s" x="{LEFTS[0]}" y="42">{note} Blue: Pareto frontier with 95 % bootstrap interval. Grey: dominated.</text>',
        *panel(LEFTS[0], "Warm p95 latency (ms, log scale)", [0.1, 1, 10, 100, 1000, 3000], 120, "120 ms", latency, cis),
        *panel(LEFTS[1], "Footprint + model weights (MiB, log scale)", [20, 100, 500, 2000, 10000], 1331, "1.3 GB", memory, cis),
        "</svg>",
    ]
    return "\n".join(svg) + "\n"


def load(folder: Path, split: str) -> dict[str, dict]:
    out = {}
    for p in sorted(folder.glob(f"{split}_*.json")):
        name = p.stem.removeprefix(f"{split}_")
        # Only ladder stages: no calibration files, leave-one-out, scoped or historic reports.
        if name[:1] in "bs" and "." not in name and "_" not in name and name not in ("s5-loo", "run"):
            out[name] = json.loads(p.read_text(encoding="utf-8"))
    return out


def main() -> None:
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("reports", type=Path, help="folder with <split>_<stage>.json")
    ap.add_argument("--split", default="dev")
    ap.add_argument("--cost-dir", type=Path, help="take latency and memory from these reports instead")
    ap.add_argument("--out-svg", type=Path, required=True)
    args = ap.parse_args()
    quality = load(args.reports, args.split)
    cost = load(args.cost_dir, args.split) if args.cost_dir else quality
    n = next(iter(quality.values()))["overall"]["query_count"]
    args.out_svg.write_text(render(quality, cost, f"Split {args.split}, {n} queries."), encoding="utf-8")
    print(f"==> {args.out_svg}")


if __name__ == "__main__":
    main()
