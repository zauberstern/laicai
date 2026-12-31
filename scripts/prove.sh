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
# laicai-flow is proved by cvc5 instead, on the path or where CVC5 says:
# https://github.com/cvc5/cvc5/releases, version 1.3.1.
set -eu
cd "$(dirname "$0")/.."

# Two solvers at a time: each can take a few gigabytes.
[ $# -gt 0 ] || set -- laicai-core laicai-book laicai-seal laicai-flow laicai-market
for crate; do
  if [ "$crate" = laicai-flow ]; then
    cargo test --locked -p laicai-flow --lib prove -- --ignored
    cargo test --locked -p laicai --test keys proved -- --ignored
    continue
  fi
  cargo kani -p "$crate" -j 2 --output-format terse
done
