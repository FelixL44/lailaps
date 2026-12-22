# Evaluation Report — Stage `S6-routed-k5` (`screenshots` · split `dev`)

## 1. Retrieval Quality (Overall & Mandatory Slices)

| Slice | Queries | Recall@1 | Recall@5 | Recall@20 | MRR@10 | NDCG@5 | NDCG@10 |
| :--- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| **OVERALL** | 36 | 0.384 | 0.537 | 0.741 | 0.553 | 0.557 | 0.603 |
| **cross_lingual** | 0 | 0.000 | 0.000 | 0.000 | 0.000 | 0.000 | 0.000 |
| **opaque_name** | 0 | 0.000 | 0.000 | 0.000 | 0.000 | 0.000 | 0.000 |
| **scans_and_doc_photos** | 14 | 0.929 | 0.929 | 0.929 | 0.929 | 0.929 | 0.929 |
| **photos_visual** | 22 | 0.038 | 0.288 | 0.621 | 0.313 | 0.320 | 0.396 |
| **temporal_and_geo** | 0 | 0.000 | 0.000 | 0.000 | 0.000 | 0.000 | 0.000 |
| **exact_nav** | 0 | 0.000 | 0.000 | 0.000 | 0.000 | 0.000 | 0.000 |
| **scoped** | 0 | 0.000 | 0.000 | 0.000 | 0.000 | 0.000 | 0.000 |

## 2. Query Latency & System Cost

| Metric | Value | Target Budget |
| :--- | ---: | :--- |
| Warm `p50` latency | 75.21 ms | — |
| Warm `p95` latency | 205.36 ms | `< 120.00 ms` |
| Warm `p99` latency | 424.53 ms | — |
| Cold-Wake latency (1st query) | 492.30 ms | — |
| `phys_footprint` / Working Set RAM | 1185.71 MiB | `<= 1331.20 MiB` (1.3 GB) |
| Resident incl. mmap'd model weights | 1743.62 MiB | — |
| Corpus files | 460 | — |
| Index size on disk | 1.50 MiB | — |
| Index cost per file | 3.33 KiB/file | — |
| Peak indexing RAM | 1182.39 MiB | — |
| Indexing throughput (all files) | 1370 files/min | — |
| Photo EXIF throughput | 847 photos/min | — |
