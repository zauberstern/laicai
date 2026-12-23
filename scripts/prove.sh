#!/bin/sh
# Runs the machine-checked proofs: every `#[kani::proof]` in the crates
# below, against the code it stands beside. A proof that no longer holds
# prints the inputs that break it.
#
#   scripts/prove.sh                    all of them, some minutes
#   scripts/prove.sh laicai-book        one crate
#
# Needs Kani, once: cargo install --locked kani-verifier@0.69.0
#                   cargo kani setup
set -eu
cd "$(dirname "$0")/.."

# Two solvers at a time: each can take a few gigabytes.
[ $# -gt 0 ] || set -- laicai-core laicai-book laicai-seal
for crate; do
  cargo kani -p "$crate" -j 2 --output-format terse
done
