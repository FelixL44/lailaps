# Evaluation Report — Stage `S7-hybrid-4b` (`public` · split `test`)

## 1. Retrieval Quality (Overall & Mandatory Slices)

| Slice | Queries | Recall@1 | Recall@5 | Recall@20 | MRR@10 | NDCG@5 | NDCG@10 |
| :--- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| **OVERALL** | 90 | 0.856 | 0.978 | 1.000 | 0.898 | 0.915 | 0.919 |
| **cross_lingual** | 15 | 1.000 | 1.000 | 1.000 | 1.000 | 1.000 | 1.000 |
| **opaque_name** | 51 | 0.765 | 0.980 | 1.000 | 0.840 | 0.873 | 0.880 |
| **scans_and_doc_photos** | 15 | 1.000 | 1.000 | 1.000 | 1.000 | 1.000 | 1.000 |
| **photos_visual** | 22 | 0.500 | 1.000 | 1.000 | 0.668 | 0.752 | 0.752 |
| **temporal_and_geo** | 15 | 1.000 | 1.000 | 1.000 | 1.000 | 0.986 | 0.986 |
| **exact_nav** | 15 | 0.933 | 0.933 | 1.000 | 0.933 | 0.933 | 0.933 |
| **scoped** | 0 | 0.000 | 0.000 | 0.000 | 0.000 | 0.000 | 0.000 |

## 2. Query Latency & System Cost

| Metric | Value | Target Budget |
| :--- | ---: | :--- |
| Warm `p50` latency | 103.26 ms | — |
| Warm `p95` latency | 110.47 ms | `< 120.00 ms` |
| Warm `p99` latency | 112.44 ms | — |
| Cold-Wake latency (1st query) | 106.06 ms | — |
| `phys_footprint` / Working Set RAM | 787.16 MiB | `<= 1331.20 MiB` (1.3 GB) |
| Resident incl. mmap'd model weights | 4508.39 MiB | — |
| Corpus files | 3000 | — |
| Index size on disk | 13.41 MiB | — |
| Index cost per file | 4.58 KiB/file | — |
| Peak indexing RAM | 486.78 MiB | — |
| Indexing throughput (all files) | 295 files/min | — |
| Photo EXIF throughput | 1384 photos/min | — |
