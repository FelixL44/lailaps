# Evaluation Report — Stage `S4-hybrid-rrf` (`public` · split `dev`)

## 1. Retrieval Quality (Overall & Mandatory Slices)

| Slice | Queries | Recall@1 | Recall@5 | Recall@20 | MRR@10 | NDCG@5 | NDCG@10 |
| :--- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| **OVERALL** | 30 | 0.367 | 0.867 | 0.967 | 0.551 | 0.595 | 0.639 |
| **cross_lingual** | 5 | 0.000 | 1.000 | 1.000 | 0.313 | 0.467 | 0.485 |
| **opaque_name** | 18 | 0.389 | 0.778 | 0.944 | 0.526 | 0.535 | 0.603 |
| **scans_and_doc_photos** | 5 | 0.800 | 0.800 | 0.800 | 0.800 | 0.800 | 0.800 |
| **photos_visual** | 8 | 0.375 | 0.750 | 1.000 | 0.546 | 0.496 | 0.606 |
| **temporal_and_geo** | 5 | 0.600 | 1.000 | 1.000 | 0.800 | 0.783 | 0.783 |
| **exact_nav** | 5 | 0.600 | 1.000 | 1.000 | 0.800 | 0.852 | 0.852 |

## 2. Query Latency & System Cost

| Metric | Value | Target Budget |
| :--- | ---: | :--- |
| Warm `p50` latency | 50.68 ms | — |
| Warm `p95` latency | 52.51 ms | `< 120.00 ms` |
| Warm `p99` latency | 71.46 ms | — |
| Cold-Wake latency (1st query) | 166.89 ms | — |
| `phys_footprint` / Working Set RAM | 1277.50 MiB | `<= 1331.20 MiB` (1.3 GB) |
| Corpus files | 3000 | — |
| Index size on disk | 7.09 MiB | — |
| Index cost per file | 2.42 KiB/file | — |
| Peak indexing RAM | 1277.19 MiB | — |
| Indexing throughput (all files) | 1528 files/min | — |
| Photo EXIF throughput | 1361 photos/min | — |
