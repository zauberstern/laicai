#!/usr/bin/env bash
# Simulator seeds, one process per core. A seed is a pure function of its
# number, so a thousand of them in parallel are the same thousand.
#
#   scripts/sim.sh 200          seeds 0 to 199
#   scripts/sim.sh 250 750      seeds 750 to 999, one CI shard's share
#
# LAICAI names another binary to run; the hook tests use that.
set -uo pipefail
cd "$(dirname "$0")/.."

count=${1:?usage: scripts/sim.sh <count> [first seed]}
first=${2:-0}
case "$count$first" in *[!0-9]*) echo "sim.sh wants whole numbers" >&2; exit 2 ;; esac
[ "$count" -gt 0 ] || { echo "sim.sh: no seeds asked for" >&2; exit 2; }

if [ -z "${LAICAI:-}" ]; then
  cargo build --release --locked --quiet -p laicai || exit 1
  LAICAI=target/release/laicai
fi

out=$(mktemp)
trap 'rm -f "$out"' EXIT
seq "$first" $((first + count - 1)) |
  xargs -P "$(getconf _NPROCESSORS_ONLN)" -I{} "$LAICAI" sim --seed {} > "$out" 2>&1
status=$?

# A seed that died without its summary line must not count as clean.
clean=$(grep -c '^1 seeds, .* 0 violations$' "$out")
if [ "$status" -ne 0 ] || [ "$clean" -ne "$count" ]; then
  grep -v ' 0 violations$' "$out" | head -40
  echo "$((count - clean)) of $count seeds failed; replay one with: laicai sim --seed <n>" >&2
  exit 1
fi
echo "$count seeds from $first, 0 violations"
