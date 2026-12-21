# Baseline & Ablation Comparison (`public` · split `dev` · 3000 files)

## 1. Overall Quality, Latency & Footprint

| Stage | R@1 | R@5 | R@20 | MRR@10 | NDCG@5 | Warm p50 | Warm p95 | RAM (MiB) | Index (MiB) |
| :--- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| `B3-fulltext-bm25f` | **0.367** | 0.400 | 0.433 | 0.383 | 0.376 | 0.40 ms | 0.69 ms | 159.1 | 1.20 |
| `S1-dense-bge-m3` | **0.467** | 0.533 | 0.533 | 0.492 | 0.497 | 23.57 ms | 43.75 ms | 365.4 | 4.52 |
| `S2-dense-qwen3-1024d` | **0.467** | 0.533 | 0.533 | 0.490 | 0.501 | 45.42 ms | 47.23 ms | 476.7 | 4.52 |
| `S2-dense-qwen3-512d` | **0.433** | 0.533 | 0.533 | 0.483 | 0.496 | 29.82 ms | 38.56 ms | 482.0 | 2.41 |
| `S3-qwen3-1vec-per-doc` | **0.500** | 0.567 | 0.567 | 0.528 | 0.538 | 27.74 ms | 29.94 ms | 522.3 | 4.52 |
| `S3-qwen3-split-context` | **0.500** | 0.567 | 0.567 | 0.528 | 0.538 | 26.71 ms | 29.45 ms | 524.6 | 4.52 |

## 2. Recall@1 Breakdown by Mandatory Slice

| Stage | `cross_lingual` | `opaque_name` | `scans_and_doc_photos` | `photos_visual` | `temporal_and_geo` | `exact_nav` |
| :--- | ---: | ---: | ---: | ---: | ---: | ---: |
| `B3-fulltext-bm25f` | 0.000 | 0.278 | 0.600 | 0.250 | 0.600 | 1.000 |
| `S1-dense-bge-m3` | 0.800 | 0.333 | 0.400 | 0.000 | 0.400 | 0.400 |
| `S2-dense-qwen3-1024d` | 0.600 | 0.333 | 0.600 | 0.000 | 0.400 | 0.600 |
| `S2-dense-qwen3-512d` | 0.600 | 0.389 | 0.600 | 0.000 | 0.200 | 0.400 |
| `S3-qwen3-1vec-per-doc` | 1.000 | 0.333 | 0.600 | 0.000 | 0.400 | 0.400 |
| `S3-qwen3-split-context` | 1.000 | 0.333 | 0.600 | 0.000 | 0.400 | 0.400 |
