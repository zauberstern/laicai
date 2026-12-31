# One name for each thing you might want to check. `make verify` is the
# whole list; a change is done when it is green.

.PHONY: verify quick fmt lint arch test hooks doc site sim gates audit bench demo reproduce tables gym fuzz crowd

verify: fmt lint arch hooks test doc site sim gates audit
	@echo "verify: every gate green"

quick: fmt lint arch hooks test ## the loop while working; leaves out the long sim
	@scripts/sim.sh 40

fmt:    ## formatting
	cargo fmt --all --check

lint:   ## clippy must print nothing
	@out=$$(cargo clippy --workspace --all-targets --quiet 2>&1); \
	  if [ -n "$$out" ]; then echo "$$out"; exit 1; fi

arch:   ## crates depend on each other as the design says
	python3 scripts/arch.py

test:   ## unit, property and simulator tests
	cargo test --workspace --quiet

hooks:  ## the agent hooks and sim.sh object when they should
	python3 scripts/test_hooks.py

doc:    ## the API docs build without a warning
	RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps --quiet

site:   ## the browser's receipt checker, against the real server
	cargo build --release --quiet -p laicai
	node --test site/test/*.test.mjs

tables: ## the DuckDB extension, a crate outside the workspace; not part of verify
	cd extensions/duckdb && cargo fmt --check
	@cd extensions/duckdb && out=$$(cargo clippy --all-targets --quiet 2>&1); \
	  if [ -n "$$out" ]; then echo "$$out"; exit 1; fi
	cd extensions/duckdb && cargo test --quiet

gym:    ## the Python side of `laicai gym`; not part of verify. PYTHON names an interpreter with pytest and numpy
	cargo build --release --quiet -p laicai
	cd extensions/gym && LAICAI=$(CURDIR)/target/release/laicai PYTHONPATH=. $(or $(PYTHON),python3) -m pytest -q tests

crowd:  ## many people at one server that keeps being killed, for SECONDS; a short run is part of test
	scripts/crowd.sh $(or $(SECONDS),60)

fuzz:   ## a fuzzer for SECONDS, on every reader of outside bytes or, with TARGET=runs, the simulator; not part of verify
	scripts/fuzz.sh $(or $(SECONDS),60) $(or $(TARGET),strangers)

sim:    ## a thousand seeds of the deterministic simulator
	scripts/sim.sh 1000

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
