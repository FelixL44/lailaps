# Evaluation Report — Stage `S1-dense-bge-m3` (`public` · split `test`)

## 1. Retrieval Quality (Overall & Mandatory Slices)

| Slice | Queries | Recall@1 | Recall@5 | Recall@20 | MRR@10 | NDCG@5 | NDCG@10 |
| :--- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| **OVERALL** | 90 | 0.656 | 0.700 | 0.711 | 0.676 | 0.680 | 0.680 |
| **cross_lingual** | 15 | 0.933 | 1.000 | 1.000 | 0.967 | 0.975 | 0.975 |
| **opaque_name** | 51 | 0.471 | 0.510 | 0.510 | 0.487 | 0.493 | 0.493 |
| **scans_and_doc_photos** | 15 | 0.800 | 0.867 | 0.867 | 0.822 | 0.833 | 0.833 |
| **photos_visual** | 22 | 0.000 | 0.000 | 0.000 | 0.000 | 0.000 | 0.000 |
| **temporal_and_geo** | 15 | 0.533 | 0.533 | 0.533 | 0.533 | 0.522 | 0.522 |
| **exact_nav** | 15 | 0.800 | 0.867 | 0.933 | 0.833 | 0.842 | 0.842 |
| **scoped** | 0 | 0.000 | 0.000 | 0.000 | 0.000 | 0.000 | 0.000 |

## 2. Query Latency & System Cost

| Metric | Value | Target Budget |
| :--- | ---: | :--- |
| Warm `p50` latency | 7.24 ms | — |
| Warm `p95` latency | 13.03 ms | `< 120.00 ms` |
| Warm `p99` latency | 13.11 ms | — |
| Cold-Wake latency (1st query) | 9.12 ms | — |
| `phys_footprint` / Working Set RAM | 339.86 MiB | `<= 1331.20 MiB` (1.3 GB) |
| Resident incl. mmap'd model weights | 1126.70 MiB | — |
| Corpus files | 3000 | — |
| Index size on disk | 4.52 MiB | — |
| Index cost per file | 2.14 KiB/file | — |
| Peak indexing RAM | 339.55 MiB | — |
| Indexing throughput (all files) | 4537 files/min | — |
