# Evaluation Report — Stage `S6-rerank-k5` (`public` · split `dev`)

## 1. Retrieval Quality (Overall & Mandatory Slices)

| Slice | Queries | Recall@1 | Recall@5 | Recall@20 | MRR@10 | NDCG@5 | NDCG@10 |
| :--- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| **OVERALL** | 30 | 0.767 | 1.000 | 1.000 | 0.858 | 0.888 | 0.888 |
| **cross_lingual** | 5 | 0.800 | 1.000 | 1.000 | 0.867 | 0.906 | 0.906 |
| **opaque_name** | 18 | 0.667 | 1.000 | 1.000 | 0.801 | 0.843 | 0.843 |
| **scans_and_doc_photos** | 5 | 0.800 | 1.000 | 1.000 | 0.900 | 0.926 | 0.926 |
| **photos_visual** | 8 | 0.500 | 1.000 | 1.000 | 0.677 | 0.740 | 0.740 |
| **temporal_and_geo** | 5 | 1.000 | 1.000 | 1.000 | 1.000 | 0.917 | 0.917 |
| **exact_nav** | 5 | 1.000 | 1.000 | 1.000 | 1.000 | 1.000 | 1.000 |
| **scoped** | 0 | 0.000 | 0.000 | 0.000 | 0.000 | 0.000 | 0.000 |

## 2. Query Latency & System Cost

| Metric | Value | Target Budget |
| :--- | ---: | :--- |
| Warm `p50` latency | 291.92 ms | — |
| Warm `p95` latency | 326.95 ms | `< 120.00 ms` |
| Warm `p99` latency | 327.32 ms | — |
| Cold-Wake latency (1st query) | 284.79 ms | — |
| `phys_footprint` / Working Set RAM | 1436.74 MiB | `<= 1331.20 MiB` (1.3 GB) |
| Resident incl. mmap'd model weights | 2155.77 MiB | — |
| Corpus files | 3000 | — |
| Index size on disk | 7.09 MiB | — |
| Index cost per file | 2.42 KiB/file | — |
| Peak indexing RAM | 478.42 MiB | — |
| Indexing throughput (all files) | 1511 files/min | — |
| Photo EXIF throughput | 1364 photos/min | — |
