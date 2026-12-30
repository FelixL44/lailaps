# Evaluation Report — Stage `S3-qwen3-split-context` (`public` · split `dev`)

## 1. Retrieval Quality (Overall & Mandatory Slices)

| Slice | Queries | Recall@1 | Recall@5 | Recall@20 | MRR@10 | NDCG@5 | NDCG@10 |
| :--- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| **OVERALL** | 30 | 0.533 | 0.633 | 0.633 | 0.569 | 0.585 | 0.585 |
| **cross_lingual** | 5 | 1.000 | 1.000 | 1.000 | 1.000 | 1.000 | 1.000 |
| **opaque_name** | 18 | 0.389 | 0.500 | 0.500 | 0.421 | 0.441 | 0.441 |
| **scans_and_doc_photos** | 5 | 0.600 | 1.000 | 1.000 | 0.717 | 0.786 | 0.786 |
| **photos_visual** | 8 | 0.000 | 0.000 | 0.000 | 0.000 | 0.000 | 0.000 |
| **temporal_and_geo** | 5 | 0.400 | 0.400 | 0.400 | 0.400 | 0.400 | 0.400 |
| **exact_nav** | 5 | 0.400 | 0.600 | 0.600 | 0.500 | 0.526 | 0.526 |
| **scoped** | 0 | 0.000 | 0.000 | 0.000 | 0.000 | 0.000 | 0.000 |

## 2. Query Latency & System Cost

| Metric | Value | Target Budget |
| :--- | ---: | :--- |
| Warm `p50` latency | 20.91 ms | — |
| Warm `p95` latency | 21.20 ms | `< 120.00 ms` |
| Warm `p99` latency | 21.21 ms | — |
| Cold-Wake latency (1st query) | 20.90 ms | — |
| `phys_footprint` / Working Set RAM | 551.96 MiB | `<= 1331.20 MiB` (1.3 GB) |
| Resident incl. mmap'd model weights | 1226.77 MiB | — |
| Corpus files | 3000 | — |
| Index size on disk | 4.52 MiB | — |
| Index cost per file | 2.14 KiB/file | — |
| Peak indexing RAM | 551.92 MiB | — |
| Indexing throughput (all files) | 1497 files/min | — |
