#!/usr/bin/env python3
"""Local-only workflow CLI for building `eval/personal/` without lexical leakage (FEL-196).

All outputs live exclusively under `eval/personal/` (gitignored per AGENTS.md Rule 3).
Supports:
  1. `diary-add` / `diary-link` (Memory-First & Search-Diary protocol)
  2. `flashcard` (Stratified 5-second QuickLook flashcard sampling, skipping iCloud/OneDrive stubs)
  3. `assign-splits` (Stratified 25% dev / 75% frozen test split with split-lock)
  4. `stats` (Schema validation, slice/split coverage table, and `.gitignore` safety audit)
"""

from __future__ import annotations

import argparse
import json
import os
import random
import subprocess
import sys
import time
from collections import Counter, defaultdict
from datetime import datetime, timezone
from pathlib import Path

import blake3

VALID_SLICES = (
    "cross_lingual",
    "opaque_name",
    "scans_and_doc_photos",
    "photos_visual",
    "temporal_and_geo",
    "exact_nav",
)
VALID_LANGS = ("de", "en", "es", "pt")

PRUNED_DIRS = {
    ".git",
    ".lailaps",
    "node_modules",
    ".venv",
    "venv",
    "target",
    "dist",
    "__pycache__",
    ".ssh",
    ".aws",
    ".gnupg",
    "Caches",
    "Containers",
}
SECRET_EXTS = {".pem", ".key", ".p12", ".pfx", ".kdbx", ".age"}
ALLOWED_SAMPLE_EXTS = {
    ".pdf",
    ".docx",
    ".xlsx",
    ".pptx",
    ".md",
    ".txt",
    ".html",
    ".jpg",
    ".jpeg",
    ".png",
    ".heic",
    ".webp",
}


def default_personal_dir() -> Path:
    return Path(__file__).resolve().parent / "personal"


def ensure_gitignored(personal_dir: Path) -> None:
    repo_root = Path(__file__).resolve().parent.parent
    if not (repo_root / ".git").exists():
        return
    probe = personal_dir / "queries.jsonl"
    res = subprocess.run(
        ["git", "-C", str(repo_root), "check-ignore", "-q", str(probe)],
        check=False,
    )
    if res.returncode != 0:
        raise RuntimeError(
            f"PRIVACY ABORT: {probe} is NOT ignored by Git! Refusing to write private evaluation data."
        )


def is_cloud_stub(path: Path) -> bool:
    try:
        st = os.lstat(path)
    except OSError:
        return True
    if sys.platform == "darwin":
        # macOS XNU <sys/stat.h>: SF_DATALESS = 0x40000000
        flags = getattr(st, "st_flags", 0)
        if flags & 0x40000000:
            return True
    elif os.name == "nt":
        # Windows FILE_ATTRIBUTE_OFFLINE | RECALL_ON_OPEN | RECALL_ON_DATA_ACCESS
        attrs = getattr(st, "st_file_attributes", 0)
        if attrs & (0x00001000 | 0x00040000 | 0x00400000):
            return True
    return False


def is_secret_path(path: Path) -> bool:
    name_low = path.name.lower()
    if name_low.startswith(".env") or "credential" in name_low or "secret" in name_low:
        return True
    if name_low in {".zsh_history", ".bash_history", "id_rsa", "id_ed25519"}:
        return True
    if path.suffix.lower() in SECRET_EXTS:
        return True
    return False


def hash_file_blake3(path: Path) -> str:
    if is_cloud_stub(path):
        raise RuntimeError(f"Refusing to hash cloud dataless stub (would trigger download): {path}")
    if is_secret_path(path):
        raise RuntimeError(f"Refusing to index/hash potential secret file: {path.name}")
    h = blake3.blake3()
    with open(path, "rb") as f:
        while chunk := f.read(256 * 1024):
            h.update(chunk)
    return h.hexdigest()


def _load_jsonl(path: Path) -> list[dict]:
    if not path.exists():
        return []
    out = []
    for line in path.read_text(encoding="utf-8").splitlines():
        s = line.strip()
        if s and not s.startswith("#"):
            out.append(json.loads(s))
    return out


