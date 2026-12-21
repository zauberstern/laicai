#!/bin/sh
# laicai beside other engines, on public data.
#
#   scripts/real/bench.sh
#
# Downloads one quarter of the SEC's Form N-PORT filings and the PaySim
# transactions (about 720 MB, into target/realdata, never into the
# repository), prepares both, runs every engine and rewrites
# docs/bench/real.json and its charts. About an hour. Needs the duckdb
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

mkdir -p "$data/nport/prepared" "$data/paysim/prepared"
for table in FUND_REPORTED_HOLDING FUND_REPORTED_INFO; do
  fetch "trader298/sec-nport/resolve/main/$table/year=2025/quarter=2/data.parquet" "$data/nport/$table.parquet"
done
fetch "theman10/paysim/resolve/main/paysim.csv" "$data/paysim/paysim.csv"

(cd "$data/nport" && duckdb < "$here/scripts/real/prepare.sql")
python3 scripts/real/clients.py "$data/nport/prepared"
(cd "$data/paysim" && duckdb < "$here/scripts/real/paysim.sql")

uv run --quiet --with duckdb --with 'psycopg[binary]' scripts/real/run.py "$data/nport/prepared" 10
uv run --quiet --with 'psycopg[binary]' scripts/real/ledger.py "$data/paysim/prepared" 5
python3 scripts/real/report.py "$data/nport/prepared/results.json" "$data/paysim/prepared/results.json"
