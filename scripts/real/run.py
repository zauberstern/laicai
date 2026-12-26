#!/usr/bin/env python3
"""Asks four engines the same two questions about a quarter of real funds.

    uv run --with duckdb --with 'psycopg[binary]' scripts/real/run.py <dir> [rounds]

`<dir>` holds what prepare.sql and clients.py wrote. The questions:

  flatten   from each fund's direct holdings to what it holds in the end,
            through every fund it holds, ready to be asked about
  ask       for each of a thousand clients, one at a time: the ten issuers
            you hold most of, looking through

Every engine is given the same integers and gets the query a careful
engineer would write for it: a recursive common table expression into an
indexed table, then a prepared statement per client. The rounds are
interleaved, engine after engine, so that whatever else the machine is
doing lands on all of them alike; the first round warms up and is thrown
away. Writes `<dir>/results.json`, and holds every engine's answers to
laicai's.
"""

import json
import os
import pathlib
import sqlite3
import subprocess
import sys
import tempfile
import time

import duckdb
import psycopg

ROOT = pathlib.Path(__file__).resolve().parent.parent.parent
PORT = 54329
# Postgres will not start under a locale the machine cannot name, nor as root.
PLAIN = {"env": dict(os.environ, LC_ALL="C"), "check": True, "capture_output": True}
if os.geteuid() == 0:
    PLAIN["user"] = "postgres"

FLATTEN = """
create table leaf as
with recursive walk(fund, kind, child, w) as (
    select fund, kind, child, ppb / 1e9 from edge
  union all
    select walk.fund, edge.kind, edge.child, walk.w * edge.ppb / 1e9
    from walk join edge on edge.fund = walk.child
    where walk.kind = 'f'
)
select fund, child as issuer, sum(w) as w from walk where kind = 'i' group by fund, child
"""
INDEX = "create index leaf_fund on leaf (fund)"
ASK = """
select leaf.issuer, sum(holding.cents * leaf.w) as exposure
from holding join leaf on leaf.fund = holding.fund
where holding.client = {}
group by leaf.issuer
order by exposure desc, leaf.issuer
limit 10
"""


def rows(path):
    with open(path, encoding="utf-8") as lines:
        return [line.rstrip("\n").split("\t") for line in lines]


class Sqlite:
    name = "SQLite"

    def __init__(self, directory):
        self.db = sqlite3.connect(":memory:")
        self.db.execute("create table edge (fund integer, kind text, child integer, ppb integer)")
        self.db.execute("create table holding (client integer, fund integer, cents integer)")
        self.db.executemany("insert into edge values (?, ?, ?, ?)", rows(directory / "edges.tsv"))
        self.db.executemany("insert into holding values (?, ?, ?)", rows(directory / "clients.tsv"))
        self.db.execute("create index edge_fund on edge (fund)")
        self.db.execute("create index holding_client on holding (client)")
        self.version = sqlite3.sqlite_version
        self.ask_sql = ASK.format("?")

    def flatten(self):
        self.db.execute("drop table if exists leaf")
        self.db.execute(FLATTEN)
        self.db.execute(INDEX)
        self.db.execute("analyze")

    def ask(self, client):
        return self.db.execute(self.ask_sql, (client,)).fetchall()

    def close(self):
        self.db.close()


class Duck:
    name = "DuckDB"

    def __init__(self, directory):
        self.db = duckdb.connect()
        columns = "{'fund': 'INTEGER', 'kind': 'VARCHAR', 'child': 'INTEGER', 'ppb': 'BIGINT'}"
        self.db.execute(
            f"create table edge as select * from read_csv('{directory / 'edges.tsv'}', "
            f"delim='\t', header=false, columns={columns})"
        )
        columns = "{'client': 'INTEGER', 'fund': 'INTEGER', 'cents': 'BIGINT'}"
        self.db.execute(
            f"create table holding as select * from read_csv('{directory / 'clients.tsv'}', "
            f"delim='\t', header=false, columns={columns})"
        )
        self.version = duckdb.__version__
        self.ask_sql = ASK.format("?")

    def flatten(self):
        self.db.execute("drop table if exists leaf")
        self.db.execute(FLATTEN)
        self.db.execute(INDEX)

    def ask(self, client):
        return self.db.execute(self.ask_sql, (client,)).fetchall()

    def close(self):
        self.db.close()


