#!/bin/sh
# laicai beside other engines, on public data.
#
#   scripts/real/bench.sh
#
# Downloads one quarter of the SEC's Form N-PORT filings (into
# target/realdata, never into the repository), prepares it, runs every
# engine and rewrites docs/bench/real.json and its charts. The ledgers are
# raced by scripts/race/run.py. Under an hour. Needs the duckdb
# command line, a Postgres with initdb and pg_ctl on the path, and uv,
# which fetches the Python drivers.
set -eu
cd "$(dirname "$0")/../.."
here=$(pwd)
data=target/realdata
hub=https://huggingface.co/datasets

fetch() {
  [ -s "$2" ] || curl --fail --location --silent --show-error --output "$2" "$hub/$1"
}

mkdir -p "$data/nport/prepared"
for table in FUND_REPORTED_HOLDING FUND_REPORTED_INFO; do
  fetch "trader298/sec-nport/resolve/main/$table/year=2025/quarter=2/data.parquet" "$data/nport/$table.parquet"
done

(cd "$data/nport" && duckdb < "$here/scripts/real/prepare.sql")
python3 scripts/real/clients.py "$data/nport/prepared"

uv run --quiet --with duckdb --with 'psycopg[binary]' scripts/real/run.py "$data/nport/prepared" 10
python3 scripts/real/report.py "$data/nport/prepared/results.json"
