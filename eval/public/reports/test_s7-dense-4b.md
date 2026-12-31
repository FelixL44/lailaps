# Evaluation Report — Stage `S7-qwen3-4b-split-context` (`public` · split `test`)

## 1. Retrieval Quality (Overall & Mandatory Slices)

| Slice | Queries | Recall@1 | Recall@5 | Recall@20 | MRR@10 | NDCG@5 | NDCG@10 |
| :--- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| **OVERALL** | 90 | 0.711 | 0.733 | 0.756 | 0.724 | 0.723 | 0.727 |
| **cross_lingual** | 15 | 1.000 | 1.000 | 1.000 | 1.000 | 1.000 | 1.000 |
| **opaque_name** | 51 | 0.549 | 0.549 | 0.569 | 0.552 | 0.549 | 0.556 |
| **scans_and_doc_photos** | 15 | 1.000 | 1.000 | 1.000 | 1.000 | 1.000 | 1.000 |
| **photos_visual** | 22 | 0.000 | 0.000 | 0.000 | 0.000 | 0.000 | 0.000 |
| **temporal_and_geo** | 15 | 0.533 | 0.533 | 0.533 | 0.533 | 0.522 | 0.522 |
| **exact_nav** | 15 | 0.800 | 0.933 | 1.000 | 0.867 | 0.884 | 0.884 |
| **scoped** | 0 | 0.000 | 0.000 | 0.000 | 0.000 | 0.000 | 0.000 |

## 2. Query Latency & System Cost

| Metric | Value | Target Budget |
| :--- | ---: | :--- |
| Warm `p50` latency | 92.33 ms | — |
| Warm `p95` latency | 94.02 ms | `< 120.00 ms` |
| Warm `p99` latency | 95.03 ms | — |
| Cold-Wake latency (1st query) | 99.57 ms | — |
| `phys_footprint` / Working Set RAM | 620.66 MiB | `<= 1331.20 MiB` (1.3 GB) |
| Resident incl. mmap'd model weights | 4510.34 MiB | — |
| Corpus files | 3000 | — |
| Index size on disk | 10.85 MiB | — |
| Index cost per file | 5.14 KiB/file | — |
| Peak indexing RAM | 620.46 MiB | — |
| Indexing throughput (all files) | 293 files/min | — |
