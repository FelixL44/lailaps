# Evaluation Report — Stage `S1-dense-bge-m3` (`public` · split `dev`)

## 1. Retrieval Quality (Overall & Mandatory Slices)

| Slice | Queries | Recall@1 | Recall@5 | Recall@20 | MRR@10 | NDCG@5 | NDCG@10 |
| :--- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| **OVERALL** | 30 | 0.567 | 0.700 | 0.700 | 0.614 | 0.631 | 0.631 |
| **cross_lingual** | 5 | 0.800 | 1.000 | 1.000 | 0.900 | 0.904 | 0.904 |
| **opaque_name** | 18 | 0.500 | 0.556 | 0.556 | 0.519 | 0.528 | 0.528 |
| **scans_and_doc_photos** | 5 | 0.800 | 1.000 | 1.000 | 0.867 | 0.900 | 0.900 |
| **photos_visual** | 8 | 0.000 | 0.000 | 0.000 | 0.000 | 0.000 | 0.000 |
| **temporal_and_geo** | 5 | 0.400 | 0.400 | 0.400 | 0.400 | 0.393 | 0.393 |
| **exact_nav** | 5 | 0.400 | 0.800 | 0.800 | 0.517 | 0.586 | 0.586 |
| **scoped** | 0 | 0.000 | 0.000 | 0.000 | 0.000 | 0.000 | 0.000 |

## 2. Query Latency & System Cost

| Metric | Value | Target Budget |
| :--- | ---: | :--- |
| Warm `p50` latency | 7.22 ms | — |
| Warm `p95` latency | 12.84 ms | `< 120.00 ms` |
| Warm `p99` latency | 13.74 ms | — |
| Cold-Wake latency (1st query) | 11.67 ms | — |
| `phys_footprint` / Working Set RAM | 346.49 MiB | `<= 1331.20 MiB` (1.3 GB) |
| Resident incl. mmap'd model weights | 1133.02 MiB | — |
| Corpus files | 3000 | — |
| Index size on disk | 4.52 MiB | — |
| Index cost per file | 2.14 KiB/file | — |
| Peak indexing RAM | 346.21 MiB | — |
| Indexing throughput (all files) | 4566 files/min | — |
