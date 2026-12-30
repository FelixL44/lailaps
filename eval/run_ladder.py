#!/usr/bin/env python3
"""Runs the whole ablation ladder (B0-S7 plus leave-one-out on S5) and writes the comparison tables (FEL-204).

`--split dev` can be repeated at will. `--split test` is the official run: it needs an explicit
confirmation and a committed code state, and it refuses to start if a test report already exists.
"""

from __future__ import annotations

import argparse
import json
import os
import subprocess
import sys
import time
import unicodedata
from pathlib import Path

from compare_reports import render_comparison_markdown
from personal_tools import PRUNED_DIRS

REPO = Path(__file__).resolve().parent.parent
BINARY = REPO / "target/release" / ("indexer-pur.exe" if sys.platform == "win32" else "indexer-pur")
LADDER = [
    "oracle", "b0", "b1", "b2", "b3",
    "s1", "s2-1024", "s2-512", "s3-doc-vector", "s3-split-context",
    "s4-rrf", "s4-calibrated", "s5-mtime", "s5-priors",
    "s6-rerank-k5", "s6-rerank-k10", "s6-rerank-k20", "s6-routed-k5", "s6-routed-k10",
    "s7-dense-4b", "s7-hybrid-4b",
]  # fmt: skip
LOO = "s5-loo"
# Models by stage prefix. Baselines need none.
QWEN = "models/qwen3-embedding/Qwen3-Embedding-0.6B-Q8_0.gguf"
SIGLIP = "models/siglip2/text_model_int8.onnx"
MODELS = {
    "s1": ["models/bge-m3/bge-m3-q8_0.gguf"],
    "s2": [QWEN],
    "s3": [QWEN],
    "s4": [QWEN, SIGLIP],
    "s5": [QWEN, SIGLIP],
    "s6": [QWEN, SIGLIP, "models/qwen3-reranker/qwen3-reranker-0.6b-q8_0.gguf"],
    "s7": ["models/qwen3-embedding/Qwen3-Embedding-4B-Q8_0.gguf", SIGLIP],
}
CONFIRMATION = "yes"


def missing_models(stage: str, repo: Path = REPO) -> list[str]:
    return [m for m in MODELS.get(stage[:2], []) if not (repo / m).is_file()]


def git(*args: str) -> str:
    return subprocess.run(["git", "-C", str(REPO), *args], check=True, capture_output=True, text=True).stdout.strip()


def check_test_run(out_dirs: list[Path], confirm: str, resume: bool, commit: str, dirty: bool) -> None:
    """Raises SystemExit unless this may be the one official run on the frozen split."""
    if confirm != CONFIRMATION:
        raise SystemExit(
            "REFUSED: this evaluates the frozen `test` split, which may be used exactly once.\n"
            f"If the system is final, run: make eval-final CONFIRM_TEST_SPLIT={CONFIRMATION}"
        )
    if dirty:
        raise SystemExit("REFUSED: uncommitted changes. Commit first, so the official numbers belong to a commit.")
    for d in out_dirs:
        reports = sorted(d.glob("test_*"))
        if not reports:
            continue
        if not resume:
            raise SystemExit(
                f"REFUSED: {d} already holds {len(reports)} test report(s), e.g. {reports[0].name}.\n"
                "The test split is not run twice. Only after a crash: RESUME=1 runs the missing stages."
            )
        started = json.loads((d / "test_run.json").read_text(encoding="utf-8"))["commit"]
        if started != commit:
            raise SystemExit(f"REFUSED: the interrupted run used commit {started[:8]}, this is {commit[:8]}.")


def nfc(path: str) -> str:
    """macOS hands out umlauts in two spellings, depending on who wrote the file."""
    return unicodedata.normalize("NFC", path)


def crawled_files(corpus: Path) -> set[str]:
    """Without the folders the crawler skips: a `node_modules` alone can outnumber the user's files."""
    files = set()
    for folder, subdirs, names in os.walk(corpus.resolve()):
        subdirs[:] = [d for d in subdirs if d not in PRUNED_DIRS and not d.startswith(".")]
        files.update(nfc(os.path.join(folder, n)) for n in names if not n.startswith("."))
    return files


def wait_for_spotlight(corpus: Path, share: float, timeout_s: int = 900) -> None:
    """B0/B1 ask the OS index. macOS fills it in the background and never for hidden folders."""
    if sys.platform != "darwin":
        return
    files = crawled_files(corpus)
    deadline = time.monotonic() + timeout_s
    while True:
        cmd = ["mdfind", "-onlyin", str(corpus.resolve()), 'kMDItemContentType == "*"']
        found = subprocess.run(cmd, capture_output=True, text=True).stdout.splitlines()
        known = len(files & {nfc(p) for p in found})
        if known >= share * len(files) and known > 0:
            return
        if time.monotonic() > deadline:
            raise SystemExit(
                f"Spotlight knows only {known} of {len(files)} files, so B0/B1 would be too low.\n"
                "Is the repo in a hidden folder, in /tmp, or excluded from Spotlight?"
            )
        print(f"    waiting for Spotlight: {known}/{len(files)} files", flush=True)
        time.sleep(15)


