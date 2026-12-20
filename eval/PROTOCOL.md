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

## 3. Reproducible Public Benchmark (`eval/public/`)
- `make eval-public` runs `eval/make_messy_corpus.py` (`SEED = 20270131`) to materialize **3,000** messy multilingual files (DE/EN/ES/PT) across digital PDFs, 0-text-layer scanned PDFs, `.docx`/`.xlsx`/`.pptx`, Markdown/HTML/code, photographed documents, and visual JPEG photos with binary EXIF `DateTimeOriginal` + `GPSInfo`, ~70% lying bulk-copy `mtime` timestamps (`2026-11-28`), and OS download provenance (`kMDItemWhereFroms` / `:Zone.Identifier`).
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
