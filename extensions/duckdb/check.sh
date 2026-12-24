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
(cd "$root" && cargo build --release --quiet -p laicai)
(cd "$here" && cargo build --release --quiet --examples && cargo build --release --quiet)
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
# And a made-up book large enough to have settled history on the disk.
mkdir "$dir/large"
"$here/target/release/examples/fixture" "$dir/large" 80000 >/dev/null
large=$(cd "$dir/large" && find . -type f -exec sha256sum {} + | sort | sha256sum)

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

row = db.sql(f"SELECT commands, accounts, postings, holds, state FROM laicai.journal('{journal}')").fetchall()[0]
assert row == (commands, accounts, postings, True, state), (row, said)
count = lambda table: db.sql(f"SELECT count(*) FROM {table}('{journal}')").fetchall()[0][0]
assert count("laicai.accounts") == accounts
assert count("laicai.postings") == postings
# Double entry, in SQL: on every ledger what was debited was credited.
uneven = db.sql(f"""
    SELECT ledger FROM laicai.accounts('{journal}')
    GROUP BY ledger HAVING sum(debits_posted) <> sum(credits_posted)""").fetchall()
assert uneven == [], uneven
# And each account's total is the sum of its postings.
off = db.sql(f"""
    SELECT a.id FROM laicai.accounts('{journal}') a
    LEFT JOIN laicai.postings('{journal}') p ON p.credit = a.id
    GROUP BY a.id, a.credits_posted HAVING coalesce(sum(p.amount), 0) <> a.credits_posted""").fetchall()
assert off == [], off
types = {r[0]: r[1] for r in db.sql(f"DESCRIBE SELECT * FROM laicai.transfers('{journal}')").fetchall()}
assert types["amount"] == "HUGEINT" and types["id"] == "UHUGEINT" and types["effective"] == "DATE", types
# One odd row does not take a table with it: nothing here fails to cast.
db.sql(f"SELECT * FROM laicai.transfers('{journal}')").fetchall()

# Settled history, read from its pages: the same rows as from the
# journal alone, more of them than DuckDB takes at a time.
big, history = f"{dir}/large/books.journal", f"{dir}/large/history"
plain = f"laicai.postings('{big}')"
paged = f"laicai.postings('{big}', history := '{history}')"
one = lambda query: db.sql(query).fetchall()[0][0]
assert one(f"SELECT count(*) FROM {paged}") == 80002
assert one(f"SELECT count(*) FROM {plain}") == 80002
assert one(f"SELECT count(*) FROM ((SELECT * FROM {plain} EXCEPT SELECT * FROM {paged}) UNION ALL (SELECT * FROM {paged} EXCEPT SELECT * FROM {plain}))") == 0
assert one(f"SELECT count(DISTINCT transfer) FROM {paged}") == 80002
total = one(f"SELECT sum(amount) FROM {paged} WHERE credit = 3")
assert isinstance(total, int), type(total)
assert total == one(f"SELECT credits_posted FROM laicai.accounts('{big}') WHERE id = 3")
assert one(f"SELECT count(*) FROM laicai.transfers('{big}') WHERE refused IS NOT NULL") == 1

# Loading leaves nothing behind in a database, and works in one that
# is opened to be read only.
kept = f"{dir}/kept.duckdb"
duckdb.connect(kept).sql("CREATE TABLE notes AS SELECT 1 AS n")
config = {"allow_unsigned_extensions": "true"}
reading = duckdb.connect(kept, read_only=True, config=config)
reading.sql(f"LOAD '{dir}/laicai.duckdb_extension'")
assert reading.sql(f"SELECT commands FROM laicai.journal('{journal}')").fetchall()[0][0] == commands
reading.close()
writing = duckdb.connect(kept, config=config)
writing.sql(f"LOAD '{dir}/laicai.duckdb_extension'")
writing.close()
after = duckdb.connect(kept, read_only=True)
left = after.sql("SELECT count(*) FROM duckdb_functions() WHERE function_name IN ('journal', 'accounts', 'transfers', 'postings') OR function_name LIKE 'laicai%'").fetchall()[0][0]
assert left == 0, left

# A database of the user's own called laicai is not written into: the
# extension says so and does not load.
mine = f"{dir}/laicai.duckdb"
duckdb.connect(mine).sql("CREATE TABLE notes AS SELECT 1 AS n")
own = duckdb.connect(mine, config=config)
try:
    own.sql(f"LOAD '{dir}/laicai.duckdb_extension'")
    raise SystemExit("loaded into a database called laicai")
except duckdb.Error as refusal:
    assert "a database of yours has that name" in str(refusal), refusal
own.close()
again = duckdb.connect(mine, read_only=True)
assert again.sql("SELECT count(*) FROM duckdb_functions() WHERE function_name IN ('journal', 'accounts', 'transfers', 'postings')").fetchall()[0][0] == 0
again.close()
# Every column can be asked for by its bare name.
for table, columns in db.sql("SELECT 1").fetchall() and [
    ("journal", "commands, accounts, postings, clock, torn_bytes, holds, state"),
    ("accounts", "id, cell, ledger, unit, decimals, code, purpose, debits_pending, debits_posted, credits_pending, credits_posted, balance, opened"),
    ("transfers", "command, asked_at, id, debit, credit, amount, ledger, unit, decimals, code, purpose, effective, pending_id, linked, pending, post_pending, void_pending, timeout, user_data, refused"),
    ("postings", "transfer, debit, credit, amount, unit, decimals, effective, known"),
]:
    db.sql(f"SELECT {columns} FROM laicai.{table}('{journal}')").fetchall()

print(f"{commands} commands, {accounts} accounts, {postings} postings; state {state[:16]}…: DuckDB and laicai agree")
print(db.sql(f"""
    SELECT unit, purpose, count(*) AS accounts, sum(balance) AS balance
    FROM laicai.accounts('{journal}') WHERE balance <> 0
    GROUP BY ALL ORDER BY ALL LIMIT 8"""))
PY
[ "$before" = "$(sha256sum "$dir/books.journal")" ] || { echo "the journal was changed" >&2; exit 1; }
[ "$large" = "$(cd "$dir/large" && find . -type f -exec sha256sum {} + | sort | sha256sum)" ] ||
    { echo "the large book's files were changed" >&2; exit 1; }
echo "the journal and the history directory are as they were"
