# Evaluation Report — Stage `S5-priors-mtime` (`public` · split `dev`)

## 1. Retrieval Quality (Overall & Mandatory Slices)

| Slice | Queries | Recall@1 | Recall@5 | Recall@20 | MRR@10 | NDCG@5 | NDCG@10 |
| :--- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| **OVERALL** | 30 | 0.667 | 0.967 | 1.000 | 0.778 | 0.820 | 0.820 |
| **cross_lingual** | 5 | 0.800 | 1.000 | 1.000 | 0.867 | 0.906 | 0.906 |
| **opaque_name** | 18 | 0.500 | 0.944 | 1.000 | 0.667 | 0.726 | 0.726 |
| **scans_and_doc_photos** | 5 | 0.600 | 1.000 | 1.000 | 0.717 | 0.786 | 0.786 |
| **photos_visual** | 8 | 0.250 | 0.875 | 1.000 | 0.490 | 0.563 | 0.563 |
| **temporal_and_geo** | 5 | 0.600 | 0.800 | 1.000 | 0.650 | 0.636 | 0.636 |
| **exact_nav** | 5 | 1.000 | 1.000 | 1.000 | 1.000 | 1.000 | 1.000 |
| **scoped** | 0 | 0.000 | 0.000 | 0.000 | 0.000 | 0.000 | 0.000 |

## 2. Query Latency & System Cost

| Metric | Value | Target Budget |
| :--- | ---: | :--- |
| Warm `p50` latency | 31.88 ms | — |
| Warm `p95` latency | 33.75 ms | `< 120.00 ms` |
| Warm `p99` latency | 34.12 ms | — |
| Cold-Wake latency (1st query) | 31.95 ms | — |
| `phys_footprint` / Working Set RAM | 1048.82 MiB | `<= 1331.20 MiB` (1.3 GB) |
| Resident incl. mmap'd model weights | 2145.55 MiB | — |
| Corpus files | 3000 | — |
| Index size on disk | 7.09 MiB | — |
| Index cost per file | 2.42 KiB/file | — |
| Peak indexing RAM | 485.64 MiB | — |
| Indexing throughput (all files) | 1504 files/min | — |
| Photo EXIF throughput | 1369 photos/min | — |
