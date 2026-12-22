# Evaluation Report — Stage `S6-rerank-k20` (`public` · split `dev`)

## 1. Retrieval Quality (Overall & Mandatory Slices)

| Slice | Queries | Recall@1 | Recall@5 | Recall@20 | MRR@10 | NDCG@5 | NDCG@10 |
| :--- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| **OVERALL** | 30 | 0.633 | 0.900 | 0.967 | 0.736 | 0.757 | 0.760 |
| **cross_lingual** | 5 | 0.800 | 1.000 | 1.000 | 0.840 | 0.864 | 0.882 |
| **opaque_name** | 18 | 0.667 | 0.944 | 0.944 | 0.787 | 0.808 | 0.808 |
| **scans_and_doc_photos** | 5 | 0.600 | 0.800 | 0.800 | 0.700 | 0.726 | 0.726 |
| **photos_visual** | 8 | 0.625 | 1.000 | 1.000 | 0.771 | 0.786 | 0.786 |
| **temporal_and_geo** | 5 | 1.000 | 1.000 | 1.000 | 1.000 | 0.896 | 0.896 |
| **exact_nav** | 5 | 0.200 | 0.600 | 1.000 | 0.340 | 0.404 | 0.404 |

## 2. Query Latency & System Cost

| Metric | Value | Target Budget |
| :--- | ---: | :--- |
| Warm `p50` latency | 1182.91 ms | — |
| Warm `p95` latency | 1806.94 ms | `< 120.00 ms` |
| Warm `p99` latency | 1819.54 ms | — |
| Cold-Wake latency (1st query) | 1355.03 ms | — |
| `phys_footprint` / Working Set RAM | 1310.22 MiB | `<= 1331.20 MiB` (1.3 GB) |
| Corpus files | 3000 | — |
| Index size on disk | 7.09 MiB | — |
| Index cost per file | 2.42 KiB/file | — |
| Peak indexing RAM | 1379.17 MiB | — |
| Indexing throughput (all files) | 1032 files/min | — |
| Photo EXIF throughput | 878 photos/min | — |
