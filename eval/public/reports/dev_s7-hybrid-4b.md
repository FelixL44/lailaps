# Evaluation Report — Stage `S7-hybrid-4b` (`public` · split `dev`)

## 1. Retrieval Quality (Overall & Mandatory Slices)

| Slice | Queries | Recall@1 | Recall@5 | Recall@20 | MRR@10 | NDCG@5 | NDCG@10 |
| :--- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| **OVERALL** | 30 | 0.800 | 1.000 | 1.000 | 0.883 | 0.902 | 0.902 |
| **cross_lingual** | 5 | 0.800 | 1.000 | 1.000 | 0.867 | 0.906 | 0.906 |
| **opaque_name** | 18 | 0.722 | 1.000 | 1.000 | 0.843 | 0.864 | 0.864 |
| **scans_and_doc_photos** | 5 | 1.000 | 1.000 | 1.000 | 1.000 | 1.000 | 1.000 |
| **photos_visual** | 8 | 0.500 | 1.000 | 1.000 | 0.708 | 0.740 | 0.740 |
| **temporal_and_geo** | 5 | 1.000 | 1.000 | 1.000 | 1.000 | 0.923 | 0.923 |
| **exact_nav** | 5 | 1.000 | 1.000 | 1.000 | 1.000 | 1.000 | 1.000 |

## 2. Query Latency & System Cost

| Metric | Value | Target Budget |
| :--- | ---: | :--- |
| Warm `p50` latency | 198.06 ms | — |
| Warm `p95` latency | 234.62 ms | `< 120.00 ms` |
| Warm `p99` latency | 248.19 ms | — |
| Cold-Wake latency (1st query) | 211.91 ms | — |
| `phys_footprint` / Working Set RAM | 1243.41 MiB | `<= 1331.20 MiB` (1.3 GB) |
| Corpus files | 3000 | — |
| Index size on disk | 13.41 MiB | — |
| Index cost per file | 4.58 KiB/file | — |
| Peak indexing RAM | 1327.49 MiB | — |
| Indexing throughput (all files) | 114 files/min | — |
| Photo EXIF throughput | 853 photos/min | — |
