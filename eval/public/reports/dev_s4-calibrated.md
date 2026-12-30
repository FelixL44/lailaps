# Evaluation Report — Stage `S4-hybrid-calibrated` (`public` · split `dev`)

## 1. Retrieval Quality (Overall & Mandatory Slices)

| Slice | Queries | Recall@1 | Recall@5 | Recall@20 | MRR@10 | NDCG@5 | NDCG@10 |
| :--- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| **OVERALL** | 30 | 0.700 | 0.967 | 1.000 | 0.803 | 0.836 | 0.836 |
| **cross_lingual** | 5 | 0.800 | 1.000 | 1.000 | 0.867 | 0.906 | 0.906 |
| **opaque_name** | 18 | 0.556 | 0.944 | 1.000 | 0.708 | 0.752 | 0.752 |
| **scans_and_doc_photos** | 5 | 0.600 | 1.000 | 1.000 | 0.717 | 0.786 | 0.786 |
| **photos_visual** | 8 | 0.375 | 0.875 | 1.000 | 0.583 | 0.622 | 0.622 |
| **temporal_and_geo** | 5 | 0.800 | 0.800 | 1.000 | 0.800 | 0.730 | 0.730 |
| **exact_nav** | 5 | 1.000 | 1.000 | 1.000 | 1.000 | 1.000 | 1.000 |
| **scoped** | 0 | 0.000 | 0.000 | 0.000 | 0.000 | 0.000 | 0.000 |

## 2. Query Latency & System Cost

| Metric | Value | Target Budget |
| :--- | ---: | :--- |
| Warm `p50` latency | 32.05 ms | — |
| Warm `p95` latency | 33.74 ms | `< 120.00 ms` |
| Warm `p99` latency | 34.12 ms | — |
| Cold-Wake latency (1st query) | 30.54 ms | — |
| `phys_footprint` / Working Set RAM | 1051.46 MiB | `<= 1331.20 MiB` (1.3 GB) |
| Resident incl. mmap'd model weights | 2149.25 MiB | — |
| Corpus files | 3000 | — |
| Index size on disk | 7.09 MiB | — |
| Index cost per file | 2.42 KiB/file | — |
| Peak indexing RAM | 488.74 MiB | — |
| Indexing throughput (all files) | 1512 files/min | — |
| Photo EXIF throughput | 1367 photos/min | — |
