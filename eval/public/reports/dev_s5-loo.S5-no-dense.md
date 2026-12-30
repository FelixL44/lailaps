# Evaluation Report — Stage `S5-no-dense` (`public` · split `dev`)

## 1. Retrieval Quality (Overall & Mandatory Slices)

| Slice | Queries | Recall@1 | Recall@5 | Recall@20 | MRR@10 | NDCG@5 | NDCG@10 |
| :--- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| **OVERALL** | 30 | 0.367 | 0.600 | 0.633 | 0.456 | 0.478 | 0.489 |
| **cross_lingual** | 5 | 0.000 | 0.000 | 0.000 | 0.000 | 0.000 | 0.000 |
| **opaque_name** | 18 | 0.278 | 0.667 | 0.722 | 0.427 | 0.465 | 0.483 |
| **scans_and_doc_photos** | 5 | 0.200 | 0.600 | 0.800 | 0.305 | 0.355 | 0.418 |
| **photos_visual** | 8 | 0.500 | 1.000 | 1.000 | 0.708 | 0.747 | 0.747 |
| **temporal_and_geo** | 5 | 0.800 | 0.800 | 0.800 | 0.800 | 0.723 | 0.723 |
| **exact_nav** | 5 | 1.000 | 1.000 | 1.000 | 1.000 | 1.000 | 1.000 |
| **scoped** | 0 | 0.000 | 0.000 | 0.000 | 0.000 | 0.000 | 0.000 |

## 2. Query Latency & System Cost

| Metric | Value | Target Budget |
| :--- | ---: | :--- |
| Warm `p50` latency | 34.75 ms | — |
| Warm `p95` latency | 36.96 ms | `< 120.00 ms` |
| Warm `p99` latency | 37.99 ms | — |
| Cold-Wake latency (1st query) | 33.53 ms | — |
| `phys_footprint` / Working Set RAM | 1057.66 MiB | `<= 1331.20 MiB` (1.3 GB) |
| Resident incl. mmap'd model weights | 2013.05 MiB | — |
| Corpus files | 3000 | — |
| Index size on disk | 7.09 MiB | — |
| Index cost per file | 2.42 KiB/file | — |
| Peak indexing RAM | 477.52 MiB | — |
| Indexing throughput (all files) | 1508 files/min | — |
| Photo EXIF throughput | 1355 photos/min | — |
