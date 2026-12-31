# Evaluation Report — Stage `B1-os-fair` (`public` · split `test`)

## 1. Retrieval Quality (Overall & Mandatory Slices)

| Slice | Queries | Recall@1 | Recall@5 | Recall@20 | MRR@10 | NDCG@5 | NDCG@10 |
| :--- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| **OVERALL** | 90 | 0.267 | 0.300 | 0.300 | 0.281 | 0.284 | 0.284 |
| **cross_lingual** | 15 | 0.067 | 0.133 | 0.133 | 0.083 | 0.095 | 0.095 |
| **opaque_name** | 51 | 0.137 | 0.157 | 0.157 | 0.147 | 0.150 | 0.150 |
| **scans_and_doc_photos** | 15 | 0.000 | 0.000 | 0.000 | 0.000 | 0.000 | 0.000 |
| **photos_visual** | 22 | 0.000 | 0.000 | 0.000 | 0.000 | 0.000 | 0.000 |
| **temporal_and_geo** | 15 | 0.133 | 0.200 | 0.200 | 0.167 | 0.168 | 0.168 |
| **exact_nav** | 15 | 0.933 | 0.933 | 0.933 | 0.933 | 0.933 | 0.933 |
| **scoped** | 0 | 0.000 | 0.000 | 0.000 | 0.000 | 0.000 | 0.000 |

## 2. Query Latency & System Cost

| Metric | Value | Target Budget |
| :--- | ---: | :--- |
| Warm `p50` latency | 536.45 ms | — |
| Warm `p95` latency | 696.46 ms | `< 120.00 ms` |
| Warm `p99` latency | 728.74 ms | — |
| Cold-Wake latency (1st query) | 440.81 ms | — |
| `phys_footprint` / Working Set RAM | 6.73 MiB | `<= 1331.20 MiB` (1.3 GB) |
| Resident incl. mmap'd model weights | 16.53 MiB | — |
| Corpus files | 3000 | — |
