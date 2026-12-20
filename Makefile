.PHONY: build setup verify test verify-sandbox

build:
	cargo build --release -p indexer-cli

setup: build
	./target/release/indexer-pur setup

verify: build
	./target/release/indexer-pur setup --verify-only
	./target/release/indexer-pur verify --ephemeral-key

test:
	cargo test --workspace

verify-sandbox: build
	sandbox-exec -p '(version 1) (allow default) (deny network-outbound) (allow network-outbound (local unix-socket))' \
		./target/release/indexer-pur sandbox-selftest --expect-network-blocked
