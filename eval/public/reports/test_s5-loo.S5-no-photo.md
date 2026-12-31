# Evaluation Report — Stage `S5-no-photo` (`public` · split `test`)

## 1. Retrieval Quality (Overall & Mandatory Slices)

| Slice | Queries | Recall@1 | Recall@5 | Recall@20 | MRR@10 | NDCG@5 | NDCG@10 |
| :--- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| **OVERALL** | 90 | 0.756 | 0.800 | 0.800 | 0.776 | 0.780 | 0.780 |
| **cross_lingual** | 15 | 0.867 | 0.933 | 0.933 | 0.889 | 0.900 | 0.900 |
| **opaque_name** | 51 | 0.608 | 0.667 | 0.667 | 0.637 | 0.644 | 0.644 |
| **scans_and_doc_photos** | 15 | 0.867 | 1.000 | 1.000 | 0.933 | 0.951 | 0.951 |
| **photos_visual** | 22 | 0.227 | 0.227 | 0.227 | 0.227 | 0.226 | 0.226 |
| **temporal_and_geo** | 15 | 0.867 | 0.867 | 0.867 | 0.867 | 0.853 | 0.853 |
| **exact_nav** | 15 | 1.000 | 1.000 | 1.000 | 1.000 | 1.000 | 1.000 |
| **scoped** | 0 | 0.000 | 0.000 | 0.000 | 0.000 | 0.000 | 0.000 |

## 2. Query Latency & System Cost

| Metric | Value | Target Budget |
| :--- | ---: | :--- |
| Warm `p50` latency | 31.29 ms | — |
| Warm `p95` latency | 37.39 ms | `< 120.00 ms` |
| Warm `p99` latency | 39.97 ms | — |
| Cold-Wake latency (1st query) | 53.54 ms | — |
| `phys_footprint` / Working Set RAM | 1052.66 MiB | `<= 1331.20 MiB` (1.3 GB) |
| Resident incl. mmap'd model weights | 2072.08 MiB | — |
| Corpus files | 3000 | — |
| Index size on disk | 7.09 MiB | — |
| Index cost per file | 2.42 KiB/file | — |
| Peak indexing RAM | 468.94 MiB | — |
| Indexing throughput (all files) | 1509 files/min | — |
| Photo EXIF throughput | 1348 photos/min | — |
