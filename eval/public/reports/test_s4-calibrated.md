# Evaluation Report — Stage `S4-hybrid-calibrated` (`public` · split `test`)

## 1. Retrieval Quality (Overall & Mandatory Slices)

| Slice | Queries | Recall@1 | Recall@5 | Recall@20 | MRR@10 | NDCG@5 | NDCG@10 |
| :--- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| **OVERALL** | 90 | 0.756 | 0.944 | 0.967 | 0.832 | 0.857 | 0.865 |
| **cross_lingual** | 15 | 0.867 | 0.933 | 0.933 | 0.889 | 0.900 | 0.900 |
| **opaque_name** | 51 | 0.608 | 0.922 | 0.961 | 0.737 | 0.780 | 0.794 |
| **scans_and_doc_photos** | 15 | 0.867 | 0.933 | 0.933 | 0.900 | 0.909 | 0.909 |
| **photos_visual** | 22 | 0.273 | 0.864 | 0.955 | 0.515 | 0.596 | 0.628 |
| **temporal_and_geo** | 15 | 0.733 | 0.867 | 0.933 | 0.811 | 0.808 | 0.831 |
| **exact_nav** | 15 | 1.000 | 1.000 | 1.000 | 1.000 | 1.000 | 1.000 |
| **scoped** | 0 | 0.000 | 0.000 | 0.000 | 0.000 | 0.000 | 0.000 |

## 2. Query Latency & System Cost

| Metric | Value | Target Budget |
| :--- | ---: | :--- |
| Warm `p50` latency | 31.89 ms | — |
| Warm `p95` latency | 33.20 ms | `< 120.00 ms` |
| Warm `p99` latency | 33.79 ms | — |
| Cold-Wake latency (1st query) | 32.15 ms | — |
| `phys_footprint` / Working Set RAM | 1050.33 MiB | `<= 1331.20 MiB` (1.3 GB) |
| Resident incl. mmap'd model weights | 2074.41 MiB | — |
| Corpus files | 3000 | — |
| Index size on disk | 7.09 MiB | — |
| Index cost per file | 2.42 KiB/file | — |
| Peak indexing RAM | 468.72 MiB | — |
| Indexing throughput (all files) | 1506 files/min | — |
| Photo EXIF throughput | 1351 photos/min | — |
