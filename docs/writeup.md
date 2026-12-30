# Known-item search over one person's files, on one laptop

> **Draft. Every number below comes from a `dev` split**, mostly the public one (30 queries on a synthetic corpus; calibration was fitted on the same 30 queries). The frozen `test` split has not been evaluated. Section 9 is where its numbers go. Section 11 maps every number to a report file.
>
> **The tables in Section 4 are from 23 December 2026.** Exact text search (5.3) and the changes in 5.5 came later. The tables have to be regenerated on the final code.

## Summary

- **Task.** Find the one file or photo a person has in mind, in German, English, Spanish or Portuguese, on a 16 GB laptop, with no network access. The output is a ranked list, not an answer.
- **System.** Three retrieval channels (BM25F over text and OCR, a 0.6B text embedding model, SigLIP 2 for photos). Each score is turned into a probability, and the probabilities are combined.
- **Result on `dev`.** Recall@1 is 0.733 (22 of 30, 95 % bootstrap interval 0.57 to 0.87), against 0.367 for full-text search with OCR and 0.200 for a stopword-cleaned Spotlight query.
- **What carried it.** Removing the text embeddings costs 9 net queries at rank 1, removing the score calibration costs 8. No other single component changes Recall@1 by more than 2 queries, which 30 queries cannot tell from noise.
- **What did not help.** A 0.6B cross-encoder reranker found no additional query and is switched off in the product. The time prior changed no ranking metric on the public set.
- **Real files are harder.** On 37 `dev` queries over the author's own files, the same system put 13 targets first. Weighting keyword hits by how much of the query they cover raised that to 16 (5.5).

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
| Queries | 120 (30 `dev`, 90 `test`), 20 per slice | 146 (37 `dev`, 109 `test`), 14 to 36 per slice |
| Status | complete, in the repository | collected, split locked; never leaves the device |

**How personal queries are collected without leakage.** There are two protocols, both enforced by a small tool ([`eval/personal_tools.py`](../eval/personal_tools.py)):

- *Memory first.* The query is recorded before the person looks for the file. The file is linked afterwards.
- *Five-second flashcards.* A file is shown for five seconds and hidden. Then the query is written from memory. The first batch drew files with meaningless names (`IMG_…`, `scan…`) first, so it is harder than a random sample.

Of the 146 personal queries, 123 come from flashcards and 2 from everyday use. **The other 21 break the rule:** they were written with the file in view, and they make up 13 of the 14 time and place queries and 8 of the 16 exact-name queries. They are marked in the data. The results for these two slices are therefore probably too good.

More personal `dev` queries are being collected after the split was locked. They go into `dev` only, so `test` stays as it was. Part of them is drawn like the first batch, the rest at random from files without a query, so personal `dev` and `test` are no longer samples of the same kind.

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

All rows ran on one code state from a fresh clone. The p95 column comes from separate development reports, because the machine was busy during the fresh run (Section 8).

