# Evaluation Report — Stage `oracle-ceiling` (`public` · split `test`)

## 1. Retrieval Quality (Overall & Mandatory Slices)

| Slice | Queries | Recall@1 | Recall@5 | Recall@20 | MRR@10 | NDCG@5 | NDCG@10 |
| :--- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| **OVERALL** | 90 | 1.000 | 1.000 | 1.000 | 1.000 | 1.000 | 1.000 |
| **cross_lingual** | 15 | 1.000 | 1.000 | 1.000 | 1.000 | 1.000 | 1.000 |
| **opaque_name** | 51 | 1.000 | 1.000 | 1.000 | 1.000 | 1.000 | 1.000 |
| **scans_and_doc_photos** | 15 | 1.000 | 1.000 | 1.000 | 1.000 | 1.000 | 1.000 |
| **photos_visual** | 22 | 1.000 | 1.000 | 1.000 | 1.000 | 1.000 | 1.000 |
| **temporal_and_geo** | 15 | 1.000 | 1.000 | 1.000 | 1.000 | 1.000 | 1.000 |
| **exact_nav** | 15 | 1.000 | 1.000 | 1.000 | 1.000 | 1.000 | 1.000 |
| **scoped** | 0 | 0.000 | 0.000 | 0.000 | 0.000 | 0.000 | 0.000 |

## 2. Query Latency & System Cost

| Metric | Value | Target Budget |
| :--- | ---: | :--- |
| Warm `p50` latency | 0.00 ms | — |
| Warm `p95` latency | 0.00 ms | `< 120.00 ms` |
| Warm `p99` latency | 0.00 ms | — |
| Cold-Wake latency (1st query) | 0.00 ms | — |
| `phys_footprint` / Working Set RAM | 6.45 MiB | `<= 1331.20 MiB` (1.3 GB) |
| Resident incl. mmap'd model weights | 15.72 MiB | — |
| Corpus files | 3000 | — |
