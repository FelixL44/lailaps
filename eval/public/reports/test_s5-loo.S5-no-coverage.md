# Evaluation Report — Stage `S5-no-coverage` (`public` · split `test`)

## 1. Retrieval Quality (Overall & Mandatory Slices)

| Slice | Queries | Recall@1 | Recall@5 | Recall@20 | MRR@10 | NDCG@5 | NDCG@10 |
| :--- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| **OVERALL** | 90 | 0.789 | 0.956 | 0.967 | 0.853 | 0.876 | 0.880 |
| **cross_lingual** | 15 | 0.867 | 0.933 | 0.933 | 0.889 | 0.900 | 0.900 |
| **opaque_name** | 51 | 0.667 | 0.941 | 0.961 | 0.773 | 0.813 | 0.820 |
| **scans_and_doc_photos** | 15 | 0.867 | 0.933 | 0.933 | 0.900 | 0.909 | 0.909 |
| **photos_visual** | 22 | 0.364 | 0.909 | 0.955 | 0.576 | 0.655 | 0.671 |
| **temporal_and_geo** | 15 | 0.867 | 0.933 | 0.933 | 0.900 | 0.895 | 0.895 |
| **exact_nav** | 15 | 1.000 | 1.000 | 1.000 | 1.000 | 1.000 | 1.000 |
| **scoped** | 0 | 0.000 | 0.000 | 0.000 | 0.000 | 0.000 | 0.000 |

## 2. Query Latency & System Cost

| Metric | Value | Target Budget |
| :--- | ---: | :--- |
| Warm `p50` latency | 36.49 ms | — |
| Warm `p95` latency | 39.05 ms | `< 120.00 ms` |
| Warm `p99` latency | 40.15 ms | — |
| Cold-Wake latency (1st query) | 36.45 ms | — |
| `phys_footprint` / Working Set RAM | 1052.69 MiB | `<= 1331.20 MiB` (1.3 GB) |
| Resident incl. mmap'd model weights | 2072.14 MiB | — |
| Corpus files | 3000 | — |
| Index size on disk | 7.09 MiB | — |
| Index cost per file | 2.42 KiB/file | — |
| Peak indexing RAM | 468.94 MiB | — |
| Indexing throughput (all files) | 1509 files/min | — |
| Photo EXIF throughput | 1348 photos/min | — |