| Stage | System | R@1 [95 % CI] | R@5 | MRR@10 | R@1 against `S5` (+/−) | p95 (ms) |
| :--- | :--- | ---: | ---: | ---: | ---: | ---: |
| `b0` | Spotlight, raw query | 0.167 [0.03, 0.30] | 0.167 | 0.167 | 0/17 | 366.7 |
| `b1` | Spotlight, cleaned query | 0.200 [0.07, 0.33] | 0.200 | 0.200 | 1/17 | 1,140.7 |
| `b2` | BM25 on names, folders, EXIF | 0.133 [0.03, 0.27] | 0.167 | 0.150 | 0/18 | 0.2 |
| `b3` | BM25F on full text and OCR | 0.367 [0.20, 0.53] | 0.400 | 0.383 | 1/12 | 0.7 |
| `s1` | dense only: bge-m3 | 0.467 [0.30, 0.63] | 0.533 | 0.492 | 1/9 | 43.7 |
| `s2-1024` | dense only: Qwen3 0.6B, 1024 d | 0.467 [0.30, 0.63] | 0.533 | 0.490 | 1/9 | 47.2 |
| `s2-512` | same, 512 d | 0.433 [0.27, 0.60] | 0.533 | 0.483 | 1/10 | 38.6 |
| `s3-doc-vector` | + content header, one vector per file | 0.500 [0.33, 0.67] | 0.567 | 0.528 | 1/8 | 29.9 |
| `s3-split-context` | + content header, chunks | 0.500 [0.33, 0.67] | 0.567 | 0.528 | 1/8 | 29.5 |
| `s4-rrf` | BM25F + dense + photos, rank fusion | 0.467 [0.30, 0.67] | 0.833 | 0.594 | 1/9 | 52.5 |
| `s4-calibrated` | same, calibrated fusion | 0.700 [0.53, 0.87] | 0.933 | 0.800 | 0/1 | 50.8 |
| `s5-mtime` | + time prior on modification date | 0.667 [0.50, 0.83] | 0.933 | 0.775 | 0/2 | 52.2 |
| **`s5-priors`** | **+ time prior on content date, place prior** | 0.733 [0.57, 0.87] | 0.967 | 0.833 | — | 78.9 |
| `s6-rerank-k5` | + reranker on top 5 | 0.700 [0.53, 0.87] | 0.967 | 0.811 | 0/1 | 517.8 |
| `s6-rerank-k10` | + reranker on top 10 | 0.667 [0.50, 0.83] | 0.933 | 0.789 | 0/2 | 953.1 |
| `s6-rerank-k20` | + reranker on top 20 | 0.667 [0.50, 0.83] | 0.933 | 0.783 | 0/2 | 1,859.4 |
| `s6-routed-k5` | + reranker on top 5, only if unsure | 0.733 [0.57, 0.87] | 0.967 | 0.833 | 0/0 | 226.2 |
| `s6-routed-k10` | + reranker on top 10, only if unsure | 0.733 [0.57, 0.87] | 0.967 | 0.833 | 0/0 | 412.5 |
| `s7-dense-4b` | dense only: Qwen3 4B | 0.600 [0.43, 0.77] | 0.667 | 0.628 | 3/7 | 210.3 |
| `s7-hybrid-4b` | `S5` with the 4B model | 0.800 [0.67, 0.93] | 1.000 | 0.883 | 2/0 | 234.6 |

`+/−` counts queries that only this stage or only `S5` gets right at rank 1. With 30 queries, a stage needs at least 6 one-sided wins before an exact sign test reaches p < 0.05. The gains over all baselines clear that bar (`b3`: 1/12, p = 0.003). The differences among `s4-calibrated`, `s5`, `s6` and `s7-hybrid-4b` do not: they are one or two queries each.

### 4.2 By slice (Recall@1)

| Stage | `cross_lingual` (5) | `opaque_name` (18) | `scans_and_doc_photos` (5) | `photos_visual` (8) | `temporal_and_geo` (5) | `exact_nav` (5) |
| :--- | ---: | ---: | ---: | ---: | ---: | ---: |
| `b1` | 0.00 | 0.06 | 0.00 | 0.00 | 0.00 | 1.00 |
| `b3` | 0.00 | 0.28 | 0.60 | 0.25 | 0.60 | 1.00 |
| `s3-split-context` | 1.00 | 0.33 | 0.60 | 0.00 | 0.40 | 0.40 |
| `s4-rrf` | 0.20 | 0.50 | 0.80 | 0.50 | 0.80 | 0.60 |
| `s4-calibrated` | 0.80 | 0.56 | 0.60 | 0.38 | 0.80 | 1.00 |
| `s5-mtime` | 0.80 | 0.50 | 0.60 | 0.25 | 0.60 | 1.00 |
| `s5-priors` | 0.80 | 0.61 | 0.60 | 0.50 | 1.00 | 1.00 |
| `s6-rerank-k5` | 0.80 | 0.56 | 0.60 | 0.38 | 1.00 | 1.00 |
| `s7-hybrid-4b` | 0.80 | 0.72 | 1.00 | 0.50 | 1.00 | 1.00 |

