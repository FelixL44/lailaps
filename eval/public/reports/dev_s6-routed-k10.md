# Evaluation Report — Stage `S6-routed-k10` (`public` · split `dev`)

## 1. Retrieval Quality (Overall & Mandatory Slices)

| Slice | Queries | Recall@1 | Recall@5 | Recall@20 | MRR@10 | NDCG@5 | NDCG@10 |
| :--- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| **OVERALL** | 30 | 0.767 | 0.967 | 1.000 | 0.855 | 0.869 | 0.886 |
| **cross_lingual** | 5 | 0.800 | 1.000 | 1.000 | 0.867 | 0.883 | 0.902 |
| **opaque_name** | 18 | 0.667 | 0.944 | 1.000 | 0.795 | 0.814 | 0.837 |
| **scans_and_doc_photos** | 5 | 0.800 | 1.000 | 1.000 | 0.900 | 0.926 | 0.926 |
| **photos_visual** | 8 | 0.500 | 0.875 | 1.000 | 0.664 | 0.673 | 0.725 |
| **temporal_and_geo** | 5 | 1.000 | 1.000 | 1.000 | 1.000 | 0.930 | 0.930 |
| **exact_nav** | 5 | 1.000 | 1.000 | 1.000 | 1.000 | 1.000 | 1.000 |
| **scoped** | 0 | 0.000 | 0.000 | 0.000 | 0.000 | 0.000 | 0.000 |

## 2. Query Latency & System Cost

| Metric | Value | Target Budget |
| :--- | ---: | :--- |
| Warm `p50` latency | 294.95 ms | — |
| Warm `p95` latency | 601.15 ms | `< 120.00 ms` |
| Warm `p99` latency | 619.87 ms | — |
| Cold-Wake latency (1st query) | 526.63 ms | — |
| `phys_footprint` / Working Set RAM | 1249.32 MiB | `<= 1331.20 MiB` (1.3 GB) |
| Resident incl. mmap'd model weights | 2210.52 MiB | — |
| Corpus files | 3000 | — |
| Index size on disk | 7.09 MiB | — |
| Index cost per file | 2.42 KiB/file | — |
| Peak indexing RAM | 476.35 MiB | — |
| Indexing throughput (all files) | 1522 files/min | — |
| Photo EXIF throughput | 1388 photos/min | — |
