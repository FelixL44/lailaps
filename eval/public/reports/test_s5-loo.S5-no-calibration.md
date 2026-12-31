# Evaluation Report — Stage `S5-no-calibration` (`public` · split `test`)

## 1. Retrieval Quality (Overall & Mandatory Slices)

| Slice | Queries | Recall@1 | Recall@5 | Recall@20 | MRR@10 | NDCG@5 | NDCG@10 |
| :--- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| **OVERALL** | 90 | 0.589 | 0.778 | 0.800 | 0.673 | 0.695 | 0.699 |
| **cross_lingual** | 15 | 0.533 | 0.933 | 0.933 | 0.722 | 0.777 | 0.777 |
| **opaque_name** | 51 | 0.529 | 0.686 | 0.686 | 0.598 | 0.617 | 0.617 |
| **scans_and_doc_photos** | 15 | 0.600 | 0.933 | 0.933 | 0.733 | 0.784 | 0.784 |
| **photos_visual** | 22 | 0.364 | 0.364 | 0.364 | 0.364 | 0.356 | 0.356 |
| **temporal_and_geo** | 15 | 0.733 | 0.867 | 0.933 | 0.789 | 0.786 | 0.786 |
| **exact_nav** | 15 | 0.933 | 0.933 | 1.000 | 0.941 | 0.933 | 0.953 |
| **scoped** | 0 | 0.000 | 0.000 | 0.000 | 0.000 | 0.000 | 0.000 |

## 2. Query Latency & System Cost

| Metric | Value | Target Budget |
| :--- | ---: | :--- |
| Warm `p50` latency | 36.14 ms | — |
| Warm `p95` latency | 40.19 ms | `< 120.00 ms` |
| Warm `p99` latency | 40.31 ms | — |
| Cold-Wake latency (1st query) | 36.45 ms | — |
| `phys_footprint` / Working Set RAM | 1052.63 MiB | `<= 1331.20 MiB` (1.3 GB) |
| Resident incl. mmap'd model weights | 2072.06 MiB | — |
| Corpus files | 3000 | — |
| Index size on disk | 7.09 MiB | — |
| Index cost per file | 2.42 KiB/file | — |
| Peak indexing RAM | 468.94 MiB | — |
| Indexing throughput (all files) | 1509 files/min | — |
| Photo EXIF throughput | 1348 photos/min | — |
