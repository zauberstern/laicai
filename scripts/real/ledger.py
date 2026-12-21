#!/usr/bin/env python3
"""Posts the same six million transfers to three ledgers, durably.

    uv run --with 'psycopg[binary]' scripts/real/ledger.py <dir> [rounds]

`<dir>` holds what paysim.sql wrote. Each ledger opens nine million
accounts, then takes the transfers in batches of 8,190, and may not
acknowledge a batch until it is on the disk: laicai's journal, SQLite's
write-ahead log with `fullfsync`, Postgres with `fsync_writethrough`, all
three of which end in the same F_FULLFSYNC on this machine. A transfer is
a row that can be found again by its number and two balances moved.
Opening the accounts is not timed. Rounds are interleaved and the first
is thrown away. Writes `<dir>/results.json` and holds each ledger's
balances to laicai's.
"""

import json
import os
import pathlib
import sqlite3
import subprocess
import sys
import time

import psycopg

ROOT = pathlib.Path(__file__).resolve().parent.parent.parent
PORT = 54330
BATCH = 8_190
PLAIN = dict(os.environ, LC_ALL="C")


def batches(directory):
    batch = []
    with open(directory / "transfers.tsv", encoding="utf-8") as lines:
        for number, line in enumerate(lines, 1):
            debit, credit, cents = line.split("\t")
            batch.append((number, int(debit), int(credit), int(cents)))
            if len(batch) == BATCH:
                yield batch
                batch = []
    if batch:
        yield batch


class Sqlite:
    name = "SQLite"

    def __init__(self, directory, accounts):
        self.path, self.accounts = directory / "sqlite.db", accounts
        self.version = sqlite3.sqlite_version

    def open(self):
        for suffix in ("", "-wal", "-shm"):
            pathlib.Path(f"{self.path}{suffix}").unlink(missing_ok=True)
        self.db = sqlite3.connect(self.path, isolation_level=None)
        for pragma in ("journal_mode=wal", "synchronous=full", "fullfsync=on", "cache_size=-2000000"):
            self.db.execute(f"pragma {pragma}")
        self.db.execute("create table account (id integer primary key, debits integer, credits integer)")
        self.db.execute("create table transfer (id integer primary key, debit integer, credit integer, cents integer)")
        self.db.execute("begin")
        self.db.executemany("insert into account values (?, 0, 0)", ((i,) for i in range(1, self.accounts + 1)))
        self.db.execute("commit")

    def post(self, batch):
        self.db.execute("begin")
        self.db.executemany("insert into transfer values (?, ?, ?, ?)", batch)
        self.db.executemany("update account set debits = debits + ? where id = ?", ((t[3], t[1]) for t in batch))
        self.db.executemany("update account set credits = credits + ? where id = ?", ((t[3], t[2]) for t in batch))
        self.db.execute("commit")

    def balances(self, ids):
        return {i: self.db.execute("select credits - debits from account where id = ?", (i,)).fetchone()[0] for i in ids}

    def close(self):
        self.db.close()

    def stop(self):
        pass


