# Evaluation Report — Stage `S6-rerank-k20` (`public` · split `test`)

## 1. Retrieval Quality (Overall & Mandatory Slices)

| Slice | Queries | Recall@1 | Recall@5 | Recall@20 | MRR@10 | NDCG@5 | NDCG@10 |
| :--- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| **OVERALL** | 90 | 0.800 | 0.956 | 0.978 | 0.860 | 0.877 | 0.883 |
| **cross_lingual** | 15 | 0.733 | 0.933 | 0.933 | 0.811 | 0.842 | 0.842 |
| **opaque_name** | 51 | 0.745 | 0.941 | 0.980 | 0.819 | 0.841 | 0.851 |
| **scans_and_doc_photos** | 15 | 0.867 | 0.933 | 0.933 | 0.900 | 0.909 | 0.909 |
| **photos_visual** | 22 | 0.455 | 0.909 | 1.000 | 0.625 | 0.676 | 0.700 |
| **temporal_and_geo** | 15 | 1.000 | 1.000 | 1.000 | 1.000 | 0.977 | 0.983 |
| **exact_nav** | 15 | 1.000 | 1.000 | 1.000 | 1.000 | 1.000 | 1.000 |
| **scoped** | 0 | 0.000 | 0.000 | 0.000 | 0.000 | 0.000 | 0.000 |

## 2. Query Latency & System Cost

| Metric | Value | Target Budget |
| :--- | ---: | :--- |
| Warm `p50` latency | 819.24 ms | — |
| Warm `p95` latency | 1216.30 ms | `< 120.00 ms` |
| Warm `p99` latency | 1247.82 ms | — |
| Cold-Wake latency (1st query) | 1020.20 ms | — |
| `phys_footprint` / Working Set RAM | 1468.57 MiB | `<= 1331.20 MiB` (1.3 GB) |
| Resident incl. mmap'd model weights | 2187.69 MiB | — |
| Corpus files | 3000 | — |
| Index size on disk | 7.09 MiB | — |
| Index cost per file | 2.42 KiB/file | — |
| Peak indexing RAM | 473.27 MiB | — |
| Indexing throughput (all files) | 1468 files/min | — |
| Photo EXIF throughput | 1343 photos/min | — |
