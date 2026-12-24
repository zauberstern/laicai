# laicai's records as DuckDB tables

A DuckDB extension that reads a journal, and the settled history beside
it, where they lie. Nothing is exported and nothing is written.

```sh
cd extensions/duckdb
cargo build --release
python3 package.py target/release/liblaicai_duckdb.so laicai.duckdb_extension
duckdb -unsigned
```

```sql
LOAD 'laicai.duckdb_extension';

-- Is the journal whole, and which book does it replay to?
SELECT * FROM laicai.journal('books.journal');

-- What stands where, in whole numbers of each unit.
SELECT cell, unit, purpose, sum(balance) AS balance
FROM laicai.accounts('books.journal')
GROUP BY ALL ORDER BY ALL;

-- What was refused, and why.
SELECT id, debit, credit, amount, unit, refused
FROM laicai.transfers('books.journal')
WHERE refused IS NOT NULL;

-- What moved in March, in cents. `known` is when the book learned of it.
SELECT effective, sum(amount) AS cents
FROM laicai.postings('books.journal', history := 'history')
WHERE unit = 'EUR' AND effective BETWEEN DATE '2026-03-01' AND DATE '2026-03-31'
GROUP BY ALL ORDER BY ALL;
```

The tables live in a database in memory called `laicai`, so nothing is
saved into yours. A file of your own called `laicai.duckdb` would take
that name: open it as `ATTACH 'laicai.duckdb' AS books`. The commands
above are for Linux on x86-64; elsewhere give `package.py` the
platform's name as a third argument.

`balance` is credits less debits, as the book counts. `amount` is a
whole number: `decimals` says how many of its last digits follow the
decimal point (2 for euros, 6 for units of an instrument). Divide in a
`DECIMAL`, not with `/`, which gives a floating-point number.

Ask of files at rest, or of a replica's copy, when totals have to
meet: each table reads for itself, and a server may write in between.

`./check.sh` builds the extension, loads it into DuckDB and holds what
it says against `laicai check-journal` on the same files. It needs
Python with the `duckdb` package. `cargo test` needs neither.

Why this crate is not a member of the workspace, and what the tables
leave out: [decision 0040](../../docs/decisions/0040-records-as-tables.md).
