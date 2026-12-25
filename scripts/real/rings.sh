#!/bin/sh
# Funds that hold each other, on every quarter of public filings there is.
#
#   scripts/real/rings.sh          two quarters, and rings planted in one
#   scripts/real/rings.sh all      exactness on all twenty-eight first
#
# Downloads the SEC's Form N-PORT filings (into target/realdata, never into
# the repository), prepares them, holds laicai's lines to a second program,
# races four engines and rewrites docs/bench/rings.json. A quarter is about
# 200 MB; two take an hour, most of it the engines on the longest rings,
# and `all` some minutes more and 6 GB. Needs the duckdb command line, a
# Postgres with initdb and pg_ctl on the path, and uv.
set -eu
cd "$(dirname "$0")/../.."
here=$(pwd)
data=$here/target/realdata/rings
hub=https://huggingface.co/datasets/trader298/sec-nport/resolve/main
run() { uv run --quiet --with duckdb --with 'psycopg[binary]' --with scipy scripts/real/rings.py "$@"; }

quarter() {
  at=$data/$1q$2
  mkdir -p "$at/prepared"
  for table in FUND_REPORTED_HOLDING FUND_REPORTED_INFO; do
    [ -s "$at/$table.parquet" ] ||
      curl --fail --location --silent --show-error --output "$at/$table.parquet" \
        "$hub/$table/year=$1/quarter=$2/data.parquet"
  done
  [ -s "$at/prepared/edges.tsv" ] || (cd "$at" && duckdb < "$here/scripts/real/prepare.sql")
}

quarter 2025 2
quarter 2026 3
if [ "${1:-}" = all ]; then
  quarter 2019 4
  for year in 2020 2021 2022 2023 2024 2025; do
    for q in 1 2 3 4; do quarter $year $q; done
  done
  quarter 2026 1
  quarter 2026 2
fi
for at in "$data"/20*; do run exact "$at/prepared"; done

for size in 2 3 10 30 100 300; do
  run plant "$data/2025q2/prepared" "$data/planted/ring-$size" $size
done
# Beyond a hundred funds the second program takes more than half an hour.
for size in 2 3 10 30 100; do run exact "$data/planted/ring-$size"; done
run race "$data/real.json" 10 "$data/2025q2/prepared" "$data/2026q3/prepared"
run race "$data/planted.json" 10 "$data"/planted/ring-2 "$data"/planted/ring-3 \
  "$data"/planted/ring-10 "$data"/planted/ring-30 "$data"/planted/ring-100 "$data"/planted/ring-300
run error "$data/2025q2/prepared" "$data/2026q3/prepared"
run correct "$data/2025q2/prepared" 200 20251225
run report "$data/real.json" "$data/planted.json"
