# Evaluation Report — Stage `S6-rerank-k5` (`public` · split `dev`)

## 1. Retrieval Quality (Overall & Mandatory Slices)

| Slice | Queries | Recall@1 | Recall@5 | Recall@20 | MRR@10 | NDCG@5 | NDCG@10 |
| :--- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| **OVERALL** | 30 | 0.667 | 0.933 | 0.967 | 0.783 | 0.813 | 0.824 |
| **cross_lingual** | 5 | 0.800 | 1.000 | 1.000 | 0.867 | 0.906 | 0.906 |
| **opaque_name** | 18 | 0.500 | 0.889 | 0.944 | 0.675 | 0.716 | 0.734 |
| **scans_and_doc_photos** | 5 | 0.600 | 0.800 | 0.800 | 0.700 | 0.726 | 0.726 |
| **photos_visual** | 8 | 0.375 | 1.000 | 1.000 | 0.625 | 0.702 | 0.702 |
| **temporal_and_geo** | 5 | 1.000 | 1.000 | 1.000 | 1.000 | 0.923 | 0.923 |
| **exact_nav** | 5 | 1.000 | 1.000 | 1.000 | 1.000 | 1.000 | 1.000 |

## 2. Query Latency & System Cost

| Metric | Value | Target Budget |
| :--- | ---: | :--- |
| Warm `p50` latency | 467.13 ms | — |
| Warm `p95` latency | 517.82 ms | `< 120.00 ms` |
| Warm `p99` latency | 530.19 ms | — |
| Cold-Wake latency (1st query) | 472.11 ms | — |
| `phys_footprint` / Working Set RAM | 1749.64 MiB | `<= 1331.20 MiB` (1.3 GB) |
| Corpus files | 3000 | — |
| Index size on disk | 7.09 MiB | — |
| Index cost per file | 2.42 KiB/file | — |
| Peak indexing RAM | 1380.05 MiB | — |
| Indexing throughput (all files) | 1003 files/min | — |
| Photo EXIF throughput | 879 photos/min | — |
