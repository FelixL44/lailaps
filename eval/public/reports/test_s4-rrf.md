# Evaluation Report — Stage `S4-hybrid-rrf` (`public` · split `test`)

## 1. Retrieval Quality (Overall & Mandatory Slices)

| Slice | Queries | Recall@1 | Recall@5 | Recall@20 | MRR@10 | NDCG@5 | NDCG@10 |
| :--- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| **OVERALL** | 90 | 0.533 | 0.844 | 0.978 | 0.657 | 0.693 | 0.727 |
| **cross_lingual** | 15 | 0.133 | 0.867 | 0.933 | 0.397 | 0.505 | 0.529 |
| **opaque_name** | 51 | 0.510 | 0.824 | 1.000 | 0.641 | 0.674 | 0.726 |
| **scans_and_doc_photos** | 15 | 0.867 | 1.000 | 1.000 | 0.906 | 0.929 | 0.929 |
| **photos_visual** | 22 | 0.227 | 0.591 | 1.000 | 0.401 | 0.420 | 0.540 |
| **temporal_and_geo** | 15 | 0.600 | 0.733 | 0.933 | 0.650 | 0.670 | 0.670 |
| **exact_nav** | 15 | 0.933 | 1.000 | 1.000 | 0.967 | 0.975 | 0.975 |
| **scoped** | 0 | 0.000 | 0.000 | 0.000 | 0.000 | 0.000 | 0.000 |

## 2. Query Latency & System Cost

| Metric | Value | Target Budget |
| :--- | ---: | :--- |
| Warm `p50` latency | 30.90 ms | — |
| Warm `p95` latency | 33.03 ms | `< 120.00 ms` |
| Warm `p99` latency | 33.71 ms | — |
| Cold-Wake latency (1st query) | 1946.91 ms | — |
| `phys_footprint` / Working Set RAM | 1052.00 MiB | `<= 1331.20 MiB` (1.3 GB) |
| Resident incl. mmap'd model weights | 1982.53 MiB | — |
| Corpus files | 3000 | — |
| Index size on disk | 7.09 MiB | — |
| Index cost per file | 2.42 KiB/file | — |
| Peak indexing RAM | 498.83 MiB | — |
| Indexing throughput (all files) | 1510 files/min | — |
| Photo EXIF throughput | 1358 photos/min | — |