def _save_jsonl(path: Path, rows: list[dict]) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    with open(path, "w", encoding="utf-8") as f:
        for r in rows:
            f.write(json.dumps(r, ensure_ascii=False) + "\n")


def _record_private_lookup(personal_dir: Path, blake3_hex: str, file_path: Path) -> None:
    lookup_path = personal_dir / "private_path_lookup.json"
    data = {}
    if lookup_path.exists():
        data = json.loads(lookup_path.read_text(encoding="utf-8"))
    data[blake3_hex] = str(file_path.resolve())
    lookup_path.write_text(json.dumps(data, indent=2, ensure_ascii=False) + "\n", encoding="utf-8")


def cmd_diary_add(personal_dir: Path, query: str, lang: str, primary_slice: str, notes: str) -> str:
    ensure_gitignored(personal_dir)
    diary_path = personal_dir / "diary.jsonl"
    entries = _load_jsonl(diary_path)
    diary_id = f"diary_{len(entries) + 1:03d}"
    entry = {
        "diary_id": diary_id,
        "recorded_at": datetime.now(timezone.utc).isoformat(),
        "query": query.strip(),
        "query_lang": lang,
        "primary_slice": primary_slice,
        "notes": notes,
        "linked_query_id": None,
    }
    entries.append(entry)
    _save_jsonl(diary_path, entries)
    print(f"Recorded memory-first diary query `{diary_id}` (not yet linked to a file).")
    return diary_id


def cmd_link_query(
    personal_dir: Path,
    query: str,
    lang: str,
    primary_slice: str,
    extra_slices: list[str],
    source: str,
    grade2_paths: list[Path],
    grade1_paths: list[Path],
    diary_id: str | None = None,
) -> str:
    ensure_gitignored(personal_dir)
    if not grade2_paths:
        raise ValueError("At least one --grade2 target file is required.")

    queries_path = personal_dir / "queries.jsonl"
    rows = _load_jsonl(queries_path)
    qid = f"pers_{len(rows) + 1:03d}"

    qrels = []
    seen = set()
    for grade, plist in ((2, grade2_paths), (1, grade1_paths)):
        for p in plist:
            digest = hash_file_blake3(p)
            if digest in seen:
                continue
            seen.add(digest)
            qrels.append({"content_blake3": digest, "grade": grade})
            _record_private_lookup(personal_dir, digest, p)

    # Default newly added queries to `dev` until stratified `assign-splits` locks `dev`/`test`.
    rec = {
        "query_id": qid,
        "split": "dev",
        "locked_split": False,
        "query": query.strip(),
        "query_lang": lang,
        "primary_slice": primary_slice,
        "slices": [s for s in extra_slices if s in VALID_SLICES and s != primary_slice],
        "source": source,
        "qrels": qrels,
    }
    rows.append(rec)
    _save_jsonl(queries_path, rows)

    if diary_id:
        diary_path = personal_dir / "diary.jsonl"
        diary_rows = _load_jsonl(diary_path)
        for d in diary_rows:
            if d.get("diary_id") == diary_id:
                d["linked_query_id"] = qid
        _save_jsonl(diary_path, diary_rows)

    print(f"Added `{qid}` ({len(qrels)} BLAKE3 qrel(s)) to {queries_path.name}.")
    return qid


def cmd_assign_splits(personal_dir: Path, dev_ratio: float = 0.25, seed: int = 202701) -> dict:
    """Stratifies unlocked queries across `primary_slice` into 25% `dev` / 75% frozen `test`."""
    ensure_gitignored(personal_dir)
    queries_path = personal_dir / "queries.jsonl"
    rows = _load_jsonl(queries_path)
    if not rows:
        raise RuntimeError("No queries found in queries.jsonl")

    rng = random.Random(seed)
    by_slice: dict[str, list[dict]] = defaultdict(list)
    for r in rows:
        by_slice[r["primary_slice"]].append(r)

    for sl, items in sorted(by_slice.items()):
        locked_dev = sum(1 for x in items if x.get("locked_split") and x["split"] == "dev")
        target_dev = max(1, int(round(len(items) * dev_ratio))) if len(items) >= 2 else 1
        need_dev = max(0, target_dev - locked_dev)

        unlocked = [x for x in items if not x.get("locked_split")]
        rng.shuffle(unlocked)
        for idx, item in enumerate(unlocked):
            item["split"] = "dev" if idx < need_dev else "test"
            item["locked_split"] = True

    _save_jsonl(queries_path, rows)
    counts = Counter(r["split"] for r in rows)
    print(f"Locked splits across {len(rows)} personal queries: dev={counts['dev']}, test={counts['test']}")
    return dict(counts)