With five queries in most slices, one query is 0.20. The slices show where a component works at all, not how well. Three things are visible at this resolution:

- BM25F never finds a cross-lingual target at rank 1 (0 of 5). Dense retrieval finds all 5.
- Dense retrieval alone loses 3 of 5 exact file-name queries. It cannot be used without BM25.
- Text channels alone find no purely visual photo. The hits of `B3` in that slice are photos whose place and date are in EXIF.

### 4.3 Leave-one-out

The ladder shows what a component adds in the order in which it was added. Leave-one-out shows what the finished system loses without it. It runs on `S5`, because that is what ships. The index is built once and each component is switched off at query time.

| Without | R@1 | R@5 | MRR@10 | Δ R@1 [95 % CI] | +/− | p |
| :--- | ---: | ---: | ---: | ---: | ---: | ---: |
| *nothing (`S5`)* | 0.733 | 0.967 | 0.833 | — | — | — |
| BM25F | 0.667 | 0.800 | 0.717 | -0.067 [-0.23, +0.10] | 2/4 | 0.688 |
| Dense text | 0.433 | 0.633 | 0.512 | -0.300 [-0.50, -0.10] | 1/10 | 0.012 |
| Photo channel | 0.700 | 0.800 | 0.744 | -0.033 [-0.10, +0.00] | 0/1 | 1.000 |
| Calibration (rank fusion instead) | 0.467 | 0.733 | 0.557 | -0.267 [-0.47, -0.10] | 1/9 | 0.021 |
| Query-type gate | 0.733 | 0.967 | 0.829 | +0.000 [+0.00, +0.00] | 0/0 | 1.000 |
| Time prior | 0.733 | 0.967 | 0.833 | +0.000 [+0.00, +0.00] | 0/0 | 1.000 |
| Place prior | 0.700 | 0.933 | 0.800 | -0.033 [-0.10, +0.00] | 0/1 | 1.000 |

- **Dense text and calibration carry the system.** Their intervals exclude zero and their exact sign tests give p = 0.012 and p = 0.021. After a Bonferroni correction for seven comparisons (threshold 0.007) neither is significant.
- **BM25 matters for exactly what it is there for.** Without it, `exact_nav` falls from 1.0 to 0.4, while `cross_lingual` rises from 0.8 to 1.0. The net loss of two queries hides these two opposite effects.
- **The photo channel shows up at Recall@5** (0.967 to 0.800), not at rank 1. Section 6 explains why photos rarely reach rank 1 on this corpus.
- **The modality gate and the time prior are not justified by this data.** Without the time prior every metric is identical. BM25F already indexes the content date as text, so "2019" matches lexically. The prior should matter for phrases such as "last summer", and the public queries contain none.

### 4.4 Cost

![Recall@1 against p95 latency and memory](pareto_dev.svg)

Quality is from the fresh run, latency and footprint from the development reports. The memory axis adds the size of the memory-mapped model weights to the process footprint. macOS leaves those pages out of `phys_footprint`, which would make a 4B model look free. By this stricter count `S5` is over 1.3 GB; by footprint alone, which is how the budget was defined, it is at 1,292 MiB, just inside.

## 5. Five findings

### 5.1 Calibrating the scores moved Recall@1, swapping small models did not

The three channels produce numbers that cannot be compared. BM25 is unbounded and depends on the query. Cosines are bounded but not on the same scale: with the fitted parameters, a text cosine reaches a probability of 0.5 at 0.58, a photo cosine already at 0.18.

The usual answer is reciprocal rank fusion, which ignores the scores. It is a poor fit here. Dense and photo search *always* return 50 neighbours, so the first of 50 irrelevant photos gets the same weight as an exact file-name match.