def run_stage(stage: str, split: str, queries: Path, corpus: Path, dataset: str, out: Path) -> None:
    cmd = [
        str(BINARY), "--root", str(REPO), "eval", "--queries", str(queries), "--corpus", str(corpus),
        "--dataset-name", dataset, "--stage", stage, "--split", split,
        "--out-json", str(out), "--out-md", str(out.with_suffix(".md")),
    ]  # fmt: skip
    # The app ships one calibration for everybody, so the personal set measures exactly that one.
    # The 4B model (s7) has other scores and needs its own fit.
    if dataset == "personal" and stage[:2] in ("s4", "s5", "s6"):
        cmd.append("--shipped-calibration")
    if split != "dev":
        cmd.append("--unlock-frozen-test-split")
    print(f"==> {dataset}/{split}: {stage}", flush=True)
    # stdout is the report itself, which is in the files. On `test` nobody should read along.
    subprocess.run(cmd, check=True, stdout=subprocess.DEVNULL)


def preflight(dataset: str, split: str, corpus: Path) -> list[str]:
    """Everything that can go wrong before the first query. Returns the stages to run."""
    stages = []
    for stage in [*LADDER, LOO]:
        if missing := missing_models(stage):
            if split == "test":
                raise SystemExit(f"{stage} needs {', '.join(missing)}: `indexer-pur setup --ceiling`")
            print(f"    skipping {stage}: {', '.join(missing)} not downloaded (`indexer-pur setup --ceiling`)")
        else:
            stages.append(stage)
    # A half-indexed personal folder cannot be told from one with file types Spotlight ignores.
    wait_for_spotlight(corpus, 0.99 if dataset == "public" else 0.5)
    return stages


def run_dataset(dataset: str, split: str, queries: Path, corpus: Path, out_dir: Path, stages: list[str]) -> None:
    out_dir.mkdir(parents=True, exist_ok=True)
    for stage in stages:
        out = out_dir / f"{split}_{stage}.json"
        if split == "test" and out.exists():
            continue
        if stage == LOO:  # writes its main file first, so that file does not prove the stage finished
            tmp = out_dir / f"partial_{stage}.json"
            run_stage(stage, split, queries, corpus, dataset, tmp)
            for p in sorted(out_dir.glob(f"partial_{stage}*"), key=lambda p: p == tmp):
                p.replace(out_dir / p.name.replace("partial_", f"{split}_", 1))
        else:
            run_stage(stage, split, queries, corpus, dataset, out)
        if stage == "oracle" and json.loads(out.read_text(encoding="utf-8"))["overall"]["ndcg_at_5"] < 0.9999:
            for p in out_dir.glob(f"{split}_oracle*"):
                p.unlink()
            raise SystemExit(f"{dataset}: some target files are not in the corpus folder. Nothing was evaluated.")
        if stage == "oracle" and split == "test":
            run = {"commit": git("rev-parse", "HEAD"), "started_unix": int(time.time())}
            (out_dir / "test_run.json").write_text(json.dumps(run) + "\n", encoding="utf-8")

    def table(names: list[str], out_name: str) -> None:
        reports = [json.loads((out_dir / f"{split}_{n}.json").read_text(encoding="utf-8")) for n in names]
        (out_dir / out_name).write_text(render_comparison_markdown(reports), encoding="utf-8")

    table([s for s in stages if s != LOO], f"{split}_ablation_table.md")
    if LOO in stages:
        left_out = sorted(p.name[len(split) + 1 : -5] for p in out_dir.glob(f"{split}_{LOO}.S5-no-*.json"))
        table([LOO, *left_out], f"{split}_loo_table.md")
    print(f"==> tables: {out_dir}/{split}_ablation_table.md, {split}_loo_table.md")


def main() -> None:
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    ap.add_argument("--split", choices=["dev", "test"], default="dev")
    ap.add_argument("--datasets", nargs="+", choices=["public", "personal"], default=["public"])
    ap.add_argument("--personal-corpus", type=lambda p: Path(p).expanduser(), help="folder that holds every file the personal queries point to")
    ap.add_argument("--out-dir", type=Path, help="other report folder (dev only, one dataset)")
    ap.add_argument("--confirm", default="")
    ap.add_argument("--resume", action="store_true")
    args = ap.parse_args()

    if args.out_dir and (args.split == "test" or len(args.datasets) > 1):
        ap.error("--out-dir is for a single dataset on dev")
    jobs = []
    for d in args.datasets:
        base = REPO / "eval" / d
        # Personal reports stay in the gitignored folder.
        corpus = args.personal_corpus if d == "personal" else base / "corpus"
        jobs.append((d, args.split, base / "queries.jsonl", corpus, args.out_dir or base / "reports"))

    if args.split == "test":
        commit = git("rev-parse", "HEAD")
        dirty = bool(git("status", "--porcelain", "--untracked-files=no"))
        check_test_run([j[4] for j in jobs], args.confirm, args.resume, commit, dirty)
    for d, _, queries, corpus, _ in jobs:
        if not queries.is_file():
            raise SystemExit(f"{d}: {queries} is missing (see eval/PROTOCOL.md)")
        if corpus is None or not corpus.is_dir():
            raise SystemExit(f"{d}: no corpus folder. For personal: PERSONAL_CORPUS=<folder>, or DATASETS=public.")
    stages = [preflight(d, split, corpus) for d, split, _, corpus, _ in jobs]
    for job, todo in zip(jobs, stages):
        run_dataset(*job, todo)


if __name__ == "__main__":
    main()
