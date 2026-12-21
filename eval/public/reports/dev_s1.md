# Evaluation Report — Stage `S1-dense-bge-m3` (`public` · split `dev`)

## 1. Retrieval Quality (Overall & Mandatory Slices)

| Slice | Queries | Recall@1 | Recall@5 | Recall@20 | MRR@10 | NDCG@5 | NDCG@10 |
| :--- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| **OVERALL** | 30 | 0.467 | 0.533 | 0.533 | 0.492 | 0.497 | 0.497 |
| **cross_lingual** | 5 | 0.800 | 1.000 | 1.000 | 0.900 | 0.904 | 0.904 |
| **opaque_name** | 18 | 0.333 | 0.333 | 0.333 | 0.333 | 0.333 | 0.333 |
| **scans_and_doc_photos** | 5 | 0.400 | 0.400 | 0.400 | 0.400 | 0.400 | 0.400 |
| **photos_visual** | 8 | 0.000 | 0.000 | 0.000 | 0.000 | 0.000 | 0.000 |
| **temporal_and_geo** | 5 | 0.400 | 0.400 | 0.400 | 0.400 | 0.393 | 0.393 |
| **exact_nav** | 5 | 0.400 | 0.600 | 0.600 | 0.450 | 0.486 | 0.486 |

## 2. Query Latency & System Cost

| Metric | Value | Target Budget |
| :--- | ---: | :--- |
| Warm `p50` latency | 23.57 ms | — |
| Warm `p95` latency | 43.75 ms | `< 120.00 ms` |
| Warm `p99` latency | 130.10 ms | — |
| Cold-Wake latency (1st query) | 173.07 ms | — |
| `phys_footprint` / Working Set RAM | 365.44 MiB | `<= 1331.20 MiB` (1.3 GB) |
| Corpus files | 3000 | — |
| Index size on disk | 4.52 MiB | — |
| Index cost per file | 2.14 KiB/file | — |
| Peak indexing RAM | 363.19 MiB | — |
| Indexing throughput (all files) | 1768 files/min | — |
