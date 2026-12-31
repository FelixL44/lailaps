# Evaluation Report — Stage `S5-no-file-type-prior` (`public` · split `test`)

## 1. Retrieval Quality (Overall & Mandatory Slices)

| Slice | Queries | Recall@1 | Recall@5 | Recall@20 | MRR@10 | NDCG@5 | NDCG@10 |
| :--- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| **OVERALL** | 90 | 0.822 | 0.978 | 0.978 | 0.876 | 0.900 | 0.900 |
| **cross_lingual** | 15 | 0.867 | 0.933 | 0.933 | 0.889 | 0.900 | 0.900 |
| **opaque_name** | 51 | 0.725 | 0.980 | 0.980 | 0.814 | 0.856 | 0.856 |
| **scans_and_doc_photos** | 15 | 0.867 | 0.933 | 0.933 | 0.900 | 0.909 | 0.909 |
| **photos_visual** | 22 | 0.500 | 1.000 | 1.000 | 0.668 | 0.752 | 0.752 |
| **temporal_and_geo** | 15 | 1.000 | 1.000 | 1.000 | 1.000 | 0.986 | 0.986 |
| **exact_nav** | 15 | 1.000 | 1.000 | 1.000 | 1.000 | 1.000 | 1.000 |
| **scoped** | 0 | 0.000 | 0.000 | 0.000 | 0.000 | 0.000 | 0.000 |

## 2. Query Latency & System Cost

| Metric | Value | Target Budget |
| :--- | ---: | :--- |
| Warm `p50` latency | 36.50 ms | — |
| Warm `p95` latency | 39.96 ms | `< 120.00 ms` |
| Warm `p99` latency | 42.65 ms | — |
| Cold-Wake latency (1st query) | 36.96 ms | — |
| `phys_footprint` / Working Set RAM | 1052.69 MiB | `<= 1331.20 MiB` (1.3 GB) |
| Resident incl. mmap'd model weights | 2072.14 MiB | — |
| Corpus files | 3000 | — |
| Index size on disk | 7.09 MiB | — |
| Index cost per file | 2.42 KiB/file | — |
| Peak indexing RAM | 468.94 MiB | — |
| Indexing throughput (all files) | 1509 files/min | — |
| Photo EXIF throughput | 1348 photos/min | — |
