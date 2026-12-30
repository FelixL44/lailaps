# Evaluation Report — Stage `S5-no-modality-gate` (`public` · split `dev`)

## 1. Retrieval Quality (Overall & Mandatory Slices)

| Slice | Queries | Recall@1 | Recall@5 | Recall@20 | MRR@10 | NDCG@5 | NDCG@10 |
| :--- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| **OVERALL** | 30 | 0.733 | 0.967 | 1.000 | 0.831 | 0.854 | 0.864 |
| **cross_lingual** | 5 | 0.800 | 1.000 | 1.000 | 0.900 | 0.928 | 0.928 |
| **opaque_name** | 18 | 0.611 | 0.944 | 1.000 | 0.747 | 0.776 | 0.793 |
| **scans_and_doc_photos** | 5 | 0.600 | 0.800 | 1.000 | 0.672 | 0.686 | 0.746 |
| **photos_visual** | 8 | 0.500 | 1.000 | 1.000 | 0.698 | 0.738 | 0.738 |
| **temporal_and_geo** | 5 | 1.000 | 1.000 | 1.000 | 1.000 | 0.930 | 0.930 |
| **exact_nav** | 5 | 1.000 | 1.000 | 1.000 | 1.000 | 1.000 | 1.000 |
| **scoped** | 0 | 0.000 | 0.000 | 0.000 | 0.000 | 0.000 | 0.000 |

## 2. Query Latency & System Cost

| Metric | Value | Target Budget |
| :--- | ---: | :--- |
| Warm `p50` latency | 36.13 ms | — |
| Warm `p95` latency | 38.36 ms | `< 120.00 ms` |
| Warm `p99` latency | 38.50 ms | — |
| Cold-Wake latency (1st query) | 33.84 ms | — |
| `phys_footprint` / Working Set RAM | 1057.67 MiB | `<= 1331.20 MiB` (1.3 GB) |
| Resident incl. mmap'd model weights | 2013.14 MiB | — |
| Corpus files | 3000 | — |
| Index size on disk | 7.09 MiB | — |
| Index cost per file | 2.42 KiB/file | — |
| Peak indexing RAM | 477.52 MiB | — |
| Indexing throughput (all files) | 1508 files/min | — |
| Photo EXIF throughput | 1355 photos/min | — |
