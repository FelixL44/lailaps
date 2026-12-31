# Evaluation Report — Stage `B3-fulltext-bm25f` (`public` · split `test`)

## 1. Retrieval Quality (Overall & Mandatory Slices)

| Slice | Queries | Recall@1 | Recall@5 | Recall@20 | MRR@10 | NDCG@5 | NDCG@10 |
| :--- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| **OVERALL** | 90 | 0.411 | 0.444 | 0.456 | 0.430 | 0.431 | 0.434 |
| **cross_lingual** | 15 | 0.000 | 0.000 | 0.000 | 0.000 | 0.000 | 0.000 |
| **opaque_name** | 51 | 0.373 | 0.431 | 0.451 | 0.405 | 0.410 | 0.417 |
| **scans_and_doc_photos** | 15 | 0.533 | 0.600 | 0.667 | 0.578 | 0.575 | 0.599 |
| **photos_visual** | 22 | 0.136 | 0.227 | 0.227 | 0.182 | 0.195 | 0.195 |
| **temporal_and_geo** | 15 | 0.467 | 0.600 | 0.600 | 0.533 | 0.541 | 0.541 |
| **exact_nav** | 15 | 0.933 | 0.933 | 0.933 | 0.933 | 0.933 | 0.933 |
| **scoped** | 0 | 0.000 | 0.000 | 0.000 | 0.000 | 0.000 | 0.000 |

## 2. Query Latency & System Cost

| Metric | Value | Target Budget |
| :--- | ---: | :--- |
| Warm `p50` latency | 3.77 ms | — |
| Warm `p95` latency | 5.35 ms | `< 120.00 ms` |
| Warm `p99` latency | 5.59 ms | — |
| Cold-Wake latency (1st query) | 3.84 ms | — |
| `phys_footprint` / Working Set RAM | 139.52 MiB | `<= 1331.20 MiB` (1.3 GB) |
| Resident incl. mmap'd model weights | 304.14 MiB | — |
| Corpus files | 3000 | — |
| Index size on disk | 1.20 MiB | — |
| Index cost per file | 0.41 KiB/file | — |
| Peak indexing RAM | 138.61 MiB | — |
| Indexing throughput (all files) | 44222 files/min | — |
| Photo EXIF throughput | 12544 photos/min | — |
