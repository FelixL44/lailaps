# Evaluation Report — Stage `S5-priors-mtime` (`public` · split `dev`)

## 1. Retrieval Quality (Overall & Mandatory Slices)

| Slice | Queries | Recall@1 | Recall@5 | Recall@20 | MRR@10 | NDCG@5 | NDCG@10 |
| :--- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| **OVERALL** | 30 | 0.667 | 0.933 | 0.967 | 0.770 | 0.800 | 0.811 |
| **cross_lingual** | 5 | 0.800 | 1.000 | 1.000 | 0.867 | 0.906 | 0.906 |
| **opaque_name** | 18 | 0.500 | 0.889 | 0.944 | 0.653 | 0.693 | 0.711 |
| **scans_and_doc_photos** | 5 | 0.600 | 0.800 | 0.800 | 0.640 | 0.677 | 0.677 |
| **photos_visual** | 8 | 0.375 | 1.000 | 1.000 | 0.615 | 0.681 | 0.681 |
| **temporal_and_geo** | 5 | 0.800 | 1.000 | 1.000 | 0.850 | 0.836 | 0.836 |
| **exact_nav** | 5 | 1.000 | 1.000 | 1.000 | 1.000 | 1.000 | 1.000 |

## 2. Query Latency & System Cost

| Metric | Value | Target Budget |
| :--- | ---: | :--- |
| Warm `p50` latency | 50.55 ms | — |
| Warm `p95` latency | 52.21 ms | `< 120.00 ms` |
| Warm `p99` latency | 52.67 ms | — |
| Cold-Wake latency (1st query) | 50.25 ms | — |
| `phys_footprint` / Working Set RAM | 1118.78 MiB | `<= 1331.20 MiB` (1.3 GB) |
| Corpus files | 3000 | — |
| Index size on disk | 7.09 MiB | — |
| Index cost per file | 2.42 KiB/file | — |
| Peak indexing RAM | 1277.47 MiB | — |
| Indexing throughput (all files) | 1528 files/min | — |
| Photo EXIF throughput | 1359 photos/min | — |
