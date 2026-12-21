# Evaluation Report — Stage `S5-priors-event-geo` (`public` · split `dev`)

## 1. Retrieval Quality (Overall & Mandatory Slices)

| Slice | Queries | Recall@1 | Recall@5 | Recall@20 | MRR@10 | NDCG@5 | NDCG@10 |
| :--- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| **OVERALL** | 30 | 0.700 | 0.933 | 0.967 | 0.795 | 0.816 | 0.827 |
| **cross_lingual** | 5 | 0.800 | 1.000 | 1.000 | 0.867 | 0.906 | 0.906 |
| **opaque_name** | 18 | 0.556 | 0.889 | 0.944 | 0.695 | 0.719 | 0.737 |
| **scans_and_doc_photos** | 5 | 0.600 | 0.800 | 0.800 | 0.640 | 0.677 | 0.677 |
| **photos_visual** | 8 | 0.500 | 1.000 | 1.000 | 0.708 | 0.740 | 0.740 |
| **temporal_and_geo** | 5 | 1.000 | 1.000 | 1.000 | 1.000 | 0.930 | 0.930 |
| **exact_nav** | 5 | 1.000 | 1.000 | 1.000 | 1.000 | 1.000 | 1.000 |

## 2. Query Latency & System Cost

| Metric | Value | Target Budget |
| :--- | ---: | :--- |
| Warm `p50` latency | 50.30 ms | — |
| Warm `p95` latency | 50.99 ms | `< 120.00 ms` |
| Warm `p99` latency | 51.16 ms | — |
| Cold-Wake latency (1st query) | 50.39 ms | — |
| `phys_footprint` / Working Set RAM | 1255.85 MiB | `<= 1331.20 MiB` (1.3 GB) |
| Corpus files | 3000 | — |
| Index size on disk | 7.09 MiB | — |
| Index cost per file | 2.42 KiB/file | — |
| Peak indexing RAM | 1282.02 MiB | — |
| Indexing throughput (all files) | 1528 files/min | — |
| Photo EXIF throughput | 1360 photos/min | — |
