# Evaluation Report — Stage `S6-routed-k10` (`public` · split `dev`)

## 1. Retrieval Quality (Overall & Mandatory Slices)

| Slice | Queries | Recall@1 | Recall@5 | Recall@20 | MRR@10 | NDCG@5 | NDCG@10 |
| :--- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| **OVERALL** | 30 | 0.700 | 0.967 | 0.967 | 0.801 | 0.836 | 0.839 |
| **cross_lingual** | 5 | 0.800 | 1.000 | 1.000 | 0.867 | 0.906 | 0.906 |
| **opaque_name** | 18 | 0.556 | 0.944 | 0.944 | 0.706 | 0.752 | 0.757 |
| **scans_and_doc_photos** | 5 | 0.600 | 0.800 | 0.800 | 0.640 | 0.677 | 0.677 |
| **photos_visual** | 8 | 0.375 | 1.000 | 1.000 | 0.625 | 0.691 | 0.702 |
| **temporal_and_geo** | 5 | 1.000 | 1.000 | 1.000 | 1.000 | 0.930 | 0.930 |
| **exact_nav** | 5 | 1.000 | 1.000 | 1.000 | 1.000 | 1.000 | 1.000 |

## 2. Query Latency & System Cost

| Metric | Value | Target Budget |
| :--- | ---: | :--- |
| Warm `p50` latency | 74.85 ms | — |
| Warm `p95` latency | 412.52 ms | `< 120.00 ms` |
| Warm `p99` latency | 761.70 ms | — |
| Cold-Wake latency (1st query) | 96.52 ms | — |
| `phys_footprint` / Working Set RAM | 1754.32 MiB | `<= 1331.20 MiB` (1.3 GB) |
| Corpus files | 3000 | — |
| Index size on disk | 7.09 MiB | — |
| Index cost per file | 2.42 KiB/file | — |
| Peak indexing RAM | 1381.91 MiB | — |
| Indexing throughput (all files) | 1020 files/min | — |
| Photo EXIF throughput | 881 photos/min | — |
