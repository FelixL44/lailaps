# Evaluation Report — Stage `S6-routed-k10` (`public` · split `test`)

## 1. Retrieval Quality (Overall & Mandatory Slices)

| Slice | Queries | Recall@1 | Recall@5 | Recall@20 | MRR@10 | NDCG@5 | NDCG@10 |
| :--- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| **OVERALL** | 90 | 0.811 | 0.967 | 0.978 | 0.869 | 0.888 | 0.893 |
| **cross_lingual** | 15 | 0.733 | 0.933 | 0.933 | 0.822 | 0.851 | 0.851 |
| **opaque_name** | 51 | 0.745 | 0.961 | 0.980 | 0.822 | 0.850 | 0.859 |
| **scans_and_doc_photos** | 15 | 0.933 | 0.933 | 0.933 | 0.933 | 0.933 | 0.933 |
| **photos_visual** | 22 | 0.455 | 0.955 | 1.000 | 0.633 | 0.698 | 0.719 |
| **temporal_and_geo** | 15 | 1.000 | 1.000 | 1.000 | 1.000 | 0.985 | 0.985 |
| **exact_nav** | 15 | 1.000 | 1.000 | 1.000 | 1.000 | 1.000 | 1.000 |
| **scoped** | 0 | 0.000 | 0.000 | 0.000 | 0.000 | 0.000 | 0.000 |

## 2. Query Latency & System Cost

| Metric | Value | Target Budget |
| :--- | ---: | :--- |
| Warm `p50` latency | 41.86 ms | — |
| Warm `p95` latency | 592.28 ms | `< 120.00 ms` |
| Warm `p99` latency | 619.92 ms | — |
| Cold-Wake latency (1st query) | 575.26 ms | — |
| `phys_footprint` / Working Set RAM | 1447.58 MiB | `<= 1331.20 MiB` (1.3 GB) |
| Resident incl. mmap'd model weights | 2144.89 MiB | — |
| Corpus files | 3000 | — |
| Index size on disk | 7.09 MiB | — |
| Index cost per file | 2.42 KiB/file | — |
| Peak indexing RAM | 473.58 MiB | — |
| Indexing throughput (all files) | 1518 files/min | — |
| Photo EXIF throughput | 1353 photos/min | — |
