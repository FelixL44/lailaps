# Evaluation Report — Stage `S6-routed-k5` (`public` · split `test`)

## 1. Retrieval Quality (Overall & Mandatory Slices)

| Slice | Queries | Recall@1 | Recall@5 | Recall@20 | MRR@10 | NDCG@5 | NDCG@10 |
| :--- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| **OVERALL** | 90 | 0.822 | 0.978 | 0.978 | 0.876 | 0.898 | 0.898 |
| **cross_lingual** | 15 | 0.800 | 0.933 | 0.933 | 0.856 | 0.875 | 0.875 |
| **opaque_name** | 51 | 0.745 | 0.980 | 0.980 | 0.824 | 0.861 | 0.861 |
| **scans_and_doc_photos** | 15 | 0.933 | 0.933 | 0.933 | 0.933 | 0.933 | 0.933 |
| **photos_visual** | 22 | 0.455 | 1.000 | 1.000 | 0.636 | 0.722 | 0.722 |
| **temporal_and_geo** | 15 | 1.000 | 1.000 | 1.000 | 1.000 | 0.985 | 0.985 |
| **exact_nav** | 15 | 1.000 | 1.000 | 1.000 | 1.000 | 1.000 | 1.000 |
| **scoped** | 0 | 0.000 | 0.000 | 0.000 | 0.000 | 0.000 | 0.000 |

## 2. Query Latency & System Cost

| Metric | Value | Target Budget |
| :--- | ---: | :--- |
| Warm `p50` latency | 38.71 ms | — |
| Warm `p95` latency | 319.67 ms | `< 120.00 ms` |
| Warm `p99` latency | 327.34 ms | — |
| Cold-Wake latency (1st query) | 296.84 ms | — |
| `phys_footprint` / Working Set RAM | 1429.89 MiB | `<= 1331.20 MiB` (1.3 GB) |
| Resident incl. mmap'd model weights | 2165.50 MiB | — |
| Corpus files | 3000 | — |
| Index size on disk | 7.09 MiB | — |
| Index cost per file | 2.42 KiB/file | — |
| Peak indexing RAM | 474.75 MiB | — |
| Indexing throughput (all files) | 1517 files/min | — |
| Photo EXIF throughput | 1374 photos/min | — |
