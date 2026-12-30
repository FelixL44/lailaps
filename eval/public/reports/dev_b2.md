# Evaluation Report — Stage `B2-metadata-bm25` (`public` · split `dev`)

## 1. Retrieval Quality (Overall & Mandatory Slices)

| Slice | Queries | Recall@1 | Recall@5 | Recall@20 | MRR@10 | NDCG@5 | NDCG@10 |
| :--- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| **OVERALL** | 30 | 0.133 | 0.167 | 0.167 | 0.150 | 0.154 | 0.154 |
| **cross_lingual** | 5 | 0.000 | 0.000 | 0.000 | 0.000 | 0.000 | 0.000 |
| **opaque_name** | 18 | 0.000 | 0.056 | 0.056 | 0.028 | 0.035 | 0.035 |
| **scans_and_doc_photos** | 5 | 0.000 | 0.000 | 0.000 | 0.000 | 0.000 | 0.000 |
| **photos_visual** | 8 | 0.000 | 0.000 | 0.000 | 0.000 | 0.000 | 0.000 |
| **temporal_and_geo** | 5 | 0.000 | 0.000 | 0.000 | 0.000 | 0.000 | 0.000 |
| **exact_nav** | 5 | 0.800 | 0.800 | 0.800 | 0.800 | 0.800 | 0.800 |
| **scoped** | 0 | 0.000 | 0.000 | 0.000 | 0.000 | 0.000 | 0.000 |

## 2. Query Latency & System Cost

| Metric | Value | Target Budget |
| :--- | ---: | :--- |
| Warm `p50` latency | 0.15 ms | — |
| Warm `p95` latency | 0.26 ms | `< 120.00 ms` |
| Warm `p99` latency | 0.32 ms | — |
| Cold-Wake latency (1st query) | 0.40 ms | — |
| `phys_footprint` / Working Set RAM | 30.55 MiB | `<= 1331.20 MiB` (1.3 GB) |
| Resident incl. mmap'd model weights | 42.31 MiB | — |
| Corpus files | 3000 | — |
| Index size on disk | 0.64 MiB | — |
| Index cost per file | 0.22 KiB/file | — |
| Peak indexing RAM | 29.69 MiB | — |
| Indexing throughput (all files) | 975985 files/min | — |
| Photo EXIF throughput | 276854 photos/min | — |
