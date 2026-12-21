.PHONY: build setup verify test verify-sandbox corpus-public eval-public

build:
	cargo build --release -p indexer-cli

setup: build
	./target/release/indexer-pur setup

verify: build
	./target/release/indexer-pur setup --verify-only
	./target/release/indexer-pur verify --ephemeral-key

test:
	cargo test --workspace
	uv run --project eval --python 3.12 pytest -q eval/tests

verify-sandbox: build
	sandbox-exec -p '(version 1) (allow default) (deny network-outbound) (allow network-outbound (local unix-socket))' \
		./target/release/indexer-pur sandbox-selftest --expect-network-blocked

corpus-public:
	uv run --project eval --python 3.12 python eval/make_messy_corpus.py --target-files 3000

eval-public: build
	@test -d eval/public/corpus || uv run --project eval --python 3.12 python eval/make_messy_corpus.py --target-files 3000
	./target/release/indexer-pur eval \
		--queries eval/public/queries.jsonl \
		--corpus eval/public/corpus \
		--stage oracle \
		--split dev \
		--out-md eval/public/reports/dev_oracle.md \
		--out-json eval/public/reports/dev_oracle.json
	./target/release/indexer-pur eval \
		--queries eval/public/queries.jsonl \
		--corpus eval/public/corpus \
		--stage b0 \
		--split dev \
		--out-md eval/public/reports/dev_b0.md \
		--out-json eval/public/reports/dev_b0.json
	./target/release/indexer-pur eval \
		--queries eval/public/queries.jsonl \
		--corpus eval/public/corpus \
		--stage b1 \
		--split dev \
		--out-md eval/public/reports/dev_b1.md \
		--out-json eval/public/reports/dev_b1.json
	./target/release/indexer-pur eval \
		--queries eval/public/queries.jsonl \
		--corpus eval/public/corpus \
		--stage b2 \
		--split dev \
		--out-md eval/public/reports/dev_b2.md \
		--out-json eval/public/reports/dev_b2.json
	./target/release/indexer-pur eval \
		--queries eval/public/queries.jsonl \
		--corpus eval/public/corpus \
		--stage b3 \
		--split dev \
		--out-md eval/public/reports/dev_b3.md \
		--out-json eval/public/reports/dev_b3.json
	uv run --project eval --python 3.12 python eval/compare_reports.py \
		eval/public/reports/dev_b0.json \
		eval/public/reports/dev_b1.json \
		eval/public/reports/dev_b2.json \
		eval/public/reports/dev_b3.json \
		eval/public/reports/dev_oracle.json \
		--out-md eval/public/reports/dev_baselines_table.md
	uv run --project eval --python 3.12 python eval/make_spotcheck_sheet.py \
		--queries eval/public/queries.jsonl \
		--out-md eval/public/reports/spotlight_spotcheck_dev.md