Instead, each channel gets a logistic function fitted on `dev` (Platt scaling), `p = σ(a·f(s) + b)`, with `f(s) = ln(1 + s)` for BM25. A query-type gate `g` lowers photo evidence for document queries and the reverse. The combination assumes independent evidence:

```
score(file) = logit(1 − Π (1 − g·p)) + priors
```

Since 5.5 the keyword channel has a third factor, the share of the query that the file covers.

Swapping rank fusion for calibrated fusion moves Recall@1 from 0.467 to 0.700 with the same three channels and the same candidates (Recall@20 is 0.967 in both): 9 queries won, 2 lost, p = 0.065. `exact_nav` rises from 0.6 to 1.0. This step also introduces the gate, but leave-one-out shows that the gate alone changes nothing at rank 1. For comparison, each step among the dense stages that fit the budget (`s1` to `s3`) moved Recall@1 by at most one query.

The fit is small: two parameters per channel, 13 to 21 positive examples each (`dev_s5-priors.calibration.json`). It is also the part that transfers worst, since BM25 scores grow with the corpus. On the personal `dev` set (37 queries) we compared the shipped parameters with a refit on those queries: the refit was no better (16 hits at rank 1 both times, MRR 0.547 shipped and 0.535 refitted). The personal run therefore uses the shipped parameters, the ones every user gets.

### 5.2 The modification date is wrong, and using it hurts

Copy a photo folder to a new computer and every file was "modified" today. A time prior on the modification date then punishes the right files.

On `dev`, adding a time prior on the modification date lowers Recall@1 from 0.700 to 0.667, and `temporal_and_geo` from 0.8 to 0.6. Using the date found in the content or in EXIF, together with the place prior, gives 0.733 and 1.0. The direction is what one would expect, but this is one query per step.

Two caveats. The corpus was *built* with false modification dates: 70 % of the distractor documents carry one bulk-copy date. So this measures how much damage that situation does, not how common it is. And the content date only avoids the damage. Leave-one-out assigns the extra query of `S5` to the place prior; the time prior adds nothing here (4.3).

### 5.3 Approximate search failed, first for photos, then for text

HNSW is the default choice for nearest neighbours. For photos it silently failed. On a small gallery of 460 images, the graph search returned **none** of the true top 5 for 5 of 22 photo queries, and 77 % of the true top 5 overall.

A plausible reason is the modality gap. Image vectors lie close to each other and all text queries lie far away from them. The graph connects images to images; a walk that enters from far outside can stop in the wrong region. We did not test this explanation further.

The fix is to not approximate. A person has thousands of photos, not billions, and an exact scan over 10,000 of them takes about 5 ms. Together with one more change (images full of text got their own places in the channel), MRR on the gallery rose from 0.553 to 0.712 and Recall@20 from 0.741 to 0.972.

For text vectors we first believed HNSW was fine, because all `dev` queries still found their file. It was not. In a side test with 28 short German queries on 2,179 text vectors, the graph search missed the nearest document for 3 of them, for example the only warranty card for the query "Garantie". With a larger search budget (`expansion_search` 1600, most of the index) it found them again. Text search is now exact as well: 18 ms for 50,000 vectors, on `dev` with the same ranking and no higher latency.

The lesson is about testing: nothing crashed and the results looked plausible. Only the comparison with exact search showed it. And a benchmark that stays at 100 % Recall@5 does not prove that every part of the system works.

### 5.4 The benchmark could not see the worst failure

On the author's own photo library, short German photo queries returned chat screenshots. The public benchmark showed nothing, because it contained no chat screenshots.

Two attempts to fix this failed in instructive ways:

- **A prefix that helped in practice and cost recall on `dev`.** `a photo of …` before every query pulled German queries back to photos. On `dev` it lowered Recall@20 from 0.967 to 0.933 and MRR from 0.795 to 0.780, because one target photo fell out of the candidate list. This was first reported without the Recall@20 loss and corrected later. The changes in 5.3 brought both back.
- **A higher BM25 weight that looked neutral and was worse.** Exact word matches counted too little on a larger collection, so BM25 was normalised and raised. `dev` did not move. In real use the results got worse: screenshots that merely *mention* the words rose above the photos. The change was dropped and never committed, so there is no report for it.

The answer was a second small benchmark: 460 images, 36 `dev` queries, where photo queries and screenshot queries pull in opposite directions. A change to the fusion should pass both.

### 5.5 Real queries showed what the synthetic ones hid

On the public set, 22 of 30 targets were first and all 30 in the top five. The same code on 37 personal `dev` queries put 13 first and 23 in the top five. We looked at every miss.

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

Three queries were won at rank 1 and none lost (p = 0.25), so this is a direction, not proof. Without the coverage factor Recall@1 falls back to 13, so nearly all of the gain comes from it. The public set barely shows the problem: there, Recall@1 is the same with and without the factor, and MRR differs by 0.006.

**Typos hurt every channel.** One artificial typo per query lowers the hits at rank 1 from 16 to 14 (personal), 22 to 21 (public) and 16 to 10 (screenshots), because the embedding models read the misspelled word too. With the closest indexed word added next to the typed one, these become 15, 23 and 13. Correctly spelled queries keep their hits at rank 1; one personal target drops out of the top 20. The difficult part is to leave correct words alone. Of 132 correct everyday words, 28 got a wrong addition at first. The check that brought this down to 6 uses the photo model's tokenizer: a misspelled word usually breaks into more pieces than the word that was meant.

**Numbers and codes could hardly be found.** No `dev` query is an invoice or customer number, so neither set showed this. A separate test did: 100 codes that occur in exactly one file, each used as the whole query. The calibration reads a single keyword hit in a text as p ≈ 0, so files that merely looked similar came first. Now a file that holds the typed code gets a keyword probability of at least 0.9. A code has three or more digits, is not a year and occurs in at most 20 files.

| Artificial code queries (100 each) | R@1 before | R@1 after | R@5 before | R@5 after |
| :--- | ---: | ---: | ---: | ---: |
| Code, personal files, one per file | 6 | 73 | 8 | 90 |
| Word and code, personal files | 26 | 98 | 35 | 98 |
| Code, public files | 18 | 99 | 31 | 99 |
| Word and code, public files | 25 | 98 | 42 | 98 |

The codes were drawn from the indexed text, so this tests the ranking and not the text recognition. On all three `dev` sets every query keeps its rank within the top 10. That makes the rule an exception: we otherwise adopt only what improves the personal `dev` queries, and this one cannot, because they contain no codes.

**The components do not matter equally on both sets.** Leave-one-out on the personal queries, before the typo step:

| Without | R@1 | R@5 | MRR@10 |
| :--- | ---: | ---: | ---: |
| *nothing (`S5`)* | 0.432 | 0.676 | 0.547 |
| BM25F | 0.405 | 0.622 | 0.521 |
| Dense text | 0.351 | 0.622 | 0.475 |
| Photo channel | 0.351 | 0.459 | 0.391 |
| Calibration (rank fusion instead) | 0.216 | 0.432 | 0.311 |
| Coverage | 0.351 | 0.676 | 0.495 |
| Versions | 0.405 | 0.676 | 0.533 |
| Query-type gate | 0.432 | 0.676 | 0.535 |
| Time prior | 0.432 | 0.622 | 0.523 |
| Place prior, file type prior | 0.432 | 0.676 | 0.547 |

Calibration is again the largest effect at rank 1 (0 won, 8 lost, p = 0.008). Dense text matters less than on the public set, the photo channel more. The place prior changes nothing here. One likely reason: 8 of the 14 time and place queries in the whole set point to photos without a stored location.

