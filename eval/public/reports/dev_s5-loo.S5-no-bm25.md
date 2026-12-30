# Evaluation Report — Stage `S5-no-bm25` (`public` · split `dev`)

## 1. Retrieval Quality (Overall & Mandatory Slices)

| Slice | Queries | Recall@1 | Recall@5 | Recall@20 | MRR@10 | NDCG@5 | NDCG@10 |
| :--- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| **OVERALL** | 30 | 0.667 | 0.833 | 0.833 | 0.722 | 0.749 | 0.749 |
| **cross_lingual** | 5 | 1.000 | 1.000 | 1.000 | 1.000 | 1.000 | 1.000 |
| **opaque_name** | 18 | 0.611 | 0.889 | 0.889 | 0.704 | 0.749 | 0.749 |
| **scans_and_doc_photos** | 5 | 0.600 | 1.000 | 1.000 | 0.700 | 0.772 | 0.772 |
| **photos_visual** | 8 | 0.500 | 0.875 | 0.875 | 0.646 | 0.703 | 0.703 |
| **temporal_and_geo** | 5 | 0.800 | 0.800 | 0.800 | 0.800 | 0.787 | 0.787 |
| **exact_nav** | 5 | 0.400 | 0.400 | 0.400 | 0.400 | 0.400 | 0.400 |
| **scoped** | 0 | 0.000 | 0.000 | 0.000 | 0.000 | 0.000 | 0.000 |

## 2. Query Latency & System Cost

| Metric | Value | Target Budget |
| :--- | ---: | :--- |
| Warm `p50` latency | 35.11 ms | — |
| Warm `p95` latency | 37.51 ms | `< 120.00 ms` |
| Warm `p99` latency | 37.79 ms | — |
| Cold-Wake latency (1st query) | 34.18 ms | — |
| `phys_footprint` / Working Set RAM | 1057.66 MiB | `<= 1331.20 MiB` (1.3 GB) |
| Resident incl. mmap'd model weights | 2013.05 MiB | — |
| Corpus files | 3000 | — |
| Index size on disk | 7.09 MiB | — |
| Index cost per file | 2.42 KiB/file | — |
| Peak indexing RAM | 477.52 MiB | — |
| Indexing throughput (all files) | 1508 files/min | — |
| Photo EXIF throughput | 1355 photos/min | — |
