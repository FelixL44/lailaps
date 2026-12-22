# Evaluation Report — Stage `S6-rerank-k10` (`public` · split `dev`)

## 1. Retrieval Quality (Overall & Mandatory Slices)

| Slice | Queries | Recall@1 | Recall@5 | Recall@20 | MRR@10 | NDCG@5 | NDCG@10 |
| :--- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| **OVERALL** | 30 | 0.667 | 0.967 | 0.967 | 0.790 | 0.826 | 0.829 |
| **cross_lingual** | 5 | 0.600 | 1.000 | 1.000 | 0.767 | 0.830 | 0.830 |
| **opaque_name** | 18 | 0.556 | 0.944 | 0.944 | 0.715 | 0.759 | 0.764 |
| **scans_and_doc_photos** | 5 | 0.600 | 0.800 | 0.800 | 0.700 | 0.726 | 0.726 |
| **photos_visual** | 8 | 0.375 | 1.000 | 1.000 | 0.608 | 0.675 | 0.686 |
| **temporal_and_geo** | 5 | 1.000 | 1.000 | 1.000 | 1.000 | 0.923 | 0.923 |
| **exact_nav** | 5 | 1.000 | 1.000 | 1.000 | 1.000 | 1.000 | 1.000 |

## 2. Query Latency & System Cost

| Metric | Value | Target Budget |
| :--- | ---: | :--- |
| Warm `p50` latency | 854.77 ms | — |
| Warm `p95` latency | 953.12 ms | `< 120.00 ms` |
| Warm `p99` latency | 958.76 ms | — |
| Cold-Wake latency (1st query) | 851.66 ms | — |
| `phys_footprint` / Working Set RAM | 1751.47 MiB | `<= 1331.20 MiB` (1.3 GB) |
| Corpus files | 3000 | — |
| Index size on disk | 7.09 MiB | — |
| Index cost per file | 2.42 KiB/file | — |
| Peak indexing RAM | 1379.44 MiB | — |
| Indexing throughput (all files) | 1019 files/min | — |
| Photo EXIF throughput | 880 photos/min | — |
