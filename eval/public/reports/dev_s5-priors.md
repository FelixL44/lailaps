# Evaluation Report — Stage `S5-priors-event-geo` (`public` · split `dev`)

## 1. Retrieval Quality (Overall & Mandatory Slices)

| Slice | Queries | Recall@1 | Recall@5 | Recall@20 | MRR@10 | NDCG@5 | NDCG@10 |
| :--- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| **OVERALL** | 30 | 0.733 | 0.967 | 0.967 | 0.833 | 0.859 | 0.859 |
| **cross_lingual** | 5 | 0.800 | 1.000 | 1.000 | 0.867 | 0.906 | 0.906 |
| **opaque_name** | 18 | 0.611 | 0.944 | 0.944 | 0.759 | 0.791 | 0.791 |
| **scans_and_doc_photos** | 5 | 0.600 | 0.800 | 0.800 | 0.700 | 0.726 | 0.726 |
| **photos_visual** | 8 | 0.500 | 1.000 | 1.000 | 0.708 | 0.747 | 0.747 |
| **temporal_and_geo** | 5 | 1.000 | 1.000 | 1.000 | 1.000 | 0.930 | 0.930 |
| **exact_nav** | 5 | 1.000 | 1.000 | 1.000 | 1.000 | 1.000 | 1.000 |
| **scoped** | 0 | 0.000 | 0.000 | 0.000 | 0.000 | 0.000 | 0.000 |

## 2. Query Latency & System Cost

| Metric | Value | Target Budget |
| :--- | ---: | :--- |
| Warm `p50` latency | 76.43 ms | — |
| Warm `p95` latency | 78.91 ms | `< 120.00 ms` |
| Warm `p99` latency | 81.83 ms | — |
| Cold-Wake latency (1st query) | 74.41 ms | — |
| `phys_footprint` / Working Set RAM | 1291.78 MiB | `<= 1331.20 MiB` (1.3 GB) |
| Resident incl. mmap'd model weights | 2311.08 MiB | — |
| Corpus files | 3000 | — |
| Index size on disk | 7.09 MiB | — |
| Index cost per file | 2.42 KiB/file | — |
| Peak indexing RAM | 1217.67 MiB | — |
| Indexing throughput (all files) | 1005 files/min | — |
| Photo EXIF throughput | 893 photos/min | — |
