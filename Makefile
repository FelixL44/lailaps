.PHONY: build dmg setup verify test verify-sandbox corpus-public eval-public eval-baselines eval-final eval-dense eval-hybrid eval-screenshots app

build:
	cargo build --release -p lailaps-cli

# Mac app: builds, signs and installs it. Quit it first, a running app would keep its old daemon.
app:
	@! pgrep -xq lailaps-app || { echo "Lailaps läuft noch. Bitte über das Symbol in der Menüleiste beenden."; exit 1; }
	crates/lailaps-app/macos/bundle.sh /Applications

# Mac download: target/dmg/Lailaps-<version>.dmg, signed and checked by Apple.
#   make dmg NOTARY_PROFILE=<profile from `xcrun notarytool store-credentials`>
dmg:
	NOTARY_PROFILE="$(NOTARY_PROFILE)" crates/lailaps-app/macos/dmg.sh

setup: build
	./target/release/lailaps setup

verify: build
	./target/release/lailaps setup --verify-only
	./target/release/lailaps verify --ephemeral-key

test:
	cargo test --workspace
	uv run --project eval --python 3.12 pytest -q eval/tests

verify-sandbox: build
	sandbox-exec -p '(version 1) (allow default) (deny network-outbound) (allow network-outbound (local unix-socket))' \
		./target/release/lailaps sandbox-selftest --expect-network-blocked

corpus-public:
	uv run --project eval --python 3.12 python eval/make_messy_corpus.py --target-files 3000

# FEL-204: the whole ladder B0-S7 plus leave-one-out on `dev`. S1, S6 and S7 need `lailaps setup --ceiling`
# (+5.6 GB) and are skipped without it.
eval-public: setup
	@test -d eval/public/corpus || uv run --project eval --python 3.12 python eval/make_messy_corpus.py --target-files 3000
	uv run --project eval --python 3.12 python eval/run_ladder.py

# FEL-204: the official run on the frozen `test` split. Once, on a final and committed system:
#   make eval-final CONFIRM_TEST_SPLIT=yes PERSONAL_CORPUS=~/Documents
# DATASETS=public leaves the personal set out. RESUME=1 only finishes a crashed run.
DATASETS ?= public personal
eval-final: build
	uv run --project eval --python 3.12 python eval/run_ladder.py --split test --datasets $(DATASETS) \
		--confirm "$(CONFIRM_TEST_SPLIT)" $(if $(PERSONAL_CORPUS),--personal-corpus "$(PERSONAL_CORPUS)") $(if $(RESUME),--resume)

eval-baselines: build
	@test -d eval/public/corpus || uv run --project eval --python 3.12 python eval/make_messy_corpus.py --target-files 3000
	./target/release/lailaps eval \
		--queries eval/public/queries.jsonl \
		--corpus eval/public/corpus \
		--stage oracle \
		--split dev \
		--out-md eval/public/reports/dev_oracle.md \
		--out-json eval/public/reports/dev_oracle.json
	./target/release/lailaps eval \
		--queries eval/public/queries.jsonl \
		--corpus eval/public/corpus \
		--stage b0 \
		--split dev \
		--out-md eval/public/reports/dev_b0.md \
		--out-json eval/public/reports/dev_b0.json
	./target/release/lailaps eval \
		--queries eval/public/queries.jsonl \
		--corpus eval/public/corpus \
		--stage b1 \
		--split dev \
		--out-md eval/public/reports/dev_b1.md \
		--out-json eval/public/reports/dev_b1.json
	./target/release/lailaps eval \
		--queries eval/public/queries.jsonl \
		--corpus eval/public/corpus \
		--stage b2 \
		--split dev \
		--out-md eval/public/reports/dev_b2.md \
		--out-json eval/public/reports/dev_b2.json
	./target/release/lailaps eval \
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


# FEL-200: S1–S3 dense text ablation (`s1` needs bge-m3 from `lailaps setup --ceiling`)
DENSE_STAGES := s1 s2-1024 s2-512 s3-doc-vector s3-split-context
eval-dense: build
	@test -d eval/public/corpus || uv run --project eval --python 3.12 python eval/make_messy_corpus.py --target-files 3000
	for s in $(DENSE_STAGES); do \
		./target/release/lailaps eval --queries eval/public/queries.jsonl --corpus eval/public/corpus \
			--stage $$s --split dev --out-md eval/public/reports/dev_$$s.md --out-json eval/public/reports/dev_$$s.json || exit 1; \
	done
	uv run --project eval --python 3.12 python eval/compare_reports.py \
		eval/public/reports/dev_b3.json $(foreach s,$(DENSE_STAGES),eval/public/reports/dev_$(s).json) \
		--out-md eval/public/reports/dev_dense_ablation_table.md

# FEL-201: S4 hybrid (B3 + Qwen3 + SigLIP 2) and S5 priors; calibration is fitted on `dev` only
HYBRID_STAGES := s4-rrf s4-calibrated s5-mtime s5-priors s6-rerank-k5 s6-rerank-k10 s6-rerank-k20 s6-routed-k5 s6-routed-k10
eval-hybrid: build
	@test -d eval/public/corpus || uv run --project eval --python 3.12 python eval/make_messy_corpus.py --target-files 3000
	for s in $(HYBRID_STAGES); do \
		./target/release/lailaps eval --queries eval/public/queries.jsonl --corpus eval/public/corpus \
			--stage $$s --split dev --out-md eval/public/reports/dev_$$s.md --out-json eval/public/reports/dev_$$s.json || exit 1; \
	done
	uv run --project eval --python 3.12 python eval/compare_reports.py \
		eval/public/reports/dev_b3.json eval/public/reports/dev_s3-split-context.json \
		$(foreach s,$(HYBRID_STAGES),eval/public/reports/dev_$(s).json) \
		--out-md eval/public/reports/dev_hybrid_ablation_table.md

# FEL-237: photos vs. chat screenshots, with the shipped calibration
eval-screenshots: build
	@test -d eval/public/screenshots/corpus || uv run --project eval --python 3.12 python eval/make_screenshot_corpus.py
	./target/release/lailaps eval --queries eval/public/screenshots/queries.jsonl --corpus eval/public/screenshots/corpus \
		--stage s5-priors --shipped-calibration --dataset-name screenshots \
		--out-md eval/public/reports/screenshots_s5-priors.md --out-json eval/public/reports/screenshots_s5-priors.json
