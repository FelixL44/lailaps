# Evaluation Report — Stage `B1-os-fair` (`public` · split `dev`)

## 1. Retrieval Quality (Overall & Mandatory Slices)

| Slice | Queries | Recall@1 | Recall@5 | Recall@20 | MRR@10 | NDCG@5 | NDCG@10 |
| :--- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| **OVERALL** | 30 | 0.200 | 0.200 | 0.200 | 0.200 | 0.200 | 0.200 |
| **cross_lingual** | 5 | 0.000 | 0.000 | 0.000 | 0.000 | 0.000 | 0.000 |
| **opaque_name** | 18 | 0.056 | 0.056 | 0.056 | 0.056 | 0.056 | 0.056 |
| **scans_and_doc_photos** | 5 | 0.000 | 0.000 | 0.000 | 0.000 | 0.000 | 0.000 |
| **photos_visual** | 8 | 0.000 | 0.000 | 0.000 | 0.000 | 0.000 | 0.000 |
| **temporal_and_geo** | 5 | 0.000 | 0.000 | 0.000 | 0.000 | 0.000 | 0.000 |
| **exact_nav** | 5 | 1.000 | 1.000 | 1.000 | 1.000 | 1.000 | 1.000 |

## 2. Query Latency & System Cost

| Metric | Value | Target Budget |
| :--- | ---: | :--- |
| Warm `p50` latency | 801.82 ms | — |
| Warm `p95` latency | 1140.68 ms | `< 120.00 ms` |
| Warm `p99` latency | 1319.94 ms | — |
| Cold-Wake latency (1st query) | 707.55 ms | — |
| `phys_footprint` / Working Set RAM | 7.28 MiB | `<= 1331.20 MiB` (1.3 GB) |
| Corpus files | 3000 | — |
