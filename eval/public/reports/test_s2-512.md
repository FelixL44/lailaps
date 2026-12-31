# Evaluation Report — Stage `S2-dense-qwen3-512d` (`public` · split `test`)

## 1. Retrieval Quality (Overall & Mandatory Slices)

| Slice | Queries | Recall@1 | Recall@5 | Recall@20 | MRR@10 | NDCG@5 | NDCG@10 |
| :--- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| **OVERALL** | 90 | 0.667 | 0.711 | 0.722 | 0.688 | 0.692 | 0.695 |
| **cross_lingual** | 15 | 0.933 | 0.933 | 0.933 | 0.933 | 0.933 | 0.933 |
| **opaque_name** | 51 | 0.490 | 0.529 | 0.549 | 0.512 | 0.515 | 0.521 |
| **scans_and_doc_photos** | 15 | 0.733 | 0.867 | 0.933 | 0.807 | 0.817 | 0.838 |
| **photos_visual** | 22 | 0.000 | 0.000 | 0.000 | 0.000 | 0.000 | 0.000 |
| **temporal_and_geo** | 15 | 0.467 | 0.533 | 0.533 | 0.500 | 0.501 | 0.501 |
| **exact_nav** | 15 | 0.867 | 0.933 | 0.933 | 0.889 | 0.900 | 0.900 |
| **scoped** | 0 | 0.000 | 0.000 | 0.000 | 0.000 | 0.000 | 0.000 |

## 2. Query Latency & System Cost

| Metric | Value | Target Budget |
| :--- | ---: | :--- |
| Warm `p50` latency | 20.66 ms | — |
| Warm `p95` latency | 21.05 ms | `< 120.00 ms` |
| Warm `p99` latency | 21.11 ms | — |
| Cold-Wake latency (1st query) | 21.08 ms | — |
| `phys_footprint` / Working Set RAM | 487.38 MiB | `<= 1331.20 MiB` (1.3 GB) |
| Resident incl. mmap'd model weights | 1146.56 MiB | — |
| Corpus files | 3000 | — |
| Index size on disk | 2.41 MiB | — |
| Index cost per file | 1.14 KiB/file | — |
| Peak indexing RAM | 487.28 MiB | — |
| Indexing throughput (all files) | 2509 files/min | — |
