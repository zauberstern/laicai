#!/bin/sh
# Ten people ask one real server at once, which is killed every third of a
# second or so, and one order of one book has to explain all they were told:
# crates/laicai/tests/crowd.rs. Files, settled history in files of its own,
# and two machines of which one is lost each time, one after another.
#
#   scripts/crowd.sh 600      ten minutes of each, on seeds from 1 on
#   scripts/crowd.sh 60 500   a minute of each, from seed 500 on
set -eu
cd "$(dirname "$0")/.."
LAICAI_CROWD_SECONDS=${1:-60} LAICAI_CROWD_SEED=${2:-1} \
  cargo test --release --locked -p laicai --test crowd -- --nocapture --test-threads 1
