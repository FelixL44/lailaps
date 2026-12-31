# Evaluation Report — Stage `B2-metadata-bm25` (`public` · split `test`)

## 1. Retrieval Quality (Overall & Mandatory Slices)

| Slice | Queries | Recall@1 | Recall@5 | Recall@20 | MRR@10 | NDCG@5 | NDCG@10 |
| :--- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| **OVERALL** | 90 | 0.144 | 0.144 | 0.144 | 0.144 | 0.144 | 0.144 |
| **cross_lingual** | 15 | 0.000 | 0.000 | 0.000 | 0.000 | 0.000 | 0.000 |
| **opaque_name** | 51 | 0.039 | 0.039 | 0.039 | 0.039 | 0.039 | 0.039 |
| **scans_and_doc_photos** | 15 | 0.000 | 0.000 | 0.000 | 0.000 | 0.000 | 0.000 |
| **photos_visual** | 22 | 0.000 | 0.000 | 0.000 | 0.000 | 0.000 | 0.000 |
| **temporal_and_geo** | 15 | 0.133 | 0.133 | 0.133 | 0.133 | 0.133 | 0.133 |
| **exact_nav** | 15 | 0.600 | 0.600 | 0.600 | 0.600 | 0.600 | 0.600 |
| **scoped** | 0 | 0.000 | 0.000 | 0.000 | 0.000 | 0.000 | 0.000 |

## 2. Query Latency & System Cost

| Metric | Value | Target Budget |
| :--- | ---: | :--- |
| Warm `p50` latency | 0.09 ms | — |
| Warm `p95` latency | 0.13 ms | `< 120.00 ms` |
| Warm `p99` latency | 0.13 ms | — |
| Cold-Wake latency (1st query) | 0.21 ms | — |
| `phys_footprint` / Working Set RAM | 29.59 MiB | `<= 1331.20 MiB` (1.3 GB) |
| Resident incl. mmap'd model weights | 41.58 MiB | — |
| Corpus files | 3000 | — |
| Index size on disk | 0.64 MiB | — |
| Index cost per file | 0.22 KiB/file | — |
| Peak indexing RAM | 29.00 MiB | — |
| Indexing throughput (all files) | 1757375 files/min | — |
| Photo EXIF throughput | 498509 photos/min | — |