def cmd_stats(personal_dir: Path) -> dict:
    ensure_gitignored(personal_dir)
    queries_path = personal_dir / "queries.jsonl"
    diary_path = personal_dir / "diary.jsonl"
    rows = _load_jsonl(queries_path)
    diary = _load_jsonl(diary_path)

    split_counts = Counter(r["split"] for r in rows)
    slice_split: dict[str, Counter[str]] = defaultdict(Counter)
    for r in rows:
        if r["primary_slice"] not in VALID_SLICES:
            raise ValueError(f"Invalid slice in {r['query_id']}: {r['primary_slice']}")
        if not any(q["grade"] == 2 and len(q["content_blake3"]) == 64 for q in r["qrels"]):
            raise ValueError(f"Missing grade=2 64-hex BLAKE3 qrel in {r['query_id']}")
        slice_split[r["primary_slice"]][r["split"]] += 1

    unlinked_diary = sum(1 for d in diary if not d.get("linked_query_id"))
    print("==> eval/personal status (gitignored, 0 paths emitted)")
    print(f"  Total linked queries : {len(rows)} (dev={split_counts['dev']}, test={split_counts['test']})")
    print(f"  Pending diary notes  : {unlinked_diary}")
    for sl in VALID_SLICES:
        c = slice_split[sl]
        print(f"    {sl:22s} total={c['dev'] + c['test']:3d}  (dev={c['dev']:2d}, test={c['test']:3d})")

    return {
        "total": len(rows),
        "dev": split_counts["dev"],
        "test": split_counts["test"],
        "pending_diary": unlinked_diary,
    }


def _collect_flashcard_candidates(roots: list[Path], prefer_hard: bool) -> list[Path]:
    candidates: list[Path] = []
    for root in roots:
        for dirpath, dirnames, filenames in os.walk(root):
            dirnames[:] = [d for d in dirnames if d not in PRUNED_DIRS and not d.startswith(".")]
            dp = Path(dirpath)
            for fn in filenames:
                p = dp / fn
                if p.suffix.lower() not in ALLOWED_SAMPLE_EXTS:
                    continue
                if is_secret_path(p) or is_cloud_stub(p):
                    continue
                candidates.append(p)
    if prefer_hard:
        def hardness(p: Path) -> int:
            low = p.stem.lower()
            if low.startswith(("scan", "img_", "dsc_", "whatsapp", "untitled", "dokument")):
                return 0
            return 1
        candidates.sort(key=hardness)
    return candidates


def cmd_flashcard(personal_dir: Path, roots: list[Path], count: int, seconds: float, prefer_hard: bool) -> None:
    ensure_gitignored(personal_dir)
    pool = _collect_flashcard_candidates(roots, prefer_hard=prefer_hard)
    if not pool:
        print("No local non-stub candidate files found in specified roots.")
        return

    rng = random.Random()
    if prefer_hard:
        top_band = pool[: max(count * 6, 50)]
        rng.shuffle(top_band)
        sample = top_band[:count]
    else:
        sample = rng.sample(pool, min(count, len(pool)))

    for idx, file_path in enumerate(sample, start=1):
        print(f"\n--- Flashcard [{idx}/{len(sample)}] ({file_path.suffix.lower()}) ---")
        input("Press ENTER to flash preview for 5 seconds...")
        proc = None
        if sys.platform == "darwin":
            proc = subprocess.Popen(
                ["qlmanage", "-p", str(file_path)],
                stdout=subprocess.DEVNULL,
                stderr=subprocess.DEVNULL,
            )
        time.sleep(seconds)
        if proc is not None:
            proc.terminate()
            try:
                proc.wait(timeout=1.0)
            except subprocess.TimeoutExpired:
                proc.kill()

        q = input("Formulate search query from memory (or empty to skip): ").strip()
        if not q:
            continue
        lang = input("Query language [de/en/es/pt] (default de): ").strip() or "de"
        print("Slices:", ", ".join(f"{i+1}={s}" for i, s in enumerate(VALID_SLICES)))
        sl_in = input("Primary slice [1-6] (default 2=opaque_name): ").strip() or "2"
        sl = VALID_SLICES[int(sl_in) - 1] if sl_in.isdigit() and 1 <= int(sl_in) <= 6 else sl_in
        cmd_link_query(
            personal_dir=personal_dir,
            query=q,
            lang=lang if lang in VALID_LANGS else "de",
            primary_slice=sl if sl in VALID_SLICES else "opaque_name",
            extra_slices=[],
            source="flashcard_5s",
            grade2_paths=[file_path],
            grade1_paths=[],
        )


