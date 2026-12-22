# Evaluation Report — Stage `S6-routed-k5` (`screenshots` · split `dev`)

## 1. Retrieval Quality (Overall & Mandatory Slices)

| Slice | Queries | Recall@1 | Recall@5 | Recall@20 | MRR@10 | NDCG@5 | NDCG@10 |
| :--- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| **OVERALL** | 36 | 0.431 | 0.667 | 0.972 | 0.712 | 0.704 | 0.775 |
| **cross_lingual** | 0 | 0.000 | 0.000 | 0.000 | 0.000 | 0.000 | 0.000 |
| **opaque_name** | 0 | 0.000 | 0.000 | 0.000 | 0.000 | 0.000 | 0.000 |
| **scans_and_doc_photos** | 14 | 1.000 | 1.000 | 1.000 | 1.000 | 1.000 | 1.000 |
| **photos_visual** | 22 | 0.068 | 0.455 | 0.955 | 0.529 | 0.516 | 0.632 |
| **temporal_and_geo** | 0 | 0.000 | 0.000 | 0.000 | 0.000 | 0.000 | 0.000 |
| **exact_nav** | 0 | 0.000 | 0.000 | 0.000 | 0.000 | 0.000 | 0.000 |
| **scoped** | 0 | 0.000 | 0.000 | 0.000 | 0.000 | 0.000 | 0.000 |

## 2. Query Latency & System Cost

| Metric | Value | Target Budget |
| :--- | ---: | :--- |
| Warm `p50` latency | 79.49 ms | — |
| Warm `p95` latency | 418.29 ms | `< 120.00 ms` |
| Warm `p99` latency | 437.20 ms | — |
| Cold-Wake latency (1st query) | 364.46 ms | — |
| `phys_footprint` / Working Set RAM | 1315.43 MiB | `<= 1331.20 MiB` (1.3 GB) |
| Resident incl. mmap'd model weights | 1907.12 MiB | — |
| Corpus files | 460 | — |
| Index size on disk | 1.50 MiB | — |
| Index cost per file | 3.33 KiB/file | — |
| Peak indexing RAM | 1183.03 MiB | — |
| Indexing throughput (all files) | 1163 files/min | — |
| Photo EXIF throughput | 839 photos/min | — |
