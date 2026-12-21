# Evaluation Report — Stage `S3-qwen3-split-context` (`public` · split `dev`)

## 1. Retrieval Quality (Overall & Mandatory Slices)

| Slice | Queries | Recall@1 | Recall@5 | Recall@20 | MRR@10 | NDCG@5 | NDCG@10 |
| :--- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| **OVERALL** | 30 | 0.500 | 0.567 | 0.567 | 0.528 | 0.538 | 0.538 |
| **cross_lingual** | 5 | 1.000 | 1.000 | 1.000 | 1.000 | 1.000 | 1.000 |
| **opaque_name** | 18 | 0.333 | 0.389 | 0.389 | 0.352 | 0.361 | 0.361 |
| **scans_and_doc_photos** | 5 | 0.600 | 0.800 | 0.800 | 0.667 | 0.700 | 0.700 |
| **photos_visual** | 8 | 0.000 | 0.000 | 0.000 | 0.000 | 0.000 | 0.000 |
| **temporal_and_geo** | 5 | 0.400 | 0.400 | 0.400 | 0.400 | 0.400 | 0.400 |
| **exact_nav** | 5 | 0.400 | 0.600 | 0.600 | 0.500 | 0.526 | 0.526 |

## 2. Query Latency & System Cost

| Metric | Value | Target Budget |
| :--- | ---: | :--- |
| Warm `p50` latency | 26.71 ms | — |
| Warm `p95` latency | 29.45 ms | `< 120.00 ms` |
| Warm `p99` latency | 29.84 ms | — |
| Cold-Wake latency (1st query) | 28.75 ms | — |
| `phys_footprint` / Working Set RAM | 524.60 MiB | `<= 1331.20 MiB` (1.3 GB) |
| Corpus files | 3000 | — |
| Index size on disk | 4.52 MiB | — |
| Index cost per file | 2.14 KiB/file | — |
| Peak indexing RAM | 524.55 MiB | — |
| Indexing throughput (all files) | 1059 files/min | — |
