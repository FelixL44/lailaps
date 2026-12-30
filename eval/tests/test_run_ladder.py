from __future__ import annotations

import json
import sys
from pathlib import Path

import numpy as np
import pytest

sys.path.insert(0, str(Path(__file__).resolve().parent.parent))

import run_ladder
from compare_reports import MANDATORY_SLICES, REFERENCE, bootstrap_ci, render_comparison_markdown, sign_test


def fake_report(stage: str, r1: list[float], ndcg: float = 1.0) -> dict:
    m = {k: float(np.mean(r1)) for k in ("recall_at_1", "recall_at_5", "recall_at_20", "mrr_at_10")}
    m |= {"ndcg_at_5": ndcg, "query_count": len(r1)}
    return {
        "stage_id": stage,
        "dataset_name": "public",
        "split_evaluated": "test",
        "overall": m,
        "per_query": {"recall_at_1": r1, "recall_at_5": r1, "mrr_at_10": r1},
        "by_multi_slice": {s: m for s in MANDATORY_SLICES},
        "latency": {"warm_p50_ms": 1.0, "warm_p95_ms": 2.0},
        "system_cost": {"corpus_files": 3},
    }


def test_official_run_refuses_without_confirmation_or_when_reports_exist(tmp_path: Path):
    def check(confirm="yes", resume=False, commit="abc", dirty=False):
        run_ladder.check_test_run([tmp_path], confirm, resume, commit, dirty)

    check()
    for bad in ({"confirm": ""}, {"confirm": "1"}, {"dirty": True}):
        with pytest.raises(SystemExit, match="REFUSED"):
            check(**bad)

    (tmp_path / "dev_b0.json").write_text("{}")
    check()
    (tmp_path / "test_b0.json").write_text("{}")
    (tmp_path / "test_run.json").write_text('{"commit": "abc"}')
    with pytest.raises(SystemExit, match="REFUSED"):
        check()
    check(resume=True)
    with pytest.raises(SystemExit, match="interrupted run used commit"):
        check(resume=True, commit="def")


def test_ladder_resumes_only_missing_stages_and_writes_tables(tmp_path: Path, monkeypatch):
    ran = []

    def fake_stage(stage, split, queries, corpus, dataset, out):
        ran.append(stage)
        if stage == "b1" and ran.count("b1") == 1:
            raise RuntimeError("crash")
        stage_id = REFERENCE if stage in ("s5-priors", "s5-loo") else stage
        out.write_text(json.dumps(fake_report(stage_id, [1.0, 0.0, 1.0])))
        if stage == "s5-loo":
            out.with_suffix(".S5-no-dense.json").write_text(json.dumps(fake_report("S5-no-dense", [0.0, 0.0, 1.0])))
            out.with_suffix(".calibration.json").write_text("{}")

    monkeypatch.setattr(run_ladder, "run_stage", fake_stage)
    stages = ["oracle", "b0", "b1", "s5-priors", "s5-loo"]
    args = ("public", "test", tmp_path / "q", tmp_path, tmp_path, stages)
    with pytest.raises(RuntimeError):
        run_ladder.run_dataset(*args)
    assert (tmp_path / "test_run.json").is_file()
    run_ladder.run_dataset(*args)
    assert ran == ["oracle", "b0", "b1", "b1", "s5-priors", "s5-loo"]
    assert not list(tmp_path.glob("partial_*"))
    assert "`S5-no-dense` | 0.333" in (tmp_path / "test_loo_table.md").read_text()
    assert "`b1`" in (tmp_path / "test_ablation_table.md").read_text()


def test_personal_runs_measure_the_shipped_calibration(tmp_path: Path, monkeypatch):
    cmds = []
    monkeypatch.setattr(run_ladder.subprocess, "run", lambda cmd, **_: cmds.append(cmd))

    def shipped(dataset, stage):
        run_ladder.run_stage(stage, "dev", tmp_path, tmp_path, dataset, tmp_path / "r.json")
        return "--shipped-calibration" in cmds[-1]

    stages = ["b3", "s3-doc-vector", "s4-calibrated", "s5-priors", "s5-loo", "s6-routed-k5", "s7-hybrid-4b"]
    assert [s for s in stages if shipped("personal", s)] == ["s4-calibrated", "s5-priors", "s5-loo", "s6-routed-k5"]
    assert not any(shipped("public", s) for s in stages)


def test_missing_targets_stop_before_any_real_stage(tmp_path: Path, monkeypatch):
    def oracle(stage, split, queries, corpus, dataset, out):
        assert stage == "oracle"
        out.write_text(json.dumps(fake_report("oracle", [1.0, 0.0], ndcg=0.5)))

    monkeypatch.setattr(run_ladder, "run_stage", oracle)
    with pytest.raises(SystemExit, match="not in the corpus"):
        run_ladder.run_dataset("personal", "test", tmp_path, tmp_path, tmp_path, ["oracle", "b0"])
    assert not list(tmp_path.iterdir()), "nothing left that would block the real run"


def test_spotlight_check_counts_only_crawled_files(tmp_path: Path):
    for f in ("a.txt", ".hidden", "node_modules/x.js", ".git/y", "Müll/b.txt"):
        (tmp_path / f).parent.mkdir(exist_ok=True)
        (tmp_path / f).write_text("x")
    found = {Path(f).relative_to(tmp_path.resolve()).as_posix() for f in run_ladder.crawled_files(tmp_path)}
    assert found == {"a.txt", "Müll/b.txt"}


def test_uncertainty_statistics():
    assert sign_test(np.array([1.0] * 5)) == pytest.approx(2 / 32)
    assert sign_test(np.array([1.0, -1.0, 0.0])) == 1.0
    assert sign_test(np.zeros(3)) == 1.0
    lo, hi = bootstrap_ci(np.array([1.0] * 22 + [0.0] * 8))
    assert 0.5 < lo < 22 / 30 < hi < 0.9
    md = render_comparison_markdown([fake_report(REFERENCE, [1.0, 0.0]), fake_report("x", [1.0, 1.0])])
    assert "| 1/0 | 1.000 |" in md
    old = fake_report("x", [1.0, 1.0])
    del old["per_query"]
    assert "Uncertainty" not in render_comparison_markdown([fake_report(REFERENCE, [1.0, 0.0]), old])


def test_pareto_frontier_keeps_only_undominated_points():
    from pareto_plot import frontier, render

    pts = [("cheap", 1.0, 0.2), ("worse", 5.0, 0.1), ("mid", 5.0, 0.5), ("tie", 9.0, 0.5), ("best", 50.0, 0.8)]
    assert [p[0] for p in frontier(pts)] == ["cheap", "mid", "best"]

    r = fake_report(REFERENCE, [1.0, 0.0])
    r["system_cost"]["phys_footprint_mib"] = 1000.0
    assert "s5-priors: 1,609.5, R@1 0.500" in render({"s5-priors": r}, {"s5-priors": r}, "x"), "weights are added"