def main() -> None:
    ap = argparse.ArgumentParser(description="Leak-free personal eval set manager (gitignored).")
    ap.add_argument("--personal-dir", type=Path, default=default_personal_dir())
    sub = ap.add_subparsers(dest="cmd", required=True)

    p_da = sub.add_parser("diary-add", help="Record a memory-first query BEFORE searching Finder.")
    p_da.add_argument("--query", required=True)
    p_da.add_argument("--lang", choices=VALID_LANGS, default="de")
    p_da.add_argument("--slice", choices=VALID_SLICES, required=True)
    p_da.add_argument("--notes", default="")

    p_dl = sub.add_parser("link", help="Link a diary entry or direct query to local file(s) via BLAKE3.")
    p_dl.add_argument("--diary-id", default=None)
    p_dl.add_argument("--query", default=None)
    p_dl.add_argument("--lang", choices=VALID_LANGS, default="de")
    p_dl.add_argument("--slice", choices=VALID_SLICES, default="opaque_name")
    p_dl.add_argument("--extra-slice", action="append", default=[])
    p_dl.add_argument("--source", default="memory_diary")
    p_dl.add_argument("--grade2", type=Path, action="append", required=True)
    p_dl.add_argument("--grade1", type=Path, action="append", default=[])

    p_fc = sub.add_parser("flashcard", help="Run interactive 5-second QuickLook flashcard sampling.")
    p_fc.add_argument("--roots", type=Path, nargs="+", required=True)
    p_fc.add_argument("--count", type=int, default=10)
    p_fc.add_argument("--seconds", type=float, default=5.0)
    p_fc.add_argument("--prefer-hard", action="store_true", default=True)

    p_sp = sub.add_parser("assign-splits", help="Lock stratified 25%% dev / 75%% frozen test split.")
    p_sp.add_argument("--dev-ratio", type=float, default=0.25)

    sub.add_parser("stats", help="Validate personal eval set and print non-sensitive coverage table.")

    args = ap.parse_args()
    if args.cmd == "diary-add":
        cmd_diary_add(args.personal_dir, args.query, args.lang, args.slice, args.notes)
    elif args.cmd == "link":
        q_text, q_lang, q_slice = args.query, args.lang, args.slice
        if args.diary_id and not q_text:
            diary_rows = _load_jsonl(args.personal_dir / "diary.jsonl")
            match = next((d for d in diary_rows if d["diary_id"] == args.diary_id), None)
            if not match:
                raise ValueError(f"Diary entry {args.diary_id} not found")
            q_text, q_lang, q_slice = match["query"], match["query_lang"], match["primary_slice"]
        if not q_text:
            raise ValueError("Provide --query or --diary-id")
        cmd_link_query(
            personal_dir=args.personal_dir,
            query=q_text,
            lang=q_lang,
            primary_slice=q_slice,
            extra_slices=args.extra_slice,
            source=args.source,
            grade2_paths=args.grade2,
            grade1_paths=args.grade1,
            diary_id=args.diary_id,
        )
    elif args.cmd == "flashcard":
        cmd_flashcard(args.personal_dir, args.roots, args.count, args.seconds, args.prefer_hard)
    elif args.cmd == "assign-splits":
        cmd_assign_splits(args.personal_dir, args.dev_ratio)
    elif args.cmd == "stats":
        cmd_stats(args.personal_dir)


if __name__ == "__main__":
    main()
