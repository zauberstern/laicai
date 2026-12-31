#!/bin/sh
# Runs the machine-checked proofs: every `#[kani::proof]` in the crates
# below, against the code it stands beside. A proof that no longer holds
# prints the inputs that break it.
#
#   scripts/prove.sh                    all of them, half an hour
#   scripts/prove.sh laicai-book        one crate
#
# Needs Kani, once: cargo install --locked kani-verifier@0.69.0
#                   cargo kani setup
set -eu
cd "$(dirname "$0")/.."

# Two solvers at a time: each can take a few gigabytes.
[ $# -gt 0 ] || set -- laicai-core laicai-book laicai-seal laicai-market
for crate; do
  # The order book's each take most of a small machine's memory.
  [ "$crate" = laicai-market ] && jobs=1 || jobs=2
  cargo kani -p "$crate" -j "$jobs" --output-format terse
done
