# Evaluation Report — Stage `S5-no-calibration` (`public` · split `dev`)

## 1. Retrieval Quality (Overall & Mandatory Slices)

| Slice | Queries | Recall@1 | Recall@5 | Recall@20 | MRR@10 | NDCG@5 | NDCG@10 |
| :--- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| **OVERALL** | 30 | 0.433 | 0.800 | 0.800 | 0.559 | 0.612 | 0.612 |
| **cross_lingual** | 5 | 0.200 | 1.000 | 1.000 | 0.423 | 0.570 | 0.570 |
| **opaque_name** | 18 | 0.444 | 0.778 | 0.778 | 0.565 | 0.604 | 0.604 |
| **scans_and_doc_photos** | 5 | 0.800 | 1.000 | 1.000 | 0.850 | 0.886 | 0.886 |
| **photos_visual** | 8 | 0.250 | 0.625 | 0.625 | 0.396 | 0.422 | 0.422 |
| **temporal_and_geo** | 5 | 0.400 | 0.600 | 0.600 | 0.500 | 0.470 | 0.470 |
| **exact_nav** | 5 | 0.800 | 1.000 | 1.000 | 0.900 | 0.926 | 0.926 |
| **scoped** | 0 | 0.000 | 0.000 | 0.000 | 0.000 | 0.000 | 0.000 |

## 2. Query Latency & System Cost

| Metric | Value | Target Budget |
| :--- | ---: | :--- |
| Warm `p50` latency | 36.03 ms | — |
| Warm `p95` latency | 37.90 ms | `< 120.00 ms` |
| Warm `p99` latency | 38.98 ms | — |
| Cold-Wake latency (1st query) | 34.27 ms | — |
| `phys_footprint` / Working Set RAM | 1057.67 MiB | `<= 1331.20 MiB` (1.3 GB) |
| Resident incl. mmap'd model weights | 2013.14 MiB | — |
| Corpus files | 3000 | — |
| Index size on disk | 7.09 MiB | — |
| Index cost per file | 2.42 KiB/file | — |
| Peak indexing RAM | 477.52 MiB | — |
| Indexing throughput (all files) | 1508 files/min | — |
| Photo EXIF throughput | 1355 photos/min | — |
