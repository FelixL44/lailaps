# Evaluation Report — Stage `S6-rerank-k20` (`public` · split `dev`)

## 1. Retrieval Quality (Overall & Mandatory Slices)

| Slice | Queries | Recall@1 | Recall@5 | Recall@20 | MRR@10 | NDCG@5 | NDCG@10 |
| :--- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| **OVERALL** | 30 | 0.733 | 0.967 | 1.000 | 0.833 | 0.855 | 0.861 |
| **cross_lingual** | 5 | 0.600 | 1.000 | 1.000 | 0.767 | 0.809 | 0.825 |
| **opaque_name** | 18 | 0.667 | 0.944 | 1.000 | 0.787 | 0.814 | 0.819 |
| **scans_and_doc_photos** | 5 | 0.800 | 1.000 | 1.000 | 0.900 | 0.926 | 0.926 |
| **photos_visual** | 8 | 0.500 | 0.875 | 1.000 | 0.646 | 0.673 | 0.685 |
| **temporal_and_geo** | 5 | 1.000 | 1.000 | 1.000 | 1.000 | 0.923 | 0.923 |
| **exact_nav** | 5 | 1.000 | 1.000 | 1.000 | 1.000 | 1.000 | 1.000 |
| **scoped** | 0 | 0.000 | 0.000 | 0.000 | 0.000 | 0.000 | 0.000 |

## 2. Query Latency & System Cost

| Metric | Value | Target Budget |
| :--- | ---: | :--- |
| Warm `p50` latency | 1083.86 ms | — |
| Warm `p95` latency | 1203.75 ms | `< 120.00 ms` |
| Warm `p99` latency | 1231.69 ms | — |
| Cold-Wake latency (1st query) | 1066.68 ms | — |
| `phys_footprint` / Working Set RAM | 1413.91 MiB | `<= 1331.20 MiB` (1.3 GB) |
| Resident incl. mmap'd model weights | 2896.41 MiB | — |
| Corpus files | 3000 | — |
| Index size on disk | 7.09 MiB | — |
| Index cost per file | 2.42 KiB/file | — |
| Peak indexing RAM | 467.70 MiB | — |
| Indexing throughput (all files) | 1514 files/min | — |
| Photo EXIF throughput | 1380 photos/min | — |
