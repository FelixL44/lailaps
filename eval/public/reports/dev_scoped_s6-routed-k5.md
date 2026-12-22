# Evaluation Report — Stage `S6-routed-k5` (`public` · split `dev`)

## 1. Retrieval Quality (Overall & Mandatory Slices)

| Slice | Queries | Recall@1 | Recall@5 | Recall@20 | MRR@10 | NDCG@5 | NDCG@10 |
| :--- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| **OVERALL** | 30 | 0.900 | 0.967 | 1.000 | 0.932 | 0.940 | 0.950 |
| **cross_lingual** | 5 | 0.800 | 1.000 | 1.000 | 0.867 | 0.906 | 0.906 |
| **opaque_name** | 18 | 0.889 | 0.944 | 1.000 | 0.924 | 0.926 | 0.943 |
| **scans_and_doc_photos** | 5 | 0.800 | 0.800 | 1.000 | 0.825 | 0.800 | 0.863 |
| **photos_visual** | 8 | 0.875 | 1.000 | 1.000 | 0.938 | 0.957 | 0.957 |
| **temporal_and_geo** | 5 | 1.000 | 1.000 | 1.000 | 1.000 | 1.000 | 1.000 |
| **exact_nav** | 5 | 1.000 | 1.000 | 1.000 | 1.000 | 1.000 | 1.000 |
| **scoped** | 30 | 0.900 | 0.967 | 1.000 | 0.932 | 0.940 | 0.950 |

## 2. Query Latency & System Cost

| Metric | Value | Target Budget |
| :--- | ---: | :--- |
| Warm `p50` latency | 52.79 ms | — |
| Warm `p95` latency | 91.54 ms | `< 120.00 ms` |
| Warm `p99` latency | 92.27 ms | — |
| Cold-Wake latency (1st query) | 32.55 ms | — |
| `phys_footprint` / Working Set RAM | 1395.52 MiB | `<= 1331.20 MiB` (1.3 GB) |
| Resident incl. mmap'd model weights | 3059.12 MiB | — |
| Corpus files | 3000 | — |
| Index size on disk | 7.09 MiB | — |
| Index cost per file | 2.42 KiB/file | — |
| Peak indexing RAM | 1213.94 MiB | — |
| Indexing throughput (all files) | 1003 files/min | — |
| Photo EXIF throughput | 887 photos/min | — |