class Postgres:
    name = "PostgreSQL"

    def __init__(self, directory):
        self.home = tempfile.TemporaryDirectory(prefix="real-pg-")
        home = pathlib.Path(self.home.name)
        if "user" in PLAIN:
            subprocess.run(["chown", PLAIN["user"], home], check=True)
        self.data = home / "data"
        subprocess.run(["initdb", "-D", self.data, "-A", "trust", "-U", "bench", "--locale=C", "--encoding=UTF8"], **PLAIN)
        options = (
            f"-p {PORT} -k {home} -c listen_addresses='' -c shared_buffers=2GB "
            "-c work_mem=1GB -c maintenance_work_mem=1GB -c max_wal_size=8GB"
        )
        subprocess.run(["pg_ctl", "-D", self.data, "-o", options, "-l", home / "log", "-w", "start"], **PLAIN)
        self.db = psycopg.connect(host=str(home), port=PORT, user="bench", dbname="postgres", autocommit=True)
        self.db.execute("drop table if exists edge, holding, leaf")
        self.db.execute("create unlogged table edge (fund integer, kind text, child integer, ppb bigint)")
        self.db.execute("create unlogged table holding (client integer, fund integer, cents bigint)")
        for table, file in (("edge", "edges.tsv"), ("holding", "clients.tsv")):
            with self.db.cursor().copy(f"copy {table} from stdin") as copy, open(directory / file, "rb") as source:
                while chunk := source.read(1 << 20):
                    copy.write(chunk)
        self.db.execute("create index edge_fund on edge (fund)")
        self.db.execute("create index holding_client on holding (client)")
        self.db.execute("analyze")
        self.version = self.db.execute("show server_version").fetchone()[0]
        self.ask_sql = ASK.format("%s")

    def flatten(self):
        self.db.execute("drop table if exists leaf")
        self.db.execute(FLATTEN.replace("create table", "create unlogged table"))
        self.db.execute(INDEX)
        self.db.execute("analyze leaf")

    def ask(self, client):
        return self.db.execute(self.ask_sql, (client,), prepare=True).fetchall()

    def close(self):
        self.db.close()
        subprocess.run(["pg_ctl", "-D", self.data, "-m", "fast", "-w", "stop"], **PLAIN)


def laicai(directory):
    """One round: the example flattens and asks three times; the last is warm."""
    out = subprocess.run(
        [ROOT / "target" / "release" / "examples" / "nport", directory, "3"],
        check=True,
        capture_output=True,
        text=True,
    ).stdout
    report = json.loads(out)
    clients = report["clients"]
    return report, report["flatten_ns"][-1], report["client_ns"][-clients:]


def disagreements(directory, engine, clients):
    """Lines of the engine's answer that are not laicai's, to the cent."""
    ours = {}
    for client, issuer, cents in rows(directory / "laicai.tsv"):
        ours.setdefault(int(client), []).append((int(issuer), int(cents)))
    wrong = worst = 0
    for client in range(clients):
        theirs = [(issuer, round(exposure)) for issuer, exposure in engine.ask(client)]
        mine = ours.get(client, [])
        if len(theirs) != len(mine):
            wrong += abs(len(theirs) - len(mine))
        # Two issuers a cent apart may swap places; compare by issuer.
        theirs, mine = dict(theirs), dict(mine)
        for issuer in theirs.keys() | mine.keys():
            if issuer not in theirs or issuer not in mine:
                wrong += 1
                continue
            apart = abs(theirs[issuer] - mine[issuer])
            worst = max(worst, apart)
            wrong += apart > 1
    return {"lines_apart_by_more_than_a_cent": wrong, "widest_gap_cents": worst}


def main(directory, rounds):
    subprocess.run(
        ["cargo", "build", "--quiet", "--release", "-p", "laicai-lens", "--example", "nport"], cwd=ROOT, check=True
    )
    shape, _, _ = laicai(directory)
    clients = shape["clients"]
    engines = [Duck(directory), Sqlite(directory), Postgres(directory)]
    results = {"laicai": {"flatten_ns": [], "client_ns": []}}
    for engine in engines:
        results[engine.name] = {"version": engine.version, "flatten_ns": [], "client_ns": []}
    try:
        for round_ in range(rounds + 1):
            keep = round_ > 0
            _, flatten, each = laicai(directory)
            if keep:
                results["laicai"]["flatten_ns"].append(flatten)
                results["laicai"]["client_ns"].append(each)
            for engine in engines:
                start = time.perf_counter_ns()
                engine.flatten()
                flatten = time.perf_counter_ns() - start
                each = []
                for client in range(clients):
                    start = time.perf_counter_ns()
                    engine.ask(client)
                    each.append(time.perf_counter_ns() - start)
                if keep:
                    results[engine.name]["flatten_ns"].append(flatten)
                    results[engine.name]["client_ns"].append(each)
            print(f"round {round_} of {rounds}", file=sys.stderr, flush=True)
        for engine in engines:
            results[engine.name]["against_laicai"] = disagreements(directory, engine, clients)
    finally:
        for engine in engines:
            engine.close()
    shape = {key: shape[key] for key in ("instruments", "leaves", "clients")}
    shape["holdings"] = len(rows(directory / "edges.tsv"))
    shape["funds"] = len(rows(directory / "funds.tsv"))
    shape["issuers"] = len(rows(directory / "issuers.tsv"))
    (directory / "results.json").write_text(json.dumps({"shape": shape, "rounds": rounds, "engines": results}))


if __name__ == "__main__":
    main(pathlib.Path(sys.argv[1]).resolve(), int(sys.argv[2]) if len(sys.argv) > 2 else 10)
