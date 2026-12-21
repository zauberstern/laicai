#!/bin/sh
# Runs every benchmark and rebuilds the report from what it measured.
#
#   scripts/bench.sh            the full suite, ten minutes or so
#   scripts/bench.sh report     only rebuild docs/bench from the last run
#
# Close the browser and the build first: numbers taken on a busy machine
# describe the busy machine.
set -eu
cd "$(dirname "$0")/.."

if [ "${1:-}" != report ]; then
  rm -rf target/criterion
  while read -r crate bench; do
    cargo bench --quiet -p "$crate" --bench "$bench" -- --warm-up-time 1 --measurement-time 3
  done <<'LIST'
laicai-core canon
laicai-book transfers
laicai-lens lookthrough
laicai-seal seal
laicai-flow decide
laicai-sim calls
LIST
  cargo run --quiet --release -p laicai-sim --example latency -- 200000 > target/latency.json
  python3 scripts/load_sweep.py > target/load.json
  python3 scripts/scale_sweep.py > target/scale.json
fi

python3 scripts/bench_report.py
