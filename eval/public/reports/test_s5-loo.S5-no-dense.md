# Evaluation Report — Stage `S5-no-dense` (`public` · split `test`)

## 1. Retrieval Quality (Overall & Mandatory Slices)

| Slice | Queries | Recall@1 | Recall@5 | Recall@20 | MRR@10 | NDCG@5 | NDCG@10 |
| :--- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| **OVERALL** | 90 | 0.478 | 0.622 | 0.622 | 0.527 | 0.549 | 0.549 |
| **cross_lingual** | 15 | 0.000 | 0.000 | 0.000 | 0.000 | 0.000 | 0.000 |
| **opaque_name** | 51 | 0.471 | 0.725 | 0.725 | 0.557 | 0.599 | 0.599 |
| **scans_and_doc_photos** | 15 | 0.600 | 0.733 | 0.733 | 0.647 | 0.668 | 0.668 |
| **photos_visual** | 22 | 0.500 | 1.000 | 1.000 | 0.668 | 0.752 | 0.752 |
| **temporal_and_geo** | 15 | 0.733 | 0.733 | 0.733 | 0.733 | 0.719 | 0.719 |
| **exact_nav** | 15 | 0.933 | 0.933 | 0.933 | 0.933 | 0.933 | 0.933 |
| **scoped** | 0 | 0.000 | 0.000 | 0.000 | 0.000 | 0.000 | 0.000 |

## 2. Query Latency & System Cost

| Metric | Value | Target Budget |
| :--- | ---: | :--- |
| Warm `p50` latency | 35.83 ms | — |
| Warm `p95` latency | 37.99 ms | `< 120.00 ms` |
| Warm `p99` latency | 39.15 ms | — |
| Cold-Wake latency (1st query) | 34.99 ms | — |
| `phys_footprint` / Working Set RAM | 1020.66 MiB | `<= 1331.20 MiB` (1.3 GB) |
| Resident incl. mmap'd model weights | 2072.06 MiB | — |
| Corpus files | 3000 | — |
| Index size on disk | 7.09 MiB | — |
| Index cost per file | 2.42 KiB/file | — |
| Peak indexing RAM | 468.94 MiB | — |
| Indexing throughput (all files) | 1509 files/min | — |
| Photo EXIF throughput | 1348 photos/min | — |