What is left is mostly photos: series of nearly identical pictures, and people described by their looks. A better fusion cannot fix that; it needs a better image model.

## 6. Error taxonomy

This section covers the public set in the state of 23 December. `S5` misses rank 1 for 8 of 30 `dev` queries. All 8 were inspected one by one.

| Cause | Queries | Example |
| :--- | ---: | :--- |
| **Same scene, not judged** | 3 | The top result is another photo of a dog in snow. It belongs to a different query, so it counts as wrong. |
| **Related document wins** | 2 | "Scanned birth certificate … for the passport application" returns the passport scan. |
| **Shared words beat the answer** | 2 | German "Studienbescheinigung" matches two German certificates; the Spanish one from Mexico is third. |
| **False friend across channels** | 1 | "Rotes Auto" (red car) matches the Portuguese "*Auto* de vistoria", an inspection record. |

Seven of the 8 targets are in the top 3. One is lost completely: a query with the compound "Mietkautionsbürgschaftsschein" for a scan titled "Bürgschaftsurkunde für Mietkaution". BM25 does not split compounds, and the embedding model preferred another letter about a deposit. In the current code all 30 targets are in the top five.

The first row is a flaw in the benchmark, not in the search. The generator draws several photos of the same scene for different queries, and the judgements do not know about each other. A query such as "brown dog in deep snow" cannot tell them apart. This puts a ceiling on Recall@1 for photos, and it affects `test` in the same way. The judgements were left as they are, because `test` is frozen; Recall@5 is the more meaningful photo metric here.

## 7. Negative results

**The reranker did not help.** Qwen3-Reranker-0.6B re-scores the top 5, 10 or 20 files, and its calibrated probability replaces the dense evidence. Recall@1 falls from 0.733 to 0.700, 0.667 and 0.667. A router that skips the reranker when the first result leads clearly restores exactly 0.733 and gains nothing. In the development reports p95 rises from 79 ms to 518 ms (top 5) and 226 ms (routed). An earlier version, in which the reranker also replaced BM25 evidence, scored 0.2 on `exact_nav`: a cross-encoder does not reward an exact file name.

There is a plausible reason. The reranker reads text, and half of the remaining errors are photos. It is also a small model reading at most 256 tokens. The public corpus has almost no long documents, where a cross-encoder might do better, so this result does not settle the question for real files.

**The 4B model is better and does not fit.** Replacing the 0.6B embedding model with the 4B version gives the best row in the table: Recall@1 0.800, Recall@5 1.000, and all five scan queries at rank 1. The gain over `S5` is two queries (p = 0.5). The price is certain: 4.0 GiB of weights instead of 0.6, a p95 two to three times that of `S5` (235 against 79 ms in the development reports, 122 against 50 ms in the fresh run), and dense indexing at 166 instead of 1,059 files per minute. If the gain holds on `test`, the text model is the next thing to improve, not the fusion.

**Chunking could not be tested.** One vector per document and overlapping chunks give identical results, because no synthetic document is long enough to be split. The public benchmark says nothing about this choice.

**Matryoshka truncation to 512 dimensions** halves the vector index and loses one query at rank 1 (0.467 to 0.433). That is within noise.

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

