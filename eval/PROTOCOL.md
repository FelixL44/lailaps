# Leak-Free Evaluation Protocol (`eval/public` & `eval/personal`)

This document specifies the evaluation methodology implemented in `crates/indexer-eval`, `eval/make_messy_corpus.py`, and `eval/personal_tools.py`.

## 1. Ground-Truth Invariance & Graded Relevance
- Every relevance judgment (`qrel`) references files by **`content_blake3`** (`64` lowercase hex characters) rather than file path, so renaming or reorganizing folders never invalidates ground truth.
- **Graded Relevance (`0`, `1`, `2`):**
  - `2`: Exact sought known-item file, latest signed version, or primary target photo.
  - `1`: Older draft/version of the same document or sibling burst photo from the same scene.
  - `0`: Non-relevant distractor.
- **Deduplication rule:** Ranked retrieval outputs are deduplicated by `content_blake3` (highest rank wins) before scoring so duplicate file copies on disk can never push `NDCG@k` above `1.0`.
- **Primary metrics:**
  - `Recall@1` (strict `grade == 2`), `Recall@5`, `Recall@20` (reranker candidate ceiling), `MRR@10` (strict `grade == 2`).
  - `NDCG@5` & `NDCG@10` with exponential gain $2^{\text{rel}} - 1$ (`grade 2 -> 3`, `grade 1 -> 1`).
  - End-to-end latency (`cold_wake_ms`, `warm_p50_ms`, `warm_p95_ms`, `warm_p99_ms`) and physical RAM (`ri_phys_footprint` on macOS / Private Working Set on Windows).

## 2. Frozen `test`-Split Discipline (`AGENTS.md` Rule 4)
- `indexer-pur eval` evaluates **only `--split dev`** by default.
- Evaluating `--split test` or `--split all` fails closed unless `--unlock-frozen-test-split` is explicitly passed, and every unlocked run is appended to `.indexer/test_split_audit.log`.
- **The official run is one command (FEL-204):** `make eval-final CONFIRM_TEST_SPLIT=yes PERSONAL_CORPUS=<folder>` runs `B0`–`S7` plus leave-one-out on `S5`, first on `eval/public`, then on `eval/personal`, and writes `test_ablation_table.md` and `test_loo_table.md` into the `reports/` folder of each dataset (`eval/personal/reports/` is gitignored). It refuses to start
  - without `CONFIRM_TEST_SPLIT=yes`,
  - with uncommitted changes to tracked files (the commit is stored in `test_run.json`),
  - if any `test_*` report exists. `RESUME=1` continues a crashed run on the same commit and only runs stages without a report,
  - if a model, a personal query file or a target file is missing, or if Spotlight has not indexed the corpus.
- `DATASETS=public` leaves the personal set out. Rehearse the personal run on `dev` first: `uv run --project eval --python 3.12 python eval/run_ladder.py --datasets personal --personal-corpus <folder>`.
- All parameters are fitted on `dev`, also when `test` is evaluated:
  - `eval/public`: Platt calibration and router threshold are fitted on every run, from the public `dev` queries.
  - `eval/personal`: `S4`–`S6` use the calibration that ships in the app (`--shipped-calibration`, fitted on public `dev`), so the numbers describe the product. Refitting on the 37 personal `dev` queries ranked no better there (FEL-257). Only `S7` with the 4B model is fitted on personal `dev`, because its scores have another scale.
- **Leave-one-out runs on `S5`, not on `S6`:** the reranker is off in the product since FEL-242, so `S5` is the end system.
- **Uncertainty:** the tables give 95 % bootstrap intervals over queries and paired differences to `S5` with an exact sign test. With 30 `dev` queries one query is 0.033 Recall@1.

## 3. Reproducible Public Benchmark (`eval/public/`)
- `make eval-public` builds the binary, downloads the pinned models (`setup`, 1.1 GB, skipped if present), generates the corpus and runs the whole ladder on `dev`. `S1`, `S6` and `S7` need `./target/release/indexer-pur setup --ceiling` (another 5.6 GB) and are skipped without it. The repo must not lie in a hidden folder or in `/tmp`, otherwise Spotlight never indexes the corpus and `B0`/`B1` are meaningless; the runner waits for Spotlight and stops if it does not finish.
- The corpus: `eval/make_messy_corpus.py` (`SEED = 20270131`) materializes **3,000** messy multilingual files (DE/EN/ES/PT) across digital PDFs, 0-text-layer scanned PDFs, `.docx`/`.xlsx`/`.pptx`, Markdown/HTML/code, photographed documents, and visual JPEG photos with binary EXIF `DateTimeOriginal` + `GPSInfo`, ~70% lying bulk-copy `mtime` timestamps (`2026-11-28`), and OS download provenance (`kMDItemWhereFroms` / `:Zone.Identifier`).
- **120 stratified public queries** (`30 dev / 90 test`, 20 per mandatory slice: `cross_lingual`, `opaque_name`, `scans_and_doc_photos`, `photos_visual`, `temporal_and_geo`, `exact_nav`).

## 4. Collecting `eval/personal/` Without Lexical Leakage (`AGENTS.md` Rule 3)
All personal files live under `eval/personal/` (gitignored; verified automatically via `git check-ignore`).

1. **Memory-First Search Diary (~80 queries):**
   ```bash
   # Step A: Record query from memory BEFORE opening Finder/Explorer
   uv run --project eval --python 3.12 python eval/personal_tools.py diary-add \
     --query "Studienbescheinigung Uni Mexiko" --lang de --slice cross_lingual

   # Step B: Once located, link file(s) by BLAKE3 hash
   uv run --project eval --python 3.12 python eval/personal_tools.py link \
     --diary-id diary_001 --grade2 ~/Documents/scan_0034.pdf
   ```
2. **Stratified 5-Second Flashcard Sampling (~80 queries):**
   ```bash
   uv run --project eval --python 3.12 python eval/personal_tools.py flashcard \
     --roots ~/Documents ~/Downloads ~/Pictures --count 15 --seconds 5
   ```
   *(Automatically skips secret paths and iCloud `SF_DATALESS` / OneDrive placeholders.)*
3. **Lock Stratified `25% dev / 75% test` Split & Audit:**
   ```bash
   uv run --project eval --python 3.12 python eval/personal_tools.py assign-splits
   uv run --project eval --python 3.12 python eval/personal_tools.py stats
   ```
