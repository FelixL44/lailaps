# Evaluation Report — Stage `B0-os-raw` (`public` · split `test`)

## 1. Retrieval Quality (Overall & Mandatory Slices)

| Slice | Queries | Recall@1 | Recall@5 | Recall@20 | MRR@10 | NDCG@5 | NDCG@10 |
| :--- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| **OVERALL** | 90 | 0.156 | 0.156 | 0.156 | 0.156 | 0.156 | 0.156 |
| **cross_lingual** | 15 | 0.000 | 0.000 | 0.000 | 0.000 | 0.000 | 0.000 |
| **opaque_name** | 51 | 0.000 | 0.000 | 0.000 | 0.000 | 0.000 | 0.000 |
| **scans_and_doc_photos** | 15 | 0.000 | 0.000 | 0.000 | 0.000 | 0.000 | 0.000 |
| **photos_visual** | 22 | 0.000 | 0.000 | 0.000 | 0.000 | 0.000 | 0.000 |
| **temporal_and_geo** | 15 | 0.000 | 0.000 | 0.000 | 0.000 | 0.000 | 0.000 |
| **exact_nav** | 15 | 0.933 | 0.933 | 0.933 | 0.933 | 0.933 | 0.933 |
| **scoped** | 0 | 0.000 | 0.000 | 0.000 | 0.000 | 0.000 | 0.000 |

## 2. Query Latency & System Cost

| Metric | Value | Target Budget |
| :--- | ---: | :--- |
| Warm `p50` latency | 70.96 ms | — |
| Warm `p95` latency | 172.22 ms | `< 120.00 ms` |
| Warm `p99` latency | 194.59 ms | — |
| Cold-Wake latency (1st query) | 188.47 ms | — |
| `phys_footprint` / Working Set RAM | 6.53 MiB | `<= 1331.20 MiB` (1.3 GB) |
| Resident incl. mmap'd model weights | 15.91 MiB | — |
| Corpus files | 3000 | — |