- **30 queries.** One query is 0.033. The interval around the main result is 0.30 wide. Most neighbouring rungs of the ladder cannot be separated.
- **`dev` was used for decisions.** Calibration was fitted on the same 30 queries that are reported here, and many choices were made by looking at them. The numbers are optimistic by an unknown amount.
- **The personal set is one person's files.** 37 `dev` queries, one query is 0.027. The changes in 5.5 were chosen by looking at these queries, so their gain is optimistic. Only the personal `test` split can confirm it.
- **Synthetic data.** The photos are drawings and the scans are clean. The same author wrote the documents and the queries, with rules against shared words but no independent check.
- **Scale.** One load test with 50,000 synthetic files (36,000 with text, 14,000 photos), same 30 `dev` queries: p50 37 ms, p95 42 ms, Recall@1 0.733, Recall@5 0.967, 47 minutes to build, 113 MB index. A fresh process that opens an index of this size uses 1,290 MiB after 30 searches, just under the budget (measured with placeholder vectors of the same size). The vocabulary is synthetic, so real text will make the keyword index larger.
- **Latency.** Reports were written on different days and code states. For `S5`, the committed p95 has been 51, 77, 79 and 81 ms. The fresh run gave 50 ms. Differences of this size between stages mean nothing. The p95 of `S6` was partly measured under load. The official run has to happen on an idle machine.
- **Spotlight.** `B0` and `B1` depend on the system's own index. In a fresh clone, `B0` first scored 0.000 because Spotlight had not finished; the runner now waits for it.

## 9. Test results

> **To be filled by the one official run** (`make eval-final`, see [PROTOCOL.md](../eval/PROTOCOL.md)). Nothing in this section may be used to change the system afterwards.

- [ ] Public, `test`, 90 queries: ladder, slices, leave-one-out from `eval/public/reports/test_ablation_table.md` and `test_loo_table.md`
- [ ] Personal, `test`, 109 queries: the same tables, aggregated only
- [ ] Leave-one-out now has ten comparisons instead of the seven in 4.3 (Bonferroni threshold 0.005)
- [ ] Personal results with and without the queries written with the file in view (Section 2)
- [ ] Pareto plot: `python eval/pareto_plot.py eval/public/reports --split test --out-svg docs/pareto_test.svg`
- [ ] Which `dev` findings hold: dense and calibration in leave-one-out, no gain from the reranker, no gain from the time prior, a gain from coverage on real files

## 10. Reproduce

```bash
make eval-public
```

builds the binary, downloads the pinned models, generates the corpus and writes the tables of Section 4. It was checked from a fresh clone on macOS with models that were already on disk. `S1`, `S6` and `S7` need models the product does not use (5.6 GB, `./target/release/lailaps setup --ceiling`) and are skipped without them.

## 11. Sources

All paths are relative to `eval/public/reports/`.

| Numbers | File |
| :--- | :--- |
| Quality in 4.1, 4.2, 5.1, 5.2, 7; p95 where marked as fresh run | `rehearsal-dev/dev_ablation_table.md` and the `dev_*.json` next to it |
| Leave-one-out, 4.3 | `rehearsal-dev/dev_loo_table.md` |
| p95 and footprint in 4.1, 4.4, 7 | `dev_<stage>.json` (development reports) |
| Exact against approximate photo search, 5.3 | `screenshots_hnsw_vs_exact.json` (test `hnsw_vs_exact_photo_search`) |
| Photo gallery before and after, 5.3 | `screenshots_before-fel237.json`, `screenshots_s6-routed-k5.json`; `S5` alone: `screenshots_s5-priors.json` |
| Effect of the caption prefix, 5.4 | `dev_s5-priors_at-9322430.json`; before: `git show 9e831f6:eval/public/reports/dev_s5-priors.json` |
| First reranker version (`exact_nav` 0.2), 7 | `git show 6afd4e9:eval/public/reports/dev_s6-rerank-k20.json` |
| Earlier p95 values of `S5`, 8 | `git log -p -- eval/public/reports/dev_s5-priors.json` |
| Model sizes | `crates/lailaps-core/src/artifacts.rs` |

The personal numbers in 5.1, 5.5 and 7 come from reports that stay on the author's device, because they belong to private files. The public and screenshot numbers in 5.5 and in the table of dropped ideas in 7 were measured in the same sessions and are not in the repository yet.

Without a report file: the failed BM25 change in 5.4 (never committed), in 5.3 the times for an exact scan and the side test with text vectors, the load test with 50,000 files in 8, the observations on the author's own photo library in 5.4, and the inspection in Section 6.
