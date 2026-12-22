# `eval/public` — Reproducible Synthetic Benchmark

Public, leak-free evaluation benchmark for `indexer-pur` (**FEL-196**).

- **Generator:** [make_messy_corpus.py](../make_messy_corpus.py) (`SEED = 20270131`) materializes **3,000** messy multilingual files (DE/EN/ES/PT) into `eval/public/corpus/` (gitignored) and writes **120** stratified queries (`30 dev / 90 test`, 20 per mandatory slice) to `queries.jsonl` referenced by `content_blake3` with Graded Relevance (`2`, `1`, `0`).
- **`scoped` slice (FEL-230):** `queries_scoped.jsonl` repeats the 30 `dev` queries with `scope` = the folder of the primary target (subfolders included), the `/Ordner` hard filter. Same texts and qrels, so the hybrid dev calibration is unchanged and the scope is the only variable. Hybrid stages only. Regenerate without rebuilding the corpus: `uv run --project eval --python 3.12 python eval/make_messy_corpus.py --scoped-only`.
- **`screenshots/` (FEL-237):** a small phone gallery (460 files, 36 `dev` queries): photos next to chat screenshots that mention the same words, plus one-word queries for text inside a screenshot. The big corpus has neither, so it could not see screenshots pushing photos down. Run with the calibration the product ships (`make eval-screenshots`). Its photo queries have six right answers each, so read MRR@10, not Recall@k.
- **Reproduce:**
  ```bash
  make eval-public
  ```
- **Privacy rule (`AGENTS.md` Rule 3):** Only synthetic test files, public queries, and aggregated metrics belong here. Real personal queries, paths, and ground-truth hashes live exclusively in `eval/personal/` (gitignored). See [PROTOCOL.md](../PROTOCOL.md) for the full collection and frozen-`test`-split protocol.
