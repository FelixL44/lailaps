# Known-item search over one person's files, on one laptop

> **Two kinds of numbers.** Sections 4 to 7 report the `dev` splits, the public one (30 queries on a synthetic corpus; calibration was fitted on the same 30 queries) and the personal one (100 queries on the author's files). They were used to build the system. **Section 9 holds the final numbers:** the frozen `test` splits, evaluated once on 31 December 2026, after which the system was not changed. Section 11 maps the numbers to report files.
>
> The tables in Section 4 are from 30 December 2026, one run per collection. The personal run came before the rule for numbers and codes (5.5), which changes no `dev` ranking.

## Summary

- **Task.** Find the one file or photo a person has in mind, in German, English, Spanish or Portuguese, on a 16 GB laptop, with no network access. The output is a ranked list, not an answer.
- **System.** Three retrieval channels (BM25F over text and OCR, a 0.6B text embedding model, SigLIP 2 for photos). Each score is turned into a probability, and the probabilities are combined.
- **Result on `test`, synthetic files.** Recall@1 is 0.822 (74 of 90, 95 % bootstrap interval 0.74 to 0.90), against 0.411 for full-text search with OCR and 0.267 for a stopword-cleaned Spotlight query. 88 of 90 targets are in the top five.
- **Result on `test`, real files.** Real files are harder. Over 7,885 of the author's own files the same system puts 42 of 109 targets first (0.385, interval 0.29 to 0.48) and 77 in the top five. Full-text search with OCR reaches 21 and 42, cleaned Spotlight 18 and 27. Without the 15 queries that were written with the file in view it is 33 of 94, which is the fairer number.
- **What carried it.** On synthetic files the text embeddings (31 net queries at rank 1) and the score calibration (21). On real files the photo channel (20). There, calibration clearly helps the top five (57 to 77), but its gain at rank 1 is not proven (p = 0.09), and the text embeddings show no clear gain.
- **What did not help.** A 0.6B cross-encoder reranker changes the hits at rank 1 by at most two net queries in either direction, for 7 to 34 times the p95. It is switched off in the product. The time prior changed at most one hit at rank 1. A 4B embedding model puts exactly as many real files first as the 0.6B one.

## 1. Problem

Personal search is *known-item* retrieval. The person has seen the file, remembers something about it, and is looking for that file, not for files like it. This has three consequences.

1. **One right answer.** Recall@1 is the main metric. A result list full of related documents is a failure if the right one is missing.
2. **The memory does not match the file.** People remember "the enrolment certificate from the university in Mexico". The file is called `constancia_udg_2024.pdf` and is in Spanish. A photo is called `IMG_5001.jpg` and contains no words.
3. **Exact queries must not get worse.** Someone who types `package.json` wants `package.json`. A semantic system that loses this is worse than what the operating system ships.

The budget is part of the problem: p95 below 120 ms and at most 1.3 GB of memory for the warm search process, on a MacBook Pro M5 with 16 GB, with a runtime that also works on Windows. Models run through llama.cpp and ONNX Runtime.

## 2. Evaluation design

The evaluation was built before the system, because the easy way to build it is wrong. If you open a file and then write a query for it, the query borrows words from the file. BM25 then looks excellent, and the benchmark measures copying.

**Two collections.**

| | Public | Personal |
| :--- | :--- | :--- |
| Files | 3,000, generated from a fixed seed | the author's own |
| Queries | 120 (30 `dev`, 90 `test`), 20 per slice | 209 (100 `dev`, 109 `test`), 16 to 50 per slice |
| Status | complete, in the repository | collected, split locked; never leaves the device |

**How personal queries are collected without leakage.** There are two protocols, both enforced by a small tool ([`eval/personal_tools.py`](../eval/personal_tools.py)):

- *Memory first.* The query is recorded before the person looks for the file. The file is linked afterwards.
- *Five-second flashcards.* A file is shown for five seconds and hidden. Then the query is written from memory. The first batch drew files with meaningless names (`IMG_…`, `scan…`) first, so it is harder than a random sample.

Of the 209 personal queries, 186 come from flashcards and 2 from everyday use. **The other 21 break the rule:** they were written with the file in view (6 in `dev`, 15 in `test`), and they make up 13 of the 16 time and place queries and 8 of the 23 exact-name queries. They are marked in the data. The results for these two slices are therefore probably too good.

63 of the 100 personal `dev` queries were collected after the split was locked. They went into `dev` only, so `test` stayed as it was. Part of them was drawn like the first batch, the rest at random from files without a query, so personal `dev` and `test` are no longer samples of the same kind.

**Judgements.** Relevance is stored per content hash (BLAKE3), so renaming a file does not break the ground truth. Grade 2 is the file that was sought. Grade 1 is an older version or another photo of the same burst. Recall and MRR count only grade 2; NDCG uses both.

**Slices.** `cross_lingual`, `opaque_name` (names like `scan_0034.pdf`), `scans_and_doc_photos` (no text layer), `photos_visual`, `temporal_and_geo` and `exact_nav`. A query can belong to several, so the slice counts add up to more than 30.

**Split discipline.** The harness evaluates `dev` unless told otherwise, and logs every `test` run. Calibration is always fitted on `dev`, also when `test` is scored. The official run is one command that refuses to start twice. On the personal set, `S4` to `S6` use the calibration that ships in the product, not one fitted to the author's files (5.1).

**Baselines.** `B0` passes the raw query to Spotlight. `B1` helps Spotlight: stopwords removed, AND first, then OR, ties broken by file name and recency. `B2` is BM25 over names, folders and EXIF. `B3` is BM25F over everything that can be turned into text, including OCR.

## 3. System

**Indexing.** Text comes from the file format directly. Pages with fewer than 50 extractable characters, and all images, go through the operating system's OCR. Photos also get their EXIF date and a place name from an offline city table.

**Three channels.**

- *BM25F* over file name, folder, place and download origin, a header with title and date, and body. Query words of five letters or more also match inside longer words of a file name, which German compounds need. If no file contains a word and it looks like a typo, the closest word in the index is added to the query (5.5). A number or code that a file holds exactly as typed counts as strong evidence (5.5).
- *Dense text*: Qwen3-Embedding-0.6B (Q8, 1024 dimensions). Every chunk starts with a header made from the content: language, detected date, first two lines. File names stay out of the vectors, so a rename needs no new embedding.
- *Photos*: SigLIP 2 base. The query goes through the text tower as `a photo of <query>` and is compared with every image vector.

Both vector searches are exact, not approximate (5.3).

**Fusion.** Section 5.1 describes it.

**Priors.** The query is parsed for a year or season and for place names. A file whose content date agrees with the query gains 1.2 logits, and one that contradicts it loses 1.2. A matching place adds 1.0. These values were set by hand and not tuned. They are soft: nothing is filtered out. A file type named in the query ("Excel", "slides") works the same way with 1.2.

**Versions.** If several of the top 50 files share at least 90 % of their text, the last saved one takes the best of their places. This is skipped if the query names a time or if a query word fits only some of them.

`S5` is this complete system, and it is what the product ships. `S6` adds a cross-encoder, `S7` swaps in a larger embedding model. Both exist only in the evaluation.

## 4. Results on `dev`

### 4.1 The ladder

All rows come from one run on one code state.

| Stage | System | R@1 [95 % CI] | R@5 | MRR@10 | R@1 against `S5` (+/−) | p95 (ms) |
| :--- | :--- | ---: | ---: | ---: | ---: | ---: |
| `b0` | Spotlight, raw query | 0.167 [0.03, 0.30] | 0.167 | 0.167 | 0/17 | 321.6 |
| `b1` | Spotlight, cleaned query | 0.200 [0.07, 0.33] | 0.200 | 0.200 | 1/17 | 1,232.0 |
| `b2` | BM25 on names, folders, EXIF | 0.133 [0.03, 0.27] | 0.167 | 0.150 | 0/18 | 0.3 |
| `b3` | BM25F on full text and OCR | 0.367 [0.20, 0.53] | 0.400 | 0.383 | 1/12 | 5.5 |
| `s1` | dense only: bge-m3 | 0.567 [0.40, 0.73] | 0.700 | 0.614 | 2/7 | 12.8 |
| `s2-1024` | dense only: Qwen3 0.6B, 1024 d | 0.533 [0.37, 0.70] | 0.667 | 0.590 | 1/7 | 21.2 |
| `s2-512` | same, 512 d | 0.567 [0.40, 0.73] | 0.667 | 0.611 | 2/7 | 21.0 |
| `s3-doc-vector` | + content header, one vector per file | 0.533 [0.37, 0.70] | 0.633 | 0.569 | 1/7 | 21.8 |
| `s3-split-context` | + content header, chunks | 0.533 [0.37, 0.70] | 0.633 | 0.569 | 1/7 | 21.2 |
| `s4-rrf` | BM25F + dense + photos, rank fusion | 0.433 [0.27, 0.60] | 0.867 | 0.581 | 1/10 | 33.6 |
| `s4-calibrated` | same, calibrated fusion | 0.700 [0.53, 0.87] | 0.967 | 0.803 | 0/1 | 33.7 |
| `s5-mtime` | + time prior on modification date | 0.667 [0.50, 0.83] | 0.967 | 0.778 | 0/2 | 33.8 |
| **`s5-priors`** | **+ time prior on content date, place prior** | 0.733 [0.57, 0.87] | 1.000 | 0.842 | — | 38.4 |
| `s6-rerank-k5` | + reranker on top 5 | 0.767 [0.60, 0.90] | 1.000 | 0.858 | 2/1 | 327.0 |
| `s6-rerank-k10` | + reranker on top 10 | 0.767 [0.60, 0.90] | 0.967 | 0.855 | 2/1 | 616.7 |
| `s6-rerank-k20` | + reranker on top 20 | 0.733 [0.57, 0.87] | 0.967 | 0.833 | 2/2 | 1,203.7 |
| `s6-routed-k5` | + reranker on top 5, only if unsure | 0.767 [0.60, 0.90] | 1.000 | 0.858 | 2/1 | 323.2 |
| `s6-routed-k10` | + reranker on top 10, only if unsure | 0.767 [0.60, 0.90] | 0.967 | 0.855 | 2/1 | 601.1 |
| `s7-dense-4b` | dense only: Qwen3 4B | 0.633 [0.47, 0.80] | 0.700 | 0.661 | 3/6 | 93.9 |
| `s7-hybrid-4b` | `S5` with the 4B model | 0.800 [0.67, 0.93] | 1.000 | 0.883 | 2/0 | 106.9 |

`+/−` counts queries that only this stage or only `S5` gets right at rank 1. With 30 queries, a stage needs at least 6 one-sided wins before an exact sign test reaches p < 0.05. The gains over all baselines clear that bar (`b3`: 1/12, p = 0.003). The differences among `s4-calibrated`, `s5`, `s6` and `s7-hybrid-4b` do not: they are one or two queries each.

### 4.2 By slice (Recall@1)

| Stage | `cross_lingual` (5) | `opaque_name` (18) | `scans_and_doc_photos` (5) | `photos_visual` (8) | `temporal_and_geo` (5) | `exact_nav` (5) |
| :--- | ---: | ---: | ---: | ---: | ---: | ---: |
| `b1` | 0.00 | 0.06 | 0.00 | 0.00 | 0.00 | 1.00 |
| `b3` | 0.00 | 0.28 | 0.60 | 0.25 | 0.60 | 1.00 |
| `s3-split-context` | 1.00 | 0.39 | 0.60 | 0.00 | 0.40 | 0.40 |
| `s4-rrf` | 0.20 | 0.44 | 0.80 | 0.38 | 0.80 | 0.60 |
| `s4-calibrated` | 0.80 | 0.56 | 0.60 | 0.38 | 0.80 | 1.00 |
| `s5-mtime` | 0.80 | 0.50 | 0.60 | 0.25 | 0.60 | 1.00 |
| `s5-priors` | 0.80 | 0.61 | 0.60 | 0.50 | 1.00 | 1.00 |
| `s6-rerank-k5` | 0.80 | 0.67 | 0.80 | 0.50 | 1.00 | 1.00 |
| `s7-hybrid-4b` | 0.80 | 0.72 | 1.00 | 0.50 | 1.00 | 1.00 |

With five queries in most slices, one query is 0.20. The slices show where a component works at all, not how well. Three things are visible at this resolution:

- BM25F never finds a cross-lingual target at rank 1 (0 of 5). Dense retrieval finds all 5.
- Dense retrieval alone loses 3 of 5 exact file-name queries. It cannot be used without BM25.
- Text channels alone find no purely visual photo. The hits of `B3` in that slice are photos whose place and date are in EXIF.

### 4.3 Leave-one-out

The ladder shows what a component adds in the order in which it was added. Leave-one-out shows what the finished system loses without it. It runs on `S5`, because that is what ships. The index is built once and each component is switched off at query time.

| Without | R@1 | R@5 | MRR@10 | Δ R@1 [95 % CI] | +/− | p |
| :--- | ---: | ---: | ---: | ---: | ---: | ---: |
| *nothing (`S5`)* | 0.733 | 1.000 | 0.842 | — | — | — |
| BM25F | 0.667 | 0.833 | 0.722 | -0.067 [-0.23, +0.10] | 2/4 | 0.688 |
| Dense text | 0.367 | 0.600 | 0.456 | -0.367 [-0.53, -0.20] | 0/11 | < 0.001 |
| Photo channel | 0.700 | 0.833 | 0.753 | -0.033 [-0.10, +0.00] | 0/1 | 1.000 |
| Calibration (rank fusion instead) | 0.433 | 0.800 | 0.559 | -0.300 [-0.50, -0.10] | 1/10 | 0.012 |
| Coverage (5.5) | 0.733 | 1.000 | 0.836 | +0.000 [+0.00, +0.00] | 0/0 | 1.000 |
| Versions | 0.733 | 1.000 | 0.842 | +0.000 [+0.00, +0.00] | 0/0 | 1.000 |
| Query-type gate | 0.733 | 0.967 | 0.831 | +0.000 [+0.00, +0.00] | 0/0 | 1.000 |
| Time prior | 0.733 | 1.000 | 0.842 | +0.000 [+0.00, +0.00] | 0/0 | 1.000 |
| Place prior | 0.733 | 1.000 | 0.842 | +0.000 [+0.00, +0.00] | 0/0 | 1.000 |
| File type prior | 0.733 | 1.000 | 0.842 | +0.000 [+0.00, +0.00] | 0/0 | 1.000 |

- **Dense text and calibration carry the system.** Their intervals exclude zero and their exact sign tests give p < 0.001 and p = 0.012. After a Bonferroni correction for ten comparisons (threshold 0.005) only dense text stays significant.
- **BM25 matters for exactly what it is there for.** Without it, `exact_nav` falls from 1.0 to 0.4, while `cross_lingual` rises from 0.8 to 1.0. The net loss of two queries hides these two opposite effects.
- **The photo channel shows up at Recall@5** (1.000 to 0.833), not at rank 1. Section 6 explains why photos rarely reach rank 1 on this corpus.
- **The other six are not justified by this data.** None of them changes a hit at rank 1. For time there is a reason: BM25F already indexes the content date as text, so "2019" matches lexically. The prior should matter for phrases such as "last summer", and the public queries contain none. Coverage and versions were built for problems seen on real files (4.5, 5.5).

### 4.4 Cost

![Recall@1 against p95 latency and memory](pareto_dev.svg)

The memory axis adds the size of the memory-mapped model weights to the process footprint. macOS leaves those pages out of `phys_footprint`, which would make a 4B model look free. By this stricter count `S5` is over 1.3 GB (1,660 MiB). By footprint alone, which is how the budget was defined, it is at 1,051 MiB here and at 1,191 MiB on the author's files.

### 4.5 Real files

The same ladder on 100 personal `dev` queries over 7,885 files. `S4` to `S6` use the calibration that ships in the product. The last two columns compare with `S5` at rank 1.

| Stage | System | R@1 [95 % CI] | R@5 | R@20 | p95 (ms) | +/− | p |
| :--- | :--- | ---: | ---: | ---: | ---: | ---: | ---: |
| `b1` | Spotlight, cleaned query | 0.21 [0.13, 0.29] | 0.30 | 0.41 | 1,353 | 6/27 | < 0.001 |
| `b3` | BM25F on full text and OCR | 0.24 [0.16, 0.32] | 0.45 | 0.56 | 3 | 7/25 | 0.002 |
| `s3-split-context` | dense only: Qwen3 0.6B with content header | 0.26 [0.18, 0.35] | 0.44 | 0.54 | 22 | 1/17 | < 0.001 |
| `s4-rrf` | three channels, rank fusion | 0.16 [0.09, 0.23] | 0.47 | 0.72 | 31 | 3/29 | < 0.001 |
| `s4-calibrated` | same, calibrated fusion | 0.38 [0.29, 0.47] | 0.67 | 0.85 | 32 | 2/6 | 0.289 |
| `s5-priors` | **complete system** | 0.42 [0.33, 0.52] | 0.71 | 0.90 | 37 | — | — |
| `s6-rerank-k5` | + reranker on top 5 | 0.43 [0.34, 0.53] | 0.71 | 0.90 | 448 | 8/7 | 1.000 |
| `s6-rerank-k20` | + reranker on top 20 | 0.44 [0.34, 0.54] | 0.77 | 0.90 | 3,349 | 10/8 | 0.815 |
| `s6-routed-k5` | + reranker on top 5, only if unsure | 0.45 [0.36, 0.55] | 0.71 | 0.90 | 295 | 3/0 | 0.250 |
| `s7-hybrid-4b` | `S5` with the 4B model | 0.42 [0.32, 0.52] | 0.70 | 0.87 | 103 | 6/6 | 1.000 |

- **The gain over the baselines holds on real files**, against Spotlight and against full-text search.
- **Rank fusion puts fewer targets first than full-text search here** (16 against 24). With calibration the same three channels put 38 targets first instead of 16 (25 won, 3 lost, p < 0.001). On the public set the same step is 13 to 21.
- **The 4B model has no advantage here**, unlike on the public set.
- **The rerankers win and lose about equally many queries.** The routed one wins 3 and loses none (p = 0.25). The top 20 variant puts 77 instead of 71 targets in the top five (11 won, 5 lost, p = 0.21) at a p95 of 3.3 seconds.

Leave-one-out on the same queries:

| Without | R@1 | R@5 | MRR@10 | Δ R@1 [95 % CI] | +/− | p |
| :--- | ---: | ---: | ---: | ---: | ---: | ---: |
| *nothing (`S5`)* | 0.420 | 0.710 | 0.542 | — | — | — |
| BM25F | 0.360 | 0.570 | 0.460 | -0.060 [-0.12, -0.01] | 1/7 | 0.070 |
| Dense text | 0.380 | 0.660 | 0.500 | -0.040 [-0.12, +0.04] | 7/11 | 0.481 |
| Photo channel | 0.340 | 0.570 | 0.424 | -0.080 [-0.14, -0.03] | 0/8 | 0.008 |
| Calibration (rank fusion instead) | 0.280 | 0.510 | 0.370 | -0.140 [-0.24, -0.04] | 7/21 | 0.013 |
| Coverage (5.5) | 0.360 | 0.710 | 0.505 | -0.060 [-0.12, -0.01] | 1/7 | 0.070 |
| Versions | 0.400 | 0.710 | 0.532 | -0.020 [-0.05, +0.00] | 0/2 | 0.500 |
| Query-type gate | 0.410 | 0.700 | 0.530 | -0.010 [-0.03, +0.00] | 0/1 | 1.000 |
| Time prior | 0.420 | 0.690 | 0.533 | +0.000 [-0.03, +0.03] | 1/1 | 1.000 |
| Place prior | 0.420 | 0.720 | 0.542 | +0.000 [+0.00, +0.00] | 0/0 | 1.000 |
| File type prior | 0.430 | 0.710 | 0.549 | +0.010 [+0.00, +0.03] | 1/0 | 1.000 |

- **Calibration is the largest effect at rank 1.** At Recall@5 three components matter clearly: calibration (0.71 to 0.51), BM25F and photos (both to 0.57), each with p < 0.002.
- **Dense text matters less than on the public set, the photo channel more.** Without dense text 11 queries are lost at rank 1 and 7 others won.
- **The place prior and the file type prior show no benefit here.** One likely reason for the first: 8 of the first 14 time and place queries point to photos without a stored location.

## 5. Five findings

### 5.1 Calibrating the scores moved Recall@1, swapping small models did not

The three channels produce numbers that cannot be compared. BM25 is unbounded and depends on the query. Cosines are bounded but not on the same scale: with the fitted parameters, a text cosine reaches a probability of 0.5 at 0.58, a photo cosine already at 0.18.

The usual answer is reciprocal rank fusion, which ignores the scores. It is a poor fit here. Dense and photo search *always* return 50 neighbours, so the first of 50 irrelevant photos gets the same weight as an exact file-name match.

Instead, each channel gets a logistic function fitted on `dev` (Platt scaling), `p = σ(a·f(s) + b)`, with `f(s) = ln(1 + s)` for BM25. A query-type gate `g` lowers photo evidence for document queries and the reverse. The combination assumes independent evidence:

```
score(file) = logit(1 − Π (1 − g·p)) + priors
```

Since 5.5 the keyword channel has a third factor, the share of the query that the file covers.

Swapping rank fusion for calibrated fusion moves Recall@1 from 0.433 to 0.700 with the same three channels and the same candidates (Recall@20 is 1.000 in both): 10 queries won, 2 lost, p = 0.039. On real files the step is larger (4.5). `exact_nav` rises from 0.6 to 1.0. This step also introduces the gate, but leave-one-out shows that the gate alone changes nothing at rank 1. For comparison, each step among the dense stages that fit the budget (`s1` to `s3`) moved Recall@1 by at most one query.

The fit is small: two parameters per channel, 13 to 21 positive examples each (`dev_s5-priors.calibration.json`). It is also the part that transfers worst, since BM25 scores grow with the corpus. On the first 37 personal `dev` queries we compared the shipped parameters with a refit on those queries: the refit was no better (16 hits at rank 1 both times, MRR 0.547 shipped and 0.535 refitted). The personal run therefore uses the shipped parameters, the ones every user gets.

### 5.2 The modification date is wrong, and using it hurts

Copy a photo folder to a new computer and every file was "modified" today. A time prior on the modification date then punishes the right files.

On `dev`, adding a time prior on the modification date lowers Recall@1 from 0.700 to 0.667, and `temporal_and_geo` from 0.8 to 0.6. Using the date found in the content or in EXIF, together with the place prior, gives 0.733 and 1.0. The direction is what one would expect, but this is one query per step.

Two caveats. The corpus was *built* with false modification dates: 70 % of the distractor documents carry one bulk-copy date. So this measures how much damage that situation does, not how common it is. And the content date only avoids the damage. Switching off any single prior loses no query at rank 1 (4.3), so the extra query of `S5` cannot be assigned to one of them.

### 5.3 Approximate search failed, first for photos, then for text

HNSW is the default choice for nearest neighbours. For photos it silently failed. On a small gallery of 460 images, the graph search returned **none** of the true top 5 for 5 of 22 photo queries, and 77 % of the true top 5 overall.

A plausible reason is the modality gap. Image vectors lie close to each other and all text queries lie far away from them. The graph connects images to images; a walk that enters from far outside can stop in the wrong region. We did not test this explanation further.

The fix is to not approximate. A person has thousands of photos, not billions, and an exact scan over 10,000 of them takes about 5 ms. Together with one more change (images full of text got their own places in the channel), MRR on the gallery rose from 0.553 to 0.712 and Recall@20 from 0.741 to 0.972.

For text vectors we first believed HNSW was fine, because the complete system still found the file for all but one `dev` query. It was not. In a side test with 28 short German queries on 2,179 text vectors, the graph search missed the nearest document for 3 of them, for example the only warranty card for the query "Garantie". With a larger search budget (`expansion_search` 1600, most of the index) it found them again. Text search is now exact as well: 18 ms for 50,000 vectors.

The tables show how much had been hidden. Between the runs of 23 and 30 December, exact search was the only change to the dense-only stages. Targets in the top five rose from 16 to 21 of 30 (`s1`), from 16 to 20 (`s2-1024`) and from 17 to 19 (`s3`). In the complete system the other channels had covered for most of these losses: Recall@1 is 0.733 in both runs.

The lesson is about testing: nothing crashed and the results looked plausible. Only the comparison with exact search showed it. And a benchmark that stays at 100 % Recall@5 does not prove that every part of the system works.

### 5.4 The benchmark could not see the worst failure

On the author's own photo library, short German photo queries returned chat screenshots. The public benchmark showed nothing, because it contained no chat screenshots.

Two attempts to fix this failed in instructive ways:

- **A prefix that helped in practice and cost recall on `dev`.** `a photo of …` before every query pulled German queries back to photos. On `dev` it lowered Recall@20 from 0.967 to 0.933 and MRR from 0.795 to 0.780, because one target photo fell out of the candidate list. This was first reported without the Recall@20 loss and corrected later. The changes in 5.3 brought both back.
- **A higher BM25 weight that looked neutral and was worse.** Exact word matches counted too little on a larger collection, so BM25 was normalised and raised. `dev` did not move. In real use the results got worse: screenshots that merely *mention* the words rose above the photos. The change was dropped and never committed, so there is no report for it.

The answer was a second small benchmark: 460 images, 36 `dev` queries, where photo queries and screenshot queries pull in opposite directions. A change to the fusion should pass both.

### 5.5 Real queries showed what the synthetic ones hid

On the public set, 22 of 30 targets were first and all 30 in the top five. The same code on the first 37 personal `dev` queries put 13 first and 23 in the top five. We looked at every miss.

**One rare word could outweigh the rest of the query.** BM25 adds up word scores, so a file that contains one rare query word can beat a file that contains most of the query. The fix multiplies the keyword evidence by the share of the query the file covers, with rare words counting more:

```
c(file) = Σ idf(query words in the file) / Σ idf(all query words)
keyword evidence = g · p · c
```

A year that was already understood as a time no longer counts as a word. The file type prior came in the same step.

| `dev`, shipped calibration | R@1 | R@5 | R@20 | MRR@10 |
| :--- | ---: | ---: | ---: | ---: |
| Personal (37), before | 13 | 23 | 32 | 0.477 |
| Personal (37), after | 16 | 25 | 34 | 0.547 |
| Public (30), before | 22 | 30 | 30 | 0.836 |
| Public (30), after | 22 | 30 | 30 | 0.842 |

Three queries were won at rank 1 and none lost (p = 0.25), so this is a direction, not proof. The 63 queries collected afterwards point the same way: there the coverage factor wins 4 queries and loses 1. The complete system puts 41 % of them first, against 43 % of the first 37, so there is no sign that the changes were fitted to those. On the first 37, Recall@1 falls back to 13 without the coverage factor, so nearly all of the gain comes from it. The public set barely shows the problem: there, Recall@1 is the same with and without the factor, and MRR differs by 0.006.

**Typos hurt every channel.** One artificial typo per query lowers the hits at rank 1 from 16 to 14 (personal), 22 to 21 (public) and 16 to 10 (screenshots), because the embedding models read the misspelled word too. With the closest indexed word added next to the typed one, these become 15, 23 and 13. Correctly spelled queries keep their hits at rank 1; one personal target drops out of the top 20. The difficult part is to leave correct words alone. Of 132 correct everyday words, 28 got a wrong addition at first. The check that brought this down to 6 uses the photo model's tokenizer: a misspelled word usually breaks into more pieces than the word that was meant.

**Numbers and codes could hardly be found.** No `dev` query is an invoice or customer number, so neither set showed this. A separate test did: 100 codes that occur in exactly one file, each used as the whole query. The calibration reads a single keyword hit in a text as p ≈ 0, so files that merely looked similar came first. Now a file that holds the typed code gets a keyword probability of at least 0.9. A code has three or more digits, is not a year and occurs in at most 20 files.

| Artificial code queries (100 each) | R@1 before | R@1 after | R@5 before | R@5 after |
| :--- | ---: | ---: | ---: | ---: |
| Code, personal files, one per file | 6 | 73 | 8 | 90 |
| Word and code, personal files | 26 | 98 | 35 | 98 |
| Code, public files | 18 | 99 | 31 | 99 |
| Word and code, public files | 25 | 98 | 42 | 98 |

The codes were drawn from the indexed text, so this tests the ranking and not the text recognition. On all three `dev` sets every query keeps its rank within the top 10. That makes the rule an exception: we otherwise adopt only what improves the personal `dev` queries, and this one cannot, because they contain no codes.

**What is left.** Of the 29 targets outside the top five, about a third have nearly identical twins: several shots of one scene, or copies and versions of one document. Others are people described by their looks, or a word the file does not use. A better fusion cannot fix these.

## 6. Error taxonomy

This section covers the public set. `S5` misses rank 1 for 8 of 30 `dev` queries. All 8 were inspected one by one on 23 December; the same 8 miss in the current run.

| Cause | Queries | Example |
| :--- | ---: | :--- |
| **Same scene, not judged** | 3 | The top result is another photo of a dog in snow. It belongs to a different query, so it counts as wrong. |
| **Related document wins** | 2 | "Scanned birth certificate … for the passport application" returns the passport scan. |
| **Shared words beat the answer** | 2 | German "Studienbescheinigung" matches a German certificate; the Spanish one from Mexico is second (third on 23 December). |
| **False friend across channels** | 1 | "Rotes Auto" (red car) matches the Portuguese "*Auto* de vistoria", an inspection record. |

Seven of the 8 targets are in the top 3. The other one was lost completely at first: a query with the compound "Mietkautionsbürgschaftsschein" for a scan titled "Bürgschaftsurkunde für Mietkaution". BM25 does not split compounds, and the embedding model preferred another letter about a deposit. In the current code it is fourth, so all 30 targets are in the top five.

The first row is a flaw in the benchmark, not in the search. The generator draws several photos of the same scene for different queries, and the judgements do not know about each other. A query such as "brown dog in deep snow" cannot tell them apart. This puts a ceiling on Recall@1 for photos, and it affects `test` in the same way. The judgements were left as they are, because `test` is frozen; Recall@5 is the more meaningful photo metric here.

## 7. Negative results

**The reranker did not help enough.** Qwen3-Reranker-0.6B re-scores the top 5, 10 or 20 files, and its calibrated probability replaces the dense evidence. Recall@1 goes from 0.733 to 0.767, 0.767 and 0.733: with the top 5, two queries won and one lost. p95 rises from 38 ms to 327, 617 and 1,204 ms. A router that skips the reranker when the first result leads clearly has the same quality as the top 5 variant and the same p95 (323 ms). An earlier run on 23 December had the reranker losing one or two queries, so its sign is not stable. Real files give the same picture (4.5). An earlier version, in which the reranker also replaced BM25 evidence, scored 0.2 on `exact_nav`: a cross-encoder does not reward an exact file name.

There is a plausible reason. The reranker reads text, and half of the remaining public errors are photos. On real files it costs photos directly: `photos_visual` falls from 0.32 to 0.11 when it always runs, while most text slices gain. It is also a small model reading at most 256 tokens.

**The 4B model is better only on the synthetic set, and it does not fit.** Replacing the 0.6B embedding model with the 4B version gives the best row in 4.1: Recall@1 0.800, Recall@5 1.000, and all five scan queries at rank 1. The gain over `S5` is two queries (p = 0.5). On real files there is none: 42 of 100 with both models. The price is certain: 4.0 GiB of weights instead of 0.6, a p95 of 107 instead of 38 ms, and indexing at 294 instead of 1,502 files per minute.

**Chunking could not be tested.** One vector per document and overlapping chunks give identical results, because no synthetic document is long enough to be split. The public benchmark says nothing about this choice. On real files chunks put 26 instead of 23 targets first (5 won, 2 lost, p = 0.45), which does not settle it either.

**Matryoshka truncation to 512 dimensions** halves the vector index. It wins one net query at rank 1 on the public set (0.533 to 0.567) and loses two on real files (0.20 to 0.18). Both are within noise.

**Ideas for the keyword and text channels that did not pay off.** Each was measured on both `dev` sets and dropped:

| Idea | Hits at rank 1, personal (from 16) | Hits at rank 1, public (from 22) |
| :--- | ---: | ---: |
| Field weights of another open-source file search | 13 | 19 |
| File name weight 5 instead of 3 | 15 | 21 |
| File name weight 2 instead of 3 | 16 | 23 |
| Folder weight 3 instead of 1.5 | 16 | 22 |
| Body weight 2 instead of 1 | 16 | 21 |
| Body weight 0.5 instead of 1 | 16 | 24 |

Two rows look like gains, but they are one and two queries on the synthetic set (p = 1.0 and 0.5) and none on the real files, so neither was adopted. A separate vector for file and folder names, names inside the embedded text and a longer photo candidate list did not help either.

Five more ideas, taken from other local search tools, were measured later on 100 personal `dev` queries (42 at rank 1, 71 in the top five):

| Idea | R@1 (from 42) | R@5 (from 71) |
| :--- | ---: | ---: |
| Words count double and meaning half if the query contains a code | 42 | 71 |
| A word no file contains also matches longer words that start with it | 42 | 71 |
| Confusable characters in codes (0/O, 2/Z) are tried as well | 42 | 71 |
| Keyword hits count only if every word occurs, unless no file has them all | 42 | 71 |
| The same without that exception | 41 | 68 |
| Vector scores measured as distance from the query's average | 35 | 58 |
| The same in standard deviations | 37 | 56 |

The first and third concern codes, which these queries do not contain. The first led to the rule in 5.5.

**LLM query rewriting was not run.** It was planned as part of `S7` and would need several more gigabytes of memory.

## 8. Threats to validity

- **Few queries.** On public `dev` one query is 0.033 and the interval around the main result is 0.30 wide. `test` has 90 and 109 queries, with intervals of 0.16 and 0.19. Most neighbouring rungs of the ladder cannot be separated on either.
- **`dev` was used for decisions.** Calibration was fitted on the same 30 queries that are reported in Section 4, and many choices were made by looking at them. Only Section 9 is free of this.
- **The personal set is one person's files.** 100 `dev` queries, one query is 0.01. The changes in 5.5 were chosen by looking at the first 37, so their gain there is optimistic. The other 63 point the same way. The personal `test` split does not settle it (9.3).
- **Synthetic data.** The photos are drawings and the scans are clean. The same author wrote the documents and the queries, with rules against shared words but no independent check.
- **Scale.** One load test with 50,000 synthetic files (36,000 with text, 14,000 photos), same 30 `dev` queries: p50 37 ms, p95 42 ms, Recall@1 0.733, Recall@5 0.967, 47 minutes to build, 113 MB index. A fresh process that opens an index of this size uses 1,290 MiB after 30 searches, just under the budget (measured with placeholder vectors of the same size). The vocabulary is synthetic, so real text will make the keyword index larger.
- **Latency.** It depends on the state of the machine. For `S5` the p95 is 38 ms in the run of Section 4 and 37 ms on real files. Earlier reports from other days and code states gave 50 to 81 ms, and on battery it was 77 and 92 ms. Small differences between stages mean nothing. The official run gave 41 ms on the public and 37 ms on the personal files, on mains power.
- **Memory.** The footprint is not stable between runs. For the same system on the same real files, two parts of the official run measured 1,155 and 1,765 MiB, and earlier `dev` runs 888 and 1,191 MiB. The evaluation builds the index in the process that is measured, and macOS takes back freed memory late, which may explain the spread. One of these values is over the budget of 1.3 GB.
- **Spotlight.** `B0` and `B1` depend on the system's own index. In a fresh clone, `B0` first scored 0.000 because Spotlight had not finished; the runner now waits for it.

## 9. Test results

One official run (`make eval-final`, see [PROTOCOL.md](../eval/PROTOCOL.md)) on 31 December 2026, on commit `6779f5c`. It covers both collections and all stages. Nothing in this section was used to change the system. `+/−` and `p` compare with `S5`, as in Section 4.

### 9.1 Public, 90 queries

| Stage | System | R@1 [95 % CI] | R@5 | MRR@10 | +/− | p | p95 (ms) |
| :--- | :--- | ---: | ---: | ---: | ---: | ---: | ---: |
| `b0` | Spotlight, raw query | 0.156 [0.09, 0.23] | 0.156 | 0.156 | 0/60 | < 0.001 | 172.2 |
| `b1` | Spotlight, cleaned query | 0.267 [0.18, 0.36] | 0.300 | 0.281 | 0/50 | < 0.001 | 696.5 |
| `b2` | BM25 on names, folders, EXIF | 0.144 [0.08, 0.22] | 0.144 | 0.144 | 0/61 | < 0.001 | 0.1 |
| `b3` | BM25F on full text and OCR | 0.411 [0.31, 0.51] | 0.444 | 0.430 | 1/38 | < 0.001 | 5.3 |
| `s1` | dense only: bge-m3 | 0.656 [0.56, 0.76] | 0.700 | 0.676 | 1/16 | < 0.001 | 13.0 |
| `s2-1024` | dense only: Qwen3 0.6B, 1024 d | 0.667 [0.57, 0.77] | 0.711 | 0.688 | 1/15 | < 0.001 | 21.4 |
| `s2-512` | same, 512 d | 0.667 [0.57, 0.77] | 0.711 | 0.688 | 2/16 | 0.001 | 21.0 |
| `s3-doc-vector` | + content header, one vector per file | 0.689 [0.59, 0.78] | 0.744 | 0.714 | 0/12 | < 0.001 | 21.3 |
| `s3-split-context` | + content header, chunks | 0.689 [0.59, 0.78] | 0.744 | 0.714 | 0/12 | < 0.001 | 21.3 |
| `s4-rrf` | BM25F + dense + photos, rank fusion | 0.533 [0.42, 0.63] | 0.844 | 0.657 | 1/27 | < 0.001 | 33.0 |
| `s4-calibrated` | same, calibrated fusion | 0.756 [0.67, 0.84] | 0.944 | 0.832 | 0/6 | 0.031 | 33.2 |
| `s5-mtime` | + time prior on modification date | 0.756 [0.67, 0.84] | 0.944 | 0.832 | 0/6 | 0.031 | 33.4 |
| **`s5-priors`** | **complete system** | 0.822 [0.74, 0.90] | 0.978 | 0.876 | — | — | 41.0 |
| `s6-rerank-k5` | + reranker on top 5 | 0.822 [0.74, 0.90] | 0.978 | 0.876 | 3/3 | 1.000 | 328.7 |
| `s6-rerank-k10` | + reranker on top 10 | 0.811 [0.72, 0.89] | 0.967 | 0.869 | 2/3 | 1.000 | 629.2 |
| `s6-rerank-k20` | + reranker on top 20 | 0.800 [0.71, 0.88] | 0.956 | 0.860 | 2/4 | 0.688 | 1,216.3 |
| `s6-routed-k5` | + reranker on top 5, only if unsure | 0.822 [0.74, 0.90] | 0.978 | 0.876 | 3/3 | 1.000 | 319.7 |
| `s6-routed-k10` | + reranker on top 10, only if unsure | 0.811 [0.72, 0.89] | 0.967 | 0.869 | 2/3 | 1.000 | 592.3 |
| `s7-dense-4b` | dense only: Qwen3 4B | 0.711 [0.61, 0.80] | 0.733 | 0.724 | 4/14 | 0.031 | 94.0 |
| `s7-hybrid-4b` | `S5` with the 4B model | 0.856 [0.78, 0.92] | 0.978 | 0.898 | 4/1 | 0.375 | 110.5 |

Recall@1 by slice:

| Stage | `cross_lingual` (15) | `opaque_name` (51) | `scans_and_doc_photos` (15) | `photos_visual` (22) | `temporal_and_geo` (15) | `exact_nav` (15) |
| :--- | ---: | ---: | ---: | ---: | ---: | ---: |
| `b1` | 0.07 | 0.14 | 0.00 | 0.00 | 0.13 | 0.93 |
| `b3` | 0.00 | 0.37 | 0.53 | 0.14 | 0.47 | 0.93 |
| `s4-rrf` | 0.13 | 0.51 | 0.87 | 0.23 | 0.60 | 0.93 |
| `s4-calibrated` | 0.87 | 0.61 | 0.87 | 0.27 | 0.73 | 1.00 |
| `s5-priors` | 0.87 | 0.73 | 0.87 | 0.50 | 1.00 | 1.00 |
| `s7-hybrid-4b` | 1.00 | 0.76 | 1.00 | 0.50 | 1.00 | 0.93 |

Leave-one-out on `S5`:

| Without | First (of 90) | +/− | p | Top five (of 90) | +/− | p |
| :--- | ---: | ---: | ---: | ---: | ---: | ---: |
| *nothing (`S5`)* | 74 | — | — | 88 | — | — |
| BM25F | 72 | 0/2 | 0.500 | 87 | 0/1 | 1.000 |
| Dense text | 43 | 1/32 | < 0.001 | 56 | 0/32 | < 0.001 |
| Photo channel | 68 | 0/6 | 0.031 | 72 | 1/17 | < 0.001 |
| Calibration (rank fusion instead) | 53 | 0/21 | < 0.001 | 70 | 1/19 | < 0.001 |
| Coverage (5.5) | 71 | 0/3 | 0.250 | 86 | 0/2 | 0.500 |
| Versions | 74 | 0/0 | 1.000 | 88 | 0/0 | 1.000 |
| Query-type gate | 74 | 0/0 | 1.000 | 88 | 0/0 | 1.000 |
| Time prior | 74 | 0/0 | 1.000 | 88 | 0/0 | 1.000 |
| Place prior | 74 | 0/0 | 1.000 | 88 | 0/0 | 1.000 |
| File type prior | 74 | 0/0 | 1.000 | 88 | 0/0 | 1.000 |

![Recall@1 against p95 latency and memory, public test split](pareto_test.svg)

### 9.2 Real files, 109 queries

| Stage | System | R@1 [95 % CI] | R@5 | MRR@10 | +/− | p | p95 (ms) |
| :--- | :--- | ---: | ---: | ---: | ---: | ---: | ---: |
| `b0` | Spotlight, raw query | 0.083 [0.04, 0.14] | 0.128 | 0.108 | 2/35 | < 0.001 | 88.9 |
| `b1` | Spotlight, cleaned query | 0.165 [0.10, 0.24] | 0.248 | 0.200 | 8/32 | < 0.001 | 849.1 |
| `b2` | BM25 on names, folders, EXIF | 0.119 [0.06, 0.18] | 0.266 | 0.172 | 6/35 | < 0.001 | 0.1 |
| `b3` | BM25F on full text and OCR | 0.193 [0.12, 0.27] | 0.385 | 0.270 | 5/26 | < 0.001 | 3.3 |
| `s1` | dense only: bge-m3 | 0.138 [0.07, 0.20] | 0.358 | 0.223 | 5/32 | < 0.001 | 7.6 |
| `s2-1024` | dense only: Qwen3 0.6B, 1024 d | 0.147 [0.08, 0.22] | 0.376 | 0.237 | 3/29 | < 0.001 | 21.2 |
| `s2-512` | same, 512 d | 0.156 [0.09, 0.23] | 0.367 | 0.244 | 4/29 | < 0.001 | 21.0 |
| `s3-doc-vector` | + content header, one vector per file | 0.193 [0.12, 0.27] | 0.394 | 0.281 | 6/27 | < 0.001 | 21.2 |
| `s3-split-context` | + content header, chunks | 0.165 [0.10, 0.24] | 0.394 | 0.253 | 4/28 | < 0.001 | 21.3 |
| `s4-rrf` | BM25F + dense + photos, rank fusion | 0.202 [0.13, 0.28] | 0.413 | 0.293 | 6/26 | < 0.001 | 31.3 |
| `s4-calibrated` | same, calibrated fusion | 0.294 [0.21, 0.38] | 0.670 | 0.440 | 1/11 | 0.006 | 32.7 |
| `s5-mtime` | + time prior on modification date | 0.294 [0.21, 0.38] | 0.633 | 0.426 | 1/11 | 0.006 | 32.1 |
| **`s5-priors`** | **complete system** | 0.385 [0.29, 0.48] | 0.706 | 0.508 | — | — | 36.7 |
| `s6-rerank-k5` | + reranker on top 5 | 0.385 [0.29, 0.48] | 0.706 | 0.522 | 7/7 | 1.000 | 342.8 |
| `s6-rerank-k10` | + reranker on top 10 | 0.394 [0.30, 0.49] | 0.706 | 0.525 | 8/7 | 1.000 | 642.1 |
| `s6-rerank-k20` | + reranker on top 20 | 0.404 [0.31, 0.50] | 0.697 | 0.529 | 10/8 | 0.815 | 1,257.6 |
| `s6-routed-k5` | + reranker on top 5, only if unsure | 0.394 [0.30, 0.49] | 0.706 | 0.513 | 2/1 | 1.000 | 259.3 |
| `s6-routed-k10` | + reranker on top 10, only if unsure | 0.404 [0.31, 0.50] | 0.743 | 0.529 | 3/1 | 0.625 | 520.2 |
| `s7-dense-4b` | dense only: Qwen3 4B | 0.183 [0.11, 0.26] | 0.385 | 0.261 | 4/26 | < 0.001 | 94.2 |
| `s7-hybrid-4b` | `S5` with the 4B model | 0.385 [0.29, 0.48] | 0.706 | 0.507 | 3/3 | 1.000 | 104.0 |

Recall@1 by slice:

| Stage | `cross_lingual` (15) | `opaque_name` (21) | `scans_and_doc_photos` (26) | `photos_visual` (27) | `temporal_and_geo` (10) | `exact_nav` (12) |
| :--- | ---: | ---: | ---: | ---: | ---: | ---: |
| `b1` | 0.20 | 0.24 | 0.12 | 0.04 | 0.00 | 0.58 |
| `b3` | 0.33 | 0.29 | 0.19 | 0.04 | 0.10 | 0.25 |
| `s4-rrf` | 0.13 | 0.29 | 0.35 | 0.04 | 0.00 | 0.33 |
| `s4-calibrated` | 0.27 | 0.33 | 0.27 | 0.41 | 0.00 | 0.25 |
| `s5-priors` | 0.20 | 0.43 | 0.31 | 0.41 | 0.60 | 0.42 |
| `s7-hybrid-4b` | 0.20 | 0.38 | 0.35 | 0.37 | 0.60 | 0.50 |

Leave-one-out on `S5`:

| Without | First (of 109) | +/− | p | Top five (of 109) | +/− | p |
| :--- | ---: | ---: | ---: | ---: | ---: | ---: |
| *nothing (`S5`)* | 42 | — | — | 77 | — | — |
| BM25F | 40 | 3/5 | 0.727 | 67 | 1/11 | 0.006 |
| Dense text | 40 | 4/6 | 0.754 | 72 | 7/12 | 0.359 |
| Photo channel | 22 | 2/22 | < 0.001 | 51 | 1/27 | < 0.001 |
| Calibration (rank fusion instead) | 32 | 9/19 | 0.087 | 57 | 4/24 | < 0.001 |
| Coverage (5.5) | 33 | 1/10 | 0.012 | 73 | 1/5 | 0.219 |
| Versions | 42 | 0/0 | 1.000 | 78 | 1/0 | 1.000 |
| Query-type gate | 39 | 0/3 | 0.250 | 75 | 0/2 | 0.500 |
| Time prior | 41 | 0/1 | 1.000 | 77 | 0/0 | 1.000 |
| Place prior | 41 | 1/2 | 1.000 | 76 | 0/1 | 1.000 |
| File type prior | 40 | 0/2 | 0.500 | 75 | 0/2 | 0.500 |

**Without the queries written with the file in view.** 15 of the 109 queries break the collection rule (Section 2): 9 of the 10 time and place queries and 6 of the 12 exact-name queries. On the other 94:

| Stage | First | Top five |
| :--- | ---: | ---: |
| `b1` Spotlight, cleaned query | 13 | 21 |
| `b3` BM25F on full text and OCR | 19 | 35 |
| `s4-rrf` | 19 | 39 |
| `s4-calibrated` | 30 | 62 |
| **`s5-priors`** | **33** | **63** |
| `s7-hybrid-4b` | 32 | 63 |

`S5` then has a Recall@1 of 0.35 [0.26, 0.45]. It still beats Spotlight (26 won, 6 lost, p < 0.001) and full-text search (19 won, 5 lost, p = 0.007).

### 9.3 Which `dev` findings hold

| Finding on `dev` | Public `test` | Real files, `test` |
| :--- | :--- | :--- |
| `S5` beats Spotlight and full-text search | **holds** (p < 0.001) | **holds** (p < 0.001) |
| Dense text carries the system | **holds** (−31 net at rank 1) | **not shown** (−2, p = 0.75), as on `dev` |
| Calibration carries the system | **holds** (−21) | **top five only** (77 to 57, p < 0.001); at rank 1 −10, p = 0.09 |
| Photos matter more on real files | −6 (p = 0.03) | **holds** (−20, p < 0.001) |
| Rank fusion is worse than full-text search on real files | — | **does not hold** (22 against 21) |
| The reranker brings no gain | **holds** (0 to −2) | **holds** (0 to +2, p ≥ 0.6) |
| The time prior brings no gain | **holds** (0) | **holds** (1 query) |
| The 4B model brings no gain on real files | +3, p = 0.38 | **holds** (42 against 42) |
| Coverage helps on real files | −3 without it, p = 0.25 | **open** (−9 without it, p = 0.01; see below) |
| A prior on the modification date hurts | **does not show** (no query changed) | not at rank 1; top five 73 to 69, p = 0.13 |

- **Calibrated against rank fusion.** With the same three channels, calibration puts 68 instead of 48 public targets first (22 won, 2 lost, p < 0.001). On real files it is 32 instead of 22 (16 won, 6 lost, p = 0.053), and 73 instead of 45 in the top five (35 won, 7 lost, p < 0.001). The step at rank 1 on real files is smaller than on `dev`, where it was 16 to 38.
- **The coverage result rests on queries that break the rule.** 7 of the 9 net queries it wins were written with the file in view. On the other 94 it wins 3 and loses 1 (p = 0.63). The same is true for the step from `s4-calibrated` to `S5`: 32 to 42 on all queries, 30 to 33 without them.
- **The reranker came closest in one variant.** On the top 10, only if unsure, it puts 81 instead of 77 real targets in the top five (4 won, 0 lost, p = 0.13) at a p95 of 520 ms. That is not proven and over the latency budget.
- **After a Bonferroni correction** for ten components (threshold 0.005), dense text and calibration remain significant at rank 1 on the public set, and photos on real files.
- **`dev` was not much too optimistic.** Real files: 42 of 100 on `dev`, 42 of 109 on `test`. The public set even rose from 0.733 to 0.822, within the wide `dev` interval.

## 10. Reproduce

```bash
make eval-public
```

builds the binary, downloads the pinned models, generates the corpus and writes the tables of Section 4. It was checked from a fresh clone on macOS with models that were already on disk. `S1`, `S6` and `S7` need models the product does not use (5.6 GB, `./target/release/lailaps setup --ceiling`) and are skipped without them.

## 11. Sources

All paths are relative to `eval/public/reports/`.

| Numbers | File |
| :--- | :--- |
| Quality, p95 and footprint in 4.1, 4.2, 4.4, 5.1, 5.2, 7 | `dev_ablation_table.md` and `dev_<stage>.json` |
| Leave-one-out, 4.3 | `dev_loo_table.md` |
| Everything public in 9 | `test_ablation_table.md`, `test_loo_table.md` and `test_<stage>.json` |
| The run of 23 December in 5.3, 6, 7; the shipped calibration, 5.1 | `rehearsal-dev/` |
| Exact against approximate photo search, 5.3 | `screenshots_hnsw_vs_exact.json` (test `hnsw_vs_exact_photo_search`) |
| Photo gallery before and after, 5.3 | `screenshots_before-fel237.json`, `screenshots_s6-routed-k5.json`; `S5` alone: `screenshots_s5-priors.json` |
| Effect of the caption prefix, 5.4 | `dev_s5-priors_at-9322430.json`; before: `git show 9e831f6:eval/public/reports/dev_s5-priors.json` |
| First reranker version (`exact_nav` 0.2), 7 | `git show 6afd4e9:eval/public/reports/dev_s6-rerank-k20.json` |
| Earlier p95 values of `S5`, 8 | `git log -p -- eval/public/reports/dev_s5-priors.json` |
| Model sizes | `crates/lailaps-core/src/artifacts.rs` |

The personal numbers in 4.4, 4.5, 5.1, 5.5, 7, 8 and 9 come from reports that stay on the author's device, because they belong to private files. The public and screenshot numbers in 5.5 and in the table of dropped ideas in 7 were measured in the same sessions and are not in the repository yet.

Without a report file: the failed BM25 change in 5.4 (never committed), in 5.3 the times for an exact scan and the side test with text vectors, the load test with 50,000 files in 8, the observations on the author's own photo library in 5.4, and the inspection in Section 6.
