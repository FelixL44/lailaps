"""Real search on Windows, end to end (CI, FEL-203): build the index, start the daemon, ask it all
public `dev` queries over the Named Pipe, change a file while it runs, shut it down.

Usage: check_windows_search.py <indexer-pur.exe> <benchmark dir with corpus/ and queries.jsonl>
Needs the models (`indexer-pur setup`). Synthetic data only.
"""

from __future__ import annotations

import json
import os
import statistics
import struct
import subprocess
import sys
import time
from collections.abc import Callable
from pathlib import Path

import blake3

# The Mac finds 30 of 30 with the same files. Windows reads scans with another engine (on the CI
# runner with English only), so a few may be missed; more than that is a defect.
MIN_FOUND = 25
PIPE = rf"\\.\pipe\indexer-pur-{os.environ.get('USERNAME', '')}"


def ask(request: dict) -> dict:
    """One request over the pipe: 4-byte big-endian length + JSON, both ways."""
    payload = json.dumps(request).encode()
    with open(PIPE, "r+b", buffering=0) as pipe:
        pipe.write(struct.pack(">I", len(payload)) + payload)

        def read(n: int) -> bytes:
            buf = b""
            while len(buf) < n:
                chunk = pipe.read(n - len(buf))
                if not chunk:
                    raise OSError("daemon closed the pipe")
                buf += chunk
            return buf

        return json.loads(read(struct.unpack(">I", read(4))[0]))


def wait_for(what: str, seconds: float, ready: Callable[[], bool], daemon: subprocess.Popen) -> None:
    end = time.monotonic() + seconds
    while time.monotonic() < end:
        if daemon.poll() is not None:
            raise SystemExit(f"FAILED: daemon exited with {daemon.returncode} while waiting for: {what}")
        try:
            if ready():
                return
        except OSError:
            pass  # pipe not there yet, or busy between two clients
        time.sleep(0.5)
    raise SystemExit(f"FAILED: {what} not within {seconds:.0f} s")


def search(query: str) -> dict:
    answer = ask({"type": "search", "query": query, "limit": 5})
    if answer["type"] != "search_results":
        raise SystemExit(f"FAILED: search answered {answer}")
    return answer


def rank_of(hits: list[dict], wanted: set[str]) -> int | None:
    """Position (from 1) of the first hit whose content is one of `wanted`."""
    for i, hit in enumerate(hits, 1):
        if blake3.blake3(Path(hit["abs_path"]).read_bytes()).hexdigest() in wanted:
            return i
    return None


def main() -> None:
    exe, bench = Path(sys.argv[1]).resolve(), Path(sys.argv[2]).resolve()
    corpus = bench / "corpus"
    queries = [q for q in map(json.loads, (bench / "queries.jsonl").open(encoding="utf-8")) if q["split"] == "dev"]

    subprocess.run([exe, "build", "--roots", corpus], check=True)
    daemon = subprocess.Popen([exe, "daemon"])
    try:
        wait_for("daemon start", 120, lambda: ask({"type": "ping"})["type"] == "pong", daemon)
        t0 = time.monotonic()
        search("Aufwärmen")
        print(f"first search incl. loading: {time.monotonic() - t0:.1f} s")

        missed, latencies = [], []
        for q in queries:
            answer = search(q["query"])
            latencies.append(answer["latency_ms"])
            rank = rank_of(answer["hits"], {r["content_blake3"] for r in q["qrels"] if r["grade"] == 2})
            print(f"  {q['query_id']}  rank {rank or '-'}  {answer['latency_ms']:.0f} ms  {q['query']}")
            if rank is None:
                missed.append(q)
        found = len(queries) - len(missed)
        ram = ask({"type": "status"})["status"]["memory_footprint_bytes"] or 0
        print(f"found in top 5: {found}/{len(queries)}, median {statistics.median(latencies):.0f} ms, RAM {ram / 2**20:.0f} MiB")
        if found < MIN_FOUND:
            raise SystemExit(f"FAILED: at least {MIN_FOUND} expected")
        # A dead channel must not hide behind the total: each kind of file needs hits of its own.
        for kind in ("photos_visual", "scans_and_doc_photos", "cross_lingual"):
            if all(q in missed for q in queries if q["primary_slice"] == kind):
                raise SystemExit(f"FAILED: no {kind} query found its file")

        cli = subprocess.run([exe, "search", queries[0]["query"]], capture_output=True, encoding="utf-8", check=True)
        if "(daemon)" not in cli.stdout:
            raise SystemExit(f"FAILED: `search` did not use the running daemon:\n{cli.stdout}")

        # Watcher + rebuild + swap of the index folder while the daemon has it loaded.
        new = corpus / "Neue Quittung.txt"
        new.write_text("Quittung Fahrradwerkstatt Zwickau, Bremsbeläge erneuert", encoding="utf-8")
        t0 = time.monotonic()
        in_index = lambda: any(h["filename"] == new.name for h in search("Fahrradwerkstatt Zwickau")["hits"])
        wait_for("new file in the index", 300, in_index, daemon)
        print(f"new file found after {time.monotonic() - t0:.0f} s")

        ask({"type": "shutdown"})
        code = daemon.wait(timeout=60)
        if code != 0:
            raise SystemExit(f"FAILED: daemon exit code {code}")
    finally:
        if daemon.poll() is None:
            daemon.kill()
    print("OK: search works end to end")


if __name__ == "__main__":
    main()
