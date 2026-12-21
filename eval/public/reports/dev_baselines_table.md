# Baseline & Ablation Comparison (`public` · split `dev` · 3000 files)

## 1. Overall Quality, Latency & Footprint

| Stage | R@1 | R@5 | R@20 | MRR@10 | NDCG@5 | Warm p50 | Warm p95 | RAM (MiB) | Index (MiB) |
| :--- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| `B0-os-raw` | **0.167** | 0.167 | 0.167 | 0.167 | 0.167 | 119.24 ms | 366.74 ms | 6.8 | — |
| `B1-os-fair` | **0.200** | 0.200 | 0.200 | 0.200 | 0.200 | 801.82 ms | 1140.68 ms | 7.3 | — |
| `B2-metadata-bm25` | **0.133** | 0.167 | 0.167 | 0.150 | 0.154 | 0.16 ms | 0.25 ms | 28.4 | 0.64 |
| `B3-fulltext-bm25f` | **0.367** | 0.400 | 0.433 | 0.383 | 0.376 | 0.40 ms | 0.69 ms | 159.1 | 1.20 |
| `oracle-ceiling` | **1.000** | 1.000 | 1.000 | 1.000 | 1.000 | 0.00 ms | 0.00 ms | 6.8 | — |

## 2. Recall@1 Breakdown by Mandatory Slice

| Stage | `cross_lingual` | `opaque_name` | `scans_and_doc_photos` | `photos_visual` | `temporal_and_geo` | `exact_nav` |
| :--- | ---: | ---: | ---: | ---: | ---: | ---: |
| `B0-os-raw` | 0.000 | 0.000 | 0.000 | 0.000 | 0.000 | 1.000 |
| `B1-os-fair` | 0.000 | 0.056 | 0.000 | 0.000 | 0.000 | 1.000 |
| `B2-metadata-bm25` | 0.000 | 0.000 | 0.000 | 0.000 | 0.000 | 0.800 |
| `B3-fulltext-bm25f` | 0.000 | 0.278 | 0.600 | 0.250 | 0.600 | 1.000 |
| `oracle-ceiling` | 1.000 | 1.000 | 1.000 | 1.000 | 1.000 | 1.000 |
