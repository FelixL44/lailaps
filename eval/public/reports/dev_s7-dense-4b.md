# Evaluation Report — Stage `S7-qwen3-4b-split-context` (`public` · split `dev`)

## 1. Retrieval Quality (Overall & Mandatory Slices)

| Slice | Queries | Recall@1 | Recall@5 | Recall@20 | MRR@10 | NDCG@5 | NDCG@10 |
| :--- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| **OVERALL** | 30 | 0.600 | 0.667 | 0.667 | 0.628 | 0.635 | 0.635 |
| **cross_lingual** | 5 | 0.800 | 0.800 | 0.800 | 0.800 | 0.793 | 0.793 |
| **opaque_name** | 18 | 0.500 | 0.556 | 0.556 | 0.528 | 0.535 | 0.535 |
| **scans_and_doc_photos** | 5 | 1.000 | 1.000 | 1.000 | 1.000 | 1.000 | 1.000 |
| **photos_visual** | 8 | 0.000 | 0.000 | 0.000 | 0.000 | 0.000 | 0.000 |
| **temporal_and_geo** | 5 | 0.400 | 0.400 | 0.400 | 0.400 | 0.393 | 0.393 |
| **exact_nav** | 5 | 0.600 | 0.800 | 0.800 | 0.667 | 0.700 | 0.700 |

## 2. Query Latency & System Cost

| Metric | Value | Target Budget |
| :--- | ---: | :--- |
| Warm `p50` latency | 187.96 ms | — |
| Warm `p95` latency | 210.27 ms | `< 120.00 ms` |
| Warm `p99` latency | 211.10 ms | — |
| Cold-Wake latency (1st query) | 148.84 ms | — |
| `phys_footprint` / Working Set RAM | 615.43 MiB | `<= 1331.20 MiB` (1.3 GB) |
| Corpus files | 3000 | — |
| Index size on disk | 10.85 MiB | — |
| Index cost per file | 5.14 KiB/file | — |
| Peak indexing RAM | 615.18 MiB | — |
| Indexing throughput (all files) | 166 files/min | — |
