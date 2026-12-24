#!/usr/bin/env bash
# Builds the extension, loads it into DuckDB and holds what it says
# against what laicai says of the same files. Needs Python with the
# `duckdb` package (pip install duckdb) and a built `laicai`.
#
#   extensions/duckdb/check.sh
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
root=$(cd "$here/../.." && pwd)
laicai="$root/target/release/laicai"
[ -x "$laicai" ] || (cd "$root" && cargo build --release -p laicai)
(cd "$here" && cargo build --release)
dir=$(mktemp -d)
trap 'rm -rf "$dir"' EXIT
python3 "$here/package.py" "$here/target/release/liblaicai_duckdb.so" "$dir/laicai.duckdb_extension"

# A server's own files: the example office, one question asked.
token=$("$laicai" token --cell 1 --demo-keys 2>/dev/null | head -1)
printf '%s\n' '{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"nav","arguments":{}}}' |
    "$laicai" serve --demo-keys --office "$root/examples/office.json" --token "$token" \
        --archive "$dir/answers.log" --journal "$dir/books.journal" >/dev/null 2>&1
"$laicai" check-journal "$dir/books.journal" >"$dir/said"
before=$(sha256sum "$dir/books.journal")

python3 - "$dir" <<'PY'
import re, sys
import duckdb

dir = sys.argv[1]
journal = f"{dir}/books.journal"
db = duckdb.connect(config={"allow_unsigned_extensions": "true"})
db.sql(f"LOAD '{dir}/laicai.duckdb_extension'")
said = open(f"{dir}/said").read()
commands, accounts, postings = map(int, re.search(r"(\d+) commands, (\d+) accounts, (\d+) postings", said).groups())
state = re.search(r"state (\w+)", said).group(1)

row = db.sql(f"SELECT commands, accounts, postings, holds, state FROM laicai_journal('{journal}')").fetchall()[0]
assert row == (commands, accounts, postings, True, state), (row, said)
count = lambda table: db.sql(f"SELECT count(*) FROM {table}('{journal}')").fetchall()[0][0]
assert count("laicai_accounts") == accounts
assert count("laicai_postings") == postings
# Double entry, in SQL: on every ledger what was debited was credited.
uneven = db.sql(f"""
    SELECT ledger FROM laicai_accounts('{journal}')
    GROUP BY ledger HAVING sum(debits_posted) <> sum(credits_posted)""").fetchall()
assert uneven == [], uneven
# And each account's total is the sum of its postings.
off = db.sql(f"""
    SELECT a.id FROM laicai_accounts('{journal}') a
    LEFT JOIN laicai_postings('{journal}') p ON p.credit = a.id
    GROUP BY a.id, a.credits_posted HAVING coalesce(sum(p.amount), 0) <> a.credits_posted""").fetchall()
assert off == [], off
types = {r[0]: r[1] for r in db.sql(f"DESCRIBE SELECT * FROM laicai_transfers('{journal}')").fetchall()}
assert types["amount"] == "HUGEINT" and types["id"] == "UHUGEINT" and types["effective"] == "DATE", types
print(f"{commands} commands, {accounts} accounts, {postings} postings; state {state[:16]}…: DuckDB and laicai agree")
print(db.sql(f"""
    SELECT unit, purpose, count(*) AS accounts, sum(balance) AS balance
    FROM laicai_accounts('{journal}') WHERE balance <> 0
    GROUP BY ALL ORDER BY ALL LIMIT 8"""))
PY
[ "$before" = "$(sha256sum "$dir/books.journal")" ] || { echo "the journal was changed" >&2; exit 1; }
echo "the journal is as it was"
