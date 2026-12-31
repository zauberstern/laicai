#!/usr/bin/env bash
# Every reader of outside bytes under a fuzzer, for a minute or for as many
# seconds as you say: scripts/fuzz.sh 3600
#
# Or the simulator: scripts/fuzz.sh 3600 runs. Each input is then a tape with
# every choice of one run on it, and the fuzzer keeps those that reach
# something new. `laicai sim --tape <file>` plays one that broke a promise, and
# `cargo +nightly fuzz tmin --fuzz-dir extensions/fuzz -s none runs <file>`
# makes it shorter.
#
# With the readers it starts from the files in examples/ and the golden files, keeps what it
# learns in extensions/fuzz/corpus, and says which input broke what. Put
# that input in crates/laicai-sim/tests/strangers.rs before you fix it.
set -euo pipefail
cd "$(dirname "$0")/.."

seconds=${1:-60}
cargo fuzz --version >/dev/null 2>&1 || {
  echo "fuzz: needs cargo-fuzz and a nightly compiler:" >&2
  echo "  rustup toolchain install nightly && cargo install cargo-fuzz" >&2
  exit 1
}

if [ "${2:-strangers}" = runs ]; then
  corpus=extensions/fuzz/corpus/runs
  mkdir -p "$corpus"
  for ((n = 0; n < 64; n++)); do
    head -c 3000 /dev/urandom > "$corpus/seed-$n"
  done
  # Long tapes, since what takes days to go wrong is not in a short one.
  # Nothing here is unsafe, and without the sanitizer it is three times as fast.
  exec cargo +nightly fuzz run --fuzz-dir extensions/fuzz -s none runs "$corpus" -- \
    -max_total_time="$seconds" -max_len=4000 -len_control=0 -timeout=60 -print_final_stats=1
fi

corpus=extensions/fuzz/corpus/strangers
mkdir -p "$corpus"
readers=$(sed -n '/READERS: /,/^\];/p' crates/laicai-sim/tests/strangers/readers.rs | grep -cE '^ *\("')
n=0
for file in examples/*.json* examples/inbox/* examples/iso20022/* examples/recheck/* \
            crates/laicai-flow/policies/default.cedar \
            crates/laicai-book/tests/golden/* crates/laicai-seal/tests/golden/* \
            crates/laicai-sim/tests/golden/*; do
  for ((reader = 0; reader < readers; reader++)); do
    { printf "\\x$(printf %02x "$reader")"; head -c 4000 "$file"; } > "$corpus/seed-$n-$reader"
  done
  n=$((n + 1))
done

exec cargo +nightly fuzz run --fuzz-dir extensions/fuzz strangers "$corpus" -- \
  -max_total_time="$seconds" -max_len=8192 -timeout=10 -print_final_stats=1
