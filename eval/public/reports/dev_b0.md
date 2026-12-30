# Evaluation Report — Stage `B0-os-raw` (`public` · split `dev`)

## 1. Retrieval Quality (Overall & Mandatory Slices)

| Slice | Queries | Recall@1 | Recall@5 | Recall@20 | MRR@10 | NDCG@5 | NDCG@10 |
| :--- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| **OVERALL** | 30 | 0.167 | 0.167 | 0.167 | 0.167 | 0.167 | 0.167 |
| **cross_lingual** | 5 | 0.000 | 0.000 | 0.000 | 0.000 | 0.000 | 0.000 |
| **opaque_name** | 18 | 0.000 | 0.000 | 0.000 | 0.000 | 0.000 | 0.000 |
| **scans_and_doc_photos** | 5 | 0.000 | 0.000 | 0.000 | 0.000 | 0.000 | 0.000 |
| **photos_visual** | 8 | 0.000 | 0.000 | 0.000 | 0.000 | 0.000 | 0.000 |
| **temporal_and_geo** | 5 | 0.000 | 0.000 | 0.000 | 0.000 | 0.000 | 0.000 |
| **exact_nav** | 5 | 1.000 | 1.000 | 1.000 | 1.000 | 1.000 | 1.000 |
| **scoped** | 0 | 0.000 | 0.000 | 0.000 | 0.000 | 0.000 | 0.000 |

## 2. Query Latency & System Cost

| Metric | Value | Target Budget |
| :--- | ---: | :--- |
| Warm `p50` latency | 113.88 ms | — |
| Warm `p95` latency | 321.55 ms | `< 120.00 ms` |
| Warm `p99` latency | 424.41 ms | — |
| Cold-Wake latency (1st query) | 358.09 ms | — |
| `phys_footprint` / Working Set RAM | 8.27 MiB | `<= 1331.20 MiB` (1.3 GB) |
| Resident incl. mmap'd model weights | 17.50 MiB | — |
| Corpus files | 3000 | — |
