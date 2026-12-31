# Evaluation Report — Stage `S3-qwen3-1vec-per-doc` (`public` · split `test`)

## 1. Retrieval Quality (Overall & Mandatory Slices)

| Slice | Queries | Recall@1 | Recall@5 | Recall@20 | MRR@10 | NDCG@5 | NDCG@10 |
| :--- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| **OVERALL** | 90 | 0.689 | 0.744 | 0.744 | 0.714 | 0.720 | 0.720 |
| **cross_lingual** | 15 | 0.867 | 0.933 | 0.933 | 0.900 | 0.909 | 0.909 |
| **opaque_name** | 51 | 0.510 | 0.569 | 0.569 | 0.539 | 0.547 | 0.547 |
| **scans_and_doc_photos** | 15 | 0.867 | 1.000 | 1.000 | 0.933 | 0.951 | 0.951 |
| **photos_visual** | 22 | 0.000 | 0.000 | 0.000 | 0.000 | 0.000 | 0.000 |
| **temporal_and_geo** | 15 | 0.533 | 0.533 | 0.533 | 0.533 | 0.522 | 0.522 |
| **exact_nav** | 15 | 0.933 | 1.000 | 1.000 | 0.950 | 0.962 | 0.962 |
| **scoped** | 0 | 0.000 | 0.000 | 0.000 | 0.000 | 0.000 | 0.000 |

## 2. Query Latency & System Cost

| Metric | Value | Target Budget |
| :--- | ---: | :--- |
| Warm `p50` latency | 20.88 ms | — |
| Warm `p95` latency | 21.34 ms | `< 120.00 ms` |
| Warm `p99` latency | 21.40 ms | — |
| Cold-Wake latency (1st query) | 21.45 ms | — |
| `phys_footprint` / Working Set RAM | 549.63 MiB | `<= 1331.20 MiB` (1.3 GB) |
| Resident incl. mmap'd model weights | 1218.73 MiB | — |
| Corpus files | 3000 | — |
| Index size on disk | 4.52 MiB | — |
| Index cost per file | 2.14 KiB/file | — |
| Peak indexing RAM | 549.58 MiB | — |
| Indexing throughput (all files) | 1518 files/min | — |
