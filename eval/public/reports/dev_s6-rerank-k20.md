# Evaluation Report — Stage `S6-rerank-k20` (`public` · split `dev`)

## 1. Retrieval Quality (Overall & Mandatory Slices)

| Slice | Queries | Recall@1 | Recall@5 | Recall@20 | MRR@10 | NDCG@5 | NDCG@10 |
| :--- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| **OVERALL** | 30 | 0.667 | 0.933 | 0.967 | 0.778 | 0.807 | 0.814 |
| **cross_lingual** | 5 | 0.600 | 1.000 | 1.000 | 0.767 | 0.809 | 0.828 |
| **opaque_name** | 18 | 0.556 | 0.889 | 0.944 | 0.694 | 0.731 | 0.737 |
| **scans_and_doc_photos** | 5 | 0.600 | 0.800 | 0.800 | 0.700 | 0.726 | 0.726 |
| **photos_visual** | 8 | 0.375 | 0.875 | 1.000 | 0.562 | 0.613 | 0.625 |
| **temporal_and_geo** | 5 | 1.000 | 1.000 | 1.000 | 1.000 | 0.930 | 0.930 |
| **exact_nav** | 5 | 1.000 | 1.000 | 1.000 | 1.000 | 1.000 | 1.000 |

## 2. Query Latency & System Cost

| Metric | Value | Target Budget |
| :--- | ---: | :--- |
| Warm `p50` latency | 1267.77 ms | — |
| Warm `p95` latency | 1859.40 ms | `< 120.00 ms` |
| Warm `p99` latency | 1864.70 ms | — |
| Cold-Wake latency (1st query) | 1418.07 ms | — |
| `phys_footprint` / Working Set RAM | 1757.75 MiB | `<= 1331.20 MiB` (1.3 GB) |
| Corpus files | 3000 | — |
| Index size on disk | 7.09 MiB | — |
| Index cost per file | 2.42 KiB/file | — |
| Peak indexing RAM | 1381.08 MiB | — |
| Indexing throughput (all files) | 1020 files/min | — |
| Photo EXIF throughput | 880 photos/min | — |
