# Evaluation Report — Stage `S6-routed-k10` (`public` · split `dev`)

## 1. Retrieval Quality (Overall & Mandatory Slices)

| Slice | Queries | Recall@1 | Recall@5 | Recall@20 | MRR@10 | NDCG@5 | NDCG@10 |
| :--- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| **OVERALL** | 30 | 0.733 | 0.967 | 0.967 | 0.823 | 0.849 | 0.849 |
| **cross_lingual** | 5 | 0.800 | 1.000 | 1.000 | 0.867 | 0.906 | 0.906 |
| **opaque_name** | 18 | 0.611 | 0.944 | 0.944 | 0.743 | 0.774 | 0.774 |
| **scans_and_doc_photos** | 5 | 0.600 | 0.800 | 0.800 | 0.640 | 0.677 | 0.677 |
| **photos_visual** | 8 | 0.500 | 1.000 | 1.000 | 0.708 | 0.740 | 0.740 |
| **temporal_and_geo** | 5 | 1.000 | 1.000 | 1.000 | 1.000 | 0.930 | 0.930 |
| **exact_nav** | 5 | 1.000 | 1.000 | 1.000 | 1.000 | 1.000 | 1.000 |

## 2. Query Latency & System Cost

| Metric | Value | Target Budget |
| :--- | ---: | :--- |
| Warm `p50` latency | 75.09 ms | — |
| Warm `p95` latency | 400.81 ms | `< 120.00 ms` |
| Warm `p99` latency | 689.42 ms | — |
| Cold-Wake latency (1st query) | 84.28 ms | — |
| `phys_footprint` / Working Set RAM | 1734.91 MiB | `<= 1331.20 MiB` (1.3 GB) |
| Corpus files | 3000 | — |
| Index size on disk | 7.09 MiB | — |
| Index cost per file | 2.42 KiB/file | — |
| Peak indexing RAM | 1376.00 MiB | — |
| Indexing throughput (all files) | 1012 files/min | — |
| Photo EXIF throughput | 878 photos/min | — |
