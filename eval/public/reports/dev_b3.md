# Evaluation Report — Stage `B3-fulltext-bm25f` (`public` · split `dev`)

## 1. Retrieval Quality (Overall & Mandatory Slices)

| Slice | Queries | Recall@1 | Recall@5 | Recall@20 | MRR@10 | NDCG@5 | NDCG@10 |
| :--- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| **OVERALL** | 30 | 0.367 | 0.400 | 0.433 | 0.383 | 0.375 | 0.375 |
| **cross_lingual** | 5 | 0.000 | 0.000 | 0.000 | 0.000 | 0.000 | 0.000 |
| **opaque_name** | 18 | 0.278 | 0.333 | 0.389 | 0.306 | 0.294 | 0.294 |
| **scans_and_doc_photos** | 5 | 0.600 | 0.600 | 0.600 | 0.600 | 0.600 | 0.600 |
| **photos_visual** | 8 | 0.250 | 0.250 | 0.375 | 0.250 | 0.207 | 0.207 |
| **temporal_and_geo** | 5 | 0.600 | 0.600 | 0.800 | 0.600 | 0.523 | 0.523 |
| **exact_nav** | 5 | 1.000 | 1.000 | 1.000 | 1.000 | 1.000 | 1.000 |
| **scoped** | 0 | 0.000 | 0.000 | 0.000 | 0.000 | 0.000 | 0.000 |

## 2. Query Latency & System Cost

| Metric | Value | Target Budget |
| :--- | ---: | :--- |
| Warm `p50` latency | 3.46 ms | — |
| Warm `p95` latency | 5.51 ms | `< 120.00 ms` |
| Warm `p99` latency | 5.60 ms | — |
| Cold-Wake latency (1st query) | 3.88 ms | — |
| `phys_footprint` / Working Set RAM | 120.99 MiB | `<= 1331.20 MiB` (1.3 GB) |
| Resident incl. mmap'd model weights | 286.97 MiB | — |
| Corpus files | 3000 | — |
| Index size on disk | 1.20 MiB | — |
| Index cost per file | 0.41 KiB/file | — |
| Peak indexing RAM | 120.22 MiB | — |
| Indexing throughput (all files) | 4942 files/min | — |
| Photo EXIF throughput | 1402 photos/min | — |
