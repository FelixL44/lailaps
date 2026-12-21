# Baseline & Ablation Comparison (`public` · split `dev` · 3000 files)

## 1. Overall Quality, Latency & Footprint

| Stage | R@1 | R@5 | R@20 | MRR@10 | NDCG@5 | Warm p50 | Warm p95 | RAM (MiB) | Index (MiB) |
| :--- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| `B3-fulltext-bm25f` | **0.367** | 0.400 | 0.433 | 0.383 | 0.376 | 0.40 ms | 0.69 ms | 159.1 | 1.20 |
| `S3-qwen3-split-context` | **0.500** | 0.567 | 0.567 | 0.528 | 0.538 | 26.71 ms | 29.45 ms | 524.6 | 4.52 |
| `S4-hybrid-rrf` | **0.367** | 0.867 | 0.967 | 0.551 | 0.595 | 50.68 ms | 52.51 ms | 1277.5 | 7.09 |
| `S4-hybrid-calibrated` | **0.700** | 0.933 | 0.967 | 0.795 | 0.816 | 50.33 ms | 50.77 ms | 1301.1 | 7.08 |
| `S5-priors-mtime` | **0.667** | 0.933 | 0.967 | 0.770 | 0.800 | 50.55 ms | 52.21 ms | 1118.8 | 7.09 |
| `S5-priors-event-geo` | **0.700** | 0.933 | 0.967 | 0.795 | 0.816 | 50.30 ms | 50.99 ms | 1255.8 | 7.09 |

## 2. Recall@1 Breakdown by Mandatory Slice

| Stage | `cross_lingual` | `opaque_name` | `scans_and_doc_photos` | `photos_visual` | `temporal_and_geo` | `exact_nav` |
| :--- | ---: | ---: | ---: | ---: | ---: | ---: |
| `B3-fulltext-bm25f` | 0.000 | 0.278 | 0.600 | 0.250 | 0.600 | 1.000 |
| `S3-qwen3-split-context` | 1.000 | 0.333 | 0.600 | 0.000 | 0.400 | 0.400 |
| `S4-hybrid-rrf` | 0.000 | 0.389 | 0.800 | 0.375 | 0.600 | 0.600 |
| `S4-hybrid-calibrated` | 0.800 | 0.556 | 0.600 | 0.500 | 1.000 | 1.000 |
| `S5-priors-mtime` | 0.800 | 0.500 | 0.600 | 0.375 | 0.800 | 1.000 |
| `S5-priors-event-geo` | 0.800 | 0.556 | 0.600 | 0.500 | 1.000 | 1.000 |