class Postgres:
    name = "PostgreSQL"

    def __init__(self, directory, accounts):
        self.accounts, self.data = accounts, directory / "pg"
        if not self.data.exists():
            subprocess.run(
                ["initdb", "-D", self.data, "-A", "trust", "-U", "bench", "--locale=C", "--encoding=UTF8"],
                check=True,
                capture_output=True,
                env=PLAIN,
            )
        options = (
            f"-p {PORT} -k {directory} -c listen_addresses='' -c shared_buffers=2GB "
            "-c wal_sync_method=fsync_writethrough -c synchronous_commit=on -c max_wal_size=16GB"
        )
        subprocess.run(
            ["pg_ctl", "-D", self.data, "-o", options, "-l", directory / "pg.log", "-w", "start"],
            check=True,
            capture_output=True,
            env=PLAIN,
        )
        self.db = psycopg.connect(host=str(directory), port=PORT, user="bench", dbname="postgres", autocommit=True)
        self.version = self.db.execute("show server_version").fetchone()[0]

    def open(self):
        self.db.execute("drop table if exists account, transfer")
        self.db.execute("create table account (id bigint primary key, debits bigint not null, credits bigint not null)")
        self.db.execute("create table transfer (id bigint primary key, debit bigint, credit bigint, cents bigint)")
        self.db.execute("insert into account select i, 0, 0 from generate_series(1, %s) as i", (self.accounts,))
        self.db.execute("vacuum analyze account")

    def post(self, batch):
        columns = [list(column) for column in zip(*batch)]
        with self.db.transaction():
            self.db.execute(
                "insert into transfer select * from unnest(%s::bigint[], %s::bigint[], %s::bigint[], %s::bigint[])",
                columns,
                prepare=True,
            )
            for side, column in (("debits", 1), ("credits", 2)):
                self.db.execute(
                    f"update account set {side} = {side} + moved.cents from "
                    "(select id, sum(cents) as cents from unnest(%s::bigint[], %s::bigint[]) as t(id, cents) group by id) moved "
                    "where account.id = moved.id",
                    (columns[column], columns[3]),
                    prepare=True,
                )

    def balances(self, ids):
        found = self.db.execute("select id, credits - debits from account where id = any(%s)", (list(ids),)).fetchall()
        return dict(found)

    def close(self):
        pass

    def stop(self):
        self.db.close()
        subprocess.run(["pg_ctl", "-D", self.data, "-m", "fast", "-w", "stop"], check=True, capture_output=True)


def laicai(directory):
    out = subprocess.run(
        [ROOT / "target" / "release" / "examples" / "paysim", directory, "1"], check=True, capture_output=True, text=True
    ).stdout
    return json.loads(out)


def main(directory, rounds):
    subprocess.run(
        ["cargo", "build", "--quiet", "--release", "-p", "laicai-book", "--example", "paysim"], cwd=ROOT, check=True
    )
    shape = laicai(directory)
    ours = {}
    with open(directory / "laicai.tsv", encoding="utf-8") as lines:
        for line in lines:
            account, balance = line.split("\t")
            ours[int(account)] = int(balance)
    ledgers = [Sqlite(directory, shape["accounts"]), Postgres(directory, shape["accounts"])]
    results = {"laicai": {"post_ns": [], "batch_ns": []}}
    for ledger in ledgers:
        results[ledger.name] = {"version": ledger.version, "post_ns": [], "batch_ns": []}
    try:
        for round_ in range(rounds + 1):
            keep = round_ > 0
            report = laicai(directory)
            if keep:
                results["laicai"]["post_ns"].append(report["post_ns"][0])
                results["laicai"]["batch_ns"].append(report["batch_ns"])
            for ledger in ledgers:
                ledger.open()
                each = []
                for batch in batches(directory):
                    start = time.perf_counter_ns()
                    ledger.post(batch)
                    each.append(time.perf_counter_ns() - start)
                if keep:
                    results[ledger.name]["post_ns"].append(sum(each))
                    results[ledger.name]["batch_ns"].append(each)
                theirs = ledger.balances(ours.keys())
                results[ledger.name]["balances_that_differ"] = sum(theirs.get(i) != ours[i] for i in ours)
                ledger.close()
            print(f"round {round_} of {rounds}", file=sys.stderr, flush=True)
    finally:
        for ledger in ledgers:
            ledger.stop()
    shape = {key: shape[key] for key in ("accounts", "transfers", "batch")}
    (directory / "results.json").write_text(json.dumps({"shape": shape, "rounds": rounds, "engines": results}))


if __name__ == "__main__":
    main(pathlib.Path(sys.argv[1]).resolve(), int(sys.argv[2]) if len(sys.argv) > 2 else 5)
