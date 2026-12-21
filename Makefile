# One name for each thing you might want to check. `make verify` is the
# whole list; a change is done when it is green.

.PHONY: verify fmt lint arch test doc site sim gates audit bench demo reproduce

verify: fmt lint arch test doc site sim gates audit
	@echo "verify: every gate green"

fmt:    ## formatting
	cargo fmt --all --check

lint:   ## clippy must print nothing
	@out=$$(cargo clippy --workspace --all-targets --quiet 2>&1); \
	  if [ -n "$$out" ]; then echo "$$out"; exit 1; fi

arch:   ## crates depend on each other as the design says
	python3 scripts/arch.py

test:   ## unit, property and simulator tests
	cargo test --workspace --quiet

doc:    ## the API docs build without a warning
	RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps --quiet

site:   ## the browser's receipt checker, against the real server
	cargo build --release --quiet -p laicai
	node --test site/test/

sim:    ## a thousand seeds of the deterministic simulator
	cargo run --release --quiet -p laicai -- sim --seeds 1000

gates:  ## prove the gates above can fail
	python3 scripts/gates.py

audit:  ## known vulnerabilities in dependencies
	cargo audit --quiet

bench:  ## run every benchmark and rebuild docs/bench
	scripts/bench.sh

reproduce: ## two release builds in two places, byte for byte
	scripts/reproduce.sh

demo:   ## the whole thing, once, with commentary
	cargo run --quiet -p laicai -- demo
