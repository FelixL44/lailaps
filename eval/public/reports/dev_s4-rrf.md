# Evaluation Report — Stage `S4-hybrid-rrf` (`public` · split `dev`)

## 1. Retrieval Quality (Overall & Mandatory Slices)

| Slice | Queries | Recall@1 | Recall@5 | Recall@20 | MRR@10 | NDCG@5 | NDCG@10 |
| :--- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| **OVERALL** | 30 | 0.433 | 0.867 | 1.000 | 0.581 | 0.621 | 0.671 |
| **cross_lingual** | 5 | 0.200 | 1.000 | 1.000 | 0.380 | 0.514 | 0.532 |
| **opaque_name** | 18 | 0.444 | 0.778 | 1.000 | 0.575 | 0.579 | 0.658 |
| **scans_and_doc_photos** | 5 | 0.800 | 0.800 | 1.000 | 0.825 | 0.800 | 0.863 |
| **photos_visual** | 8 | 0.375 | 0.750 | 1.000 | 0.542 | 0.519 | 0.613 |
| **temporal_and_geo** | 5 | 0.800 | 1.000 | 1.000 | 0.867 | 0.830 | 0.830 |
| **exact_nav** | 5 | 0.600 | 1.000 | 1.000 | 0.767 | 0.826 | 0.826 |
| **scoped** | 0 | 0.000 | 0.000 | 0.000 | 0.000 | 0.000 | 0.000 |

## 2. Query Latency & System Cost

| Metric | Value | Target Budget |
| :--- | ---: | :--- |
| Warm `p50` latency | 31.27 ms | — |
| Warm `p95` latency | 33.60 ms | `< 120.00 ms` |
| Warm `p99` latency | 36.40 ms | — |
| Cold-Wake latency (1st query) | 1812.51 ms | — |
| `phys_footprint` / Working Set RAM | 1083.30 MiB | `<= 1331.20 MiB` (1.3 GB) |
| Resident incl. mmap'd model weights | 2113.30 MiB | — |
| Corpus files | 3000 | — |
| Index size on disk | 7.09 MiB | — |
| Index cost per file | 2.42 KiB/file | — |
| Peak indexing RAM | 464.72 MiB | — |
| Indexing throughput (all files) | 1515 files/min | — |
| Photo EXIF throughput | 1373 photos/min | — |
