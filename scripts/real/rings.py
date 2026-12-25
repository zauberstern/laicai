#!/usr/bin/env python3
"""Funds that hold each other: laicai beside four engines, on real filings.

    rings.py plant   <prepared> <to> <funds>     one ring among real funds
    rings.py exact   <prepared> ...              every line, against exact.py
    rings.py race    <out.json> <rounds> <prepared> ...
    rings.py harm    <old nport> <prepared> <rounds> <out.json>
    rings.py error   <prepared> ...              how far each engine is off
    rings.py correct <prepared> <funds> <seed>   one filing corrected
    rings.py report  <race.json> ...             docs/bench/rings.json, its chart

`<prepared>` is a directory prepare.sql wrote; `edges-as-filed.tsv` in it
still has the rings. Run with duckdb, psycopg, numpy and scipy:

    uv run --with duckdb --with 'psycopg[binary]' --with scipy scripts/real/rings.py ...

The race: from data in memory to what every fund holds in the end. A path
that goes round a ring has no end, so the databases follow each until what
is left on it is under 10^-10, a tenth of laicai's last place, and so does
SciPy where it iterates. Each engine has several ways to do it, below. The
fastest on the first directory given is used on all of them, except where
a directory has a planted ring: there every way is tried again. Nobody's
time includes an index, which laicai does not need and the databases would.
"""

import json
import os
import pathlib
import random
import sqlite3
import statistics
import subprocess
import sys
import tempfile
import threading
import time

ROOT = pathlib.Path(__file__).resolve().parent.parent.parent
OURS = ROOT / "target" / "release" / "examples" / "rings"
LEAST = 1e-10
# Longer than this in the round thrown away, and an engine is not run again.
LIMIT = 60

# Every path to the end, lines and all.
PATHS = f"""
create table leaf as
with recursive walk(fund, kind, child, w) as (
    select fund, kind, child, ppb / 1e9 from edge
  union all
    select walk.fund, edge.kind, edge.child, walk.w * edge.ppb / 1e9
    from walk join edge on edge.fund = walk.child
    where walk.kind = 'f' and walk.w * edge.ppb / 1e9 >= {LEAST}
)
select fund, child as issuer, sum(w) as w from walk where kind = 'i' group by fund, child
"""
# Paths from fund to fund first, which are few, and the lines once.
FUNDS = f"""
create table leaf as
with recursive walk(fund, child, w) as (
    select id, id, cast(1 as double precision) from fund
  union all
    select walk.fund, inner_edge.child, walk.w * inner_edge.ppb / 1e9
    from walk join inner_edge on inner_edge.fund = walk.child
    where walk.w * inner_edge.ppb / 1e9 >= {LEAST}
),
visits as (select fund, child, sum(w) as w from walk group by fund, child)
select visits.fund, outer_edge.child as issuer, sum(visits.w * outer_edge.ppb / 1e9) as w
from visits join outer_edge on outer_edge.fund = visits.child
group by visits.fund, outer_edge.child
"""
# The same, with the paths between two funds put together at every step.
# Only DuckDB can sum inside a recursion.
STEPS = FUNDS.replace("select walk.fund, inner_edge.child, walk.w * inner_edge.ppb / 1e9", "select walk.fund, inner_edge.child, sum(walk.w * inner_edge.ppb / 1e9)").replace(
    f"where walk.w * inner_edge.ppb / 1e9 >= {LEAST}",
    f"group by walk.fund, inner_edge.child having sum(walk.w * inner_edge.ppb / 1e9) >= {LEAST}",
)
SPLIT = [
    "create table inner_edge as select fund, child, ppb from edge where kind = 'f'",
    "create table outer_edge as select fund, child, ppb from edge where kind = 'i'",
]


def rows(path):
    with open(path, encoding="utf-8") as lines:
        return [line.rstrip("\n").split("\t") for line in lines]


def count(path):
    with open(path, encoding="utf-8") as lines:
        return sum(1 for _ in lines)


class TooLong(Exception):
    pass


class Engine:
    way = None

    def forget(self):
        """Lets go of the last answer, before the clock starts."""
        self.result = None

    def flatten(self):
        getattr(self, self.way)()


class Databases(Engine):
    """What the three have in common."""

    ways = ("paths", "funds")

    def forget(self):
        self.db.execute("drop table if exists leaf")

    def query(self, sql):
        self.db.execute(sql)

    def paths(self):
        self.query(PATHS)

    def funds(self):
        self.query(FUNDS)

    def lines(self):
        return self.db.execute("select fund, issuer, w from leaf order by fund").fetchall()

    def close(self):
        self.db.close()


class Duck(Databases):
    name = "DuckDB"
    ways = ("paths", "funds", "steps")

    def __init__(self, directory):
        import duckdb

        self.error = duckdb.InterruptException
        self.db = duckdb.connect()
        columns = "{'fund': 'INTEGER', 'kind': 'VARCHAR', 'child': 'INTEGER', 'ppb': 'BIGINT'}"
        self.db.execute(
            f"create table edge as select * from read_csv('{directory / 'edges-as-filed.tsv'}', "
            f"delim='\t', header=false, columns={columns})"
        )
        self.db.execute("create table fund as select distinct fund as id from edge")
        for split in SPLIT:
            self.db.execute(split)
        self.version = duckdb.__version__

    def steps(self):
        self.query(STEPS)

    def query(self, sql):
        stop = threading.Timer(LIMIT, self.db.interrupt)
        stop.start()
        try:
            super().query(sql)
        except self.error as e:
            raise TooLong from e
        finally:
            stop.cancel()


class Sqlite(Databases):
    name = "SQLite"

    def __init__(self, directory):
        self.db = sqlite3.connect(":memory:", check_same_thread=False)
        self.db.execute("pragma threads = 4")
        self.db.execute("pragma cache_size = -2000000")
        self.db.execute("create table edge (fund integer, kind text, child integer, ppb integer)")
        self.db.executemany("insert into edge values (?, ?, ?, ?)", rows(directory / "edges-as-filed.tsv"))
        self.db.execute("create table fund as select distinct fund as id from edge")
        for split in SPLIT:
            self.db.execute(split)
        for table in ("edge", "inner_edge", "outer_edge"):
            self.db.execute(f"create index {table}_fund on {table} (fund)")
        self.db.execute("analyze")
        self.version = sqlite3.sqlite_version

    def query(self, sql):
        stop = threading.Timer(LIMIT, self.db.interrupt)
        stop.start()
        try:
            super().query(sql)
        except sqlite3.OperationalError as e:
            raise TooLong from e
        finally:
            stop.cancel()


class Postgres(Databases):
    name = "PostgreSQL"

    def __init__(self, directory):
        import psycopg

        self.error = psycopg.errors.QueryCanceled
        self.home = tempfile.TemporaryDirectory(prefix="rings-pg-")
        home = pathlib.Path(self.home.name)
        self.data = home / "data"
        # Postgres will not start under a locale the machine cannot name,
        # nor as root.
        self.env = dict(os.environ, LC_ALL="C")
        self.other = {"user": "postgres"} if os.geteuid() == 0 else {}
        if self.other:
            subprocess.run(["chown", "postgres", home], check=True)
        self.run("initdb", "-D", self.data, "-A", "trust", "-U", "bench", "--locale=C", "--encoding=UTF8")
        options = (
            f"-p 54331 -k {home} -c listen_addresses='' -c shared_buffers=2GB -c work_mem=1GB "
            "-c maintenance_work_mem=1GB -c max_wal_size=8GB -c max_parallel_workers_per_gather=4 "
            f"-c statement_timeout={LIMIT}s"
        )
        self.run("pg_ctl", "-D", self.data, "-o", options, "-l", home / "log", "-w", "start")
        self.db = psycopg.connect(host=str(home), port=54331, user="bench", dbname="postgres", autocommit=True)
        self.db.execute("create unlogged table edge (fund integer, kind text, child integer, ppb bigint)")
        with self.db.cursor().copy("copy edge from stdin") as copy, open(directory / "edges-as-filed.tsv", "rb") as source:
            while chunk := source.read(1 << 20):
                copy.write(chunk)
        self.db.execute("create unlogged table fund as select distinct fund as id from edge")
        for split in SPLIT:
            self.db.execute(split.replace("create table", "create unlogged table"))
        for table in ("edge", "inner_edge", "outer_edge"):
            self.db.execute(f"create index on {table} (fund)")
        self.db.execute("vacuum analyze")
        self.version = self.db.execute("show server_version").fetchone()[0]

    def run(self, *what):
        subprocess.run(what, check=True, stdout=subprocess.DEVNULL, env=self.env, cwd="/", **self.other)

    def query(self, sql):
        try:
            super().query(sql.replace("create table", "create unlogged table"))
        except self.error as e:
            raise TooLong from e

    def close(self):
        self.db.close()
        self.run("pg_ctl", "-D", self.data, "-m", "immediate", "-w", "stop")
        self.home.cleanup()


class Scipy(Engine):
    """`X = N B`, where `B` is what funds hold of issuers and `N` how often
    each fund comes past each other one: `1 + W + W² + …`, or the inverse of
    `1 - W`. The last column is what a fund leaves out."""

    name = "SciPy"
    ways = ("horner", "series", "product", "direct")

    def __init__(self, directory):
        import numpy
        import scipy

        self.np, self.sp = numpy, scipy.sparse
        self.version = scipy.__version__
        edges = rows(directory / "edges-as-filed.tsv")
        self.fund, self.child, self.ppb = (numpy.array([int(e[at]) for e in edges]) for at in (0, 2, 3))
        self.inner = numpy.array([e[1] == "f" for e in edges])
        self.size = count(directory / "funds.tsv"), count(directory / "issuers.tsv")

    def matrices(self):
        funds, issuers = self.size
        share, inner, outer = self.ppb / 1e9, self.inner, ~self.inner
        left = 1 - self.np.bincount(self.fund, share, funds)
        within = self.sp.csr_matrix((share[inner], (self.fund[inner], self.child[inner])), (funds, funds))
        entries = self.np.concatenate([share[outer], left])
        fund = self.np.concatenate([self.fund[outer], self.np.arange(funds)])
        child = self.np.concatenate([self.child[outer], self.np.full(funds, issuers)])
        return within, self.sp.csr_matrix((entries, (fund, child)), (funds, issuers + 1))

    def more(self, start, step):
        """`start`, and what each step adds, until a step adds nothing."""
        everything = term = start
        began = time.perf_counter()
        while True:
            term = step(term)
            term.data[term.data < LEAST] = 0
            term.eliminate_zeros()
            if not term.nnz:
                return everything
            if time.perf_counter() - began > LIMIT:
                raise TooLong
            everything = everything + term

    def horner(self):
        within, outside = self.matrices()
        one = visits = self.sp.identity(self.size[0], format="csr")
        while True:
            after = one + within @ visits
            if after.nnz == visits.nnz and abs(after - visits).max() < LEAST:
                break
            visits = after
        self.result = after @ outside

    def series(self):
        within, outside = self.matrices()
        self.result = self.more(self.sp.identity(self.size[0], format="csr"), lambda term: term @ within) @ outside

    def product(self):
        within, outside = self.matrices()
        self.result = self.more(outside, lambda term: within @ term)

    def direct(self):
        from scipy.sparse.linalg import spsolve

        within, outside = self.matrices()
        one = self.sp.identity(self.size[0], format="csc")
        self.result = spsolve(one - within.tocsc(), one).tocsr() @ outside

    def lines(self):
        """The last column too, as issuer None."""
        last = self.size[1]
        out = self.result.tocsr().tocoo()
        for fund, issuer, share in zip(out.row.tolist(), out.col.tolist(), out.data.tolist()):
            if share:
                yield fund, None if issuer == last else issuer, share

    def close(self):
        pass


RIVALS = (Duck, Sqlite, Postgres, Scipy)


def ours(directory, *what):
    files = [directory / name for name in ("funds.tsv", "issuers.tsv", "edges-as-filed.tsv")]
    done = subprocess.run([OURS, *files, *map(str, what)], check=True, capture_output=True, text=True)
    return done.stdout


def timed(engine):
    """How long the engine takes."""
    engine.forget()
    start = time.perf_counter_ns()
    engine.flatten()
    return time.perf_counter_ns() - start


def raced(engine):
    try:
        return timed(engine)
    except TooLong:
        return LIMIT * 10**9


def fastest(engine):
    """The engine's fastest way here, each tried twice."""
    took = {}
    for way in engine.ways:
        engine.way = way
        try:
            took[way] = min(timed(engine) for _ in range(2))
        except TooLong:
            continue
    engine.way = min(took, key=took.get) if took else None
    print(f"  {engine.name}: { {way: round(ns / 1e6) for way, ns in took.items()} } ms", file=sys.stderr)
    return took


def race(out, rounds, directories):
    chosen, report = {}, {}
    for directory in directories:
        print(directory, file=sys.stderr, flush=True)
        planted = (directory / "planted").exists()
        engines = [rival(directory) for rival in RIVALS]
        entry = {"planted": planted, "versions": {e.name: e.version for e in engines}, "tried_ns": {}, "way": {}}
        times = {"laicai": []}
        try:
            for engine in engines:
                if planted or engine.name not in chosen:
                    entry["tried_ns"][engine.name] = fastest(engine)
                    if not planted:
                        chosen[engine.name] = engine.way
                else:
                    engine.way = chosen[engine.name]
                entry["way"][engine.name] = engine.way
            running = [engine for engine in engines if engine.way]
            times |= {engine.name: [] for engine in running}

            def laicai():
                # The second of two in one process: the others are warm too.
                return json.loads(ours(directory, "flatten", 2))["flatten_ns"][-1]

            contestants = [("laicai", laicai)] + [(e.name, lambda e=e: raced(e)) for e in running]
            for round_ in range(rounds + 1):
                at = round_ % len(contestants)
                for name, run in contestants[at:] + contestants[:at]:
                    ns = run()
                    if round_:
                        times[name].append(ns)
        finally:
            for engine in engines:
                engine.close()
        report[directory.parent.name if directory.name == "prepared" else directory.name] = entry | {"ns": times}
        for name, ns in times.items():
            print(f"  {name}: {statistics.median(ns) / 1e6:.1f} ms", file=sys.stderr)
        pathlib.Path(out).write_text(json.dumps(report))


def report(files):
    """Each race's medians, ratios with their 95% bootstrap intervals, and
    exact Mann-Whitney p-values corrected by Holm over every comparison
    there would be if no engine had been left out."""
    sys.path.insert(0, str(ROOT / "scripts" / "real"))
    from report import OUT, bars, duration, machine, mann_whitney, ratio

    draw = random.Random(1)
    races = {}
    for file in files:
        races |= json.loads(pathlib.Path(file).read_text())
    out, tests = {}, []
    for where, entry in races.items():
        ours = entry["ns"]["laicai"]
        rows = out[where] = {"laicai": {"median_ns": round(statistics.median(ours))}}
        for rival in RIVALS:
            theirs = entry["ns"].get(rival.name)
            if not theirs:
                rows[rival.name] = {"over_s": LIMIT}
                continue
            row = {"median_ns": round(statistics.median(theirs)), "way": entry["way"][rival.name]}
            row["times"], row["times_low"], row["times_high"] = (round(x, 2) for x in ratio(theirs, ours, draw))
            rows[rival.name] = row
            tests.append((mann_whitney(theirs, ours), len(tests), row))
    corrected = 0
    for at, (p, _, row) in enumerate(sorted(tests, key=lambda test: test[:2])):
        corrected = max(corrected, min(1, p * (len(races) * len(RIVALS) - at)))
        row["p_holm"] = corrected
    versions = next(iter(races.values()))["versions"]
    whole = {"machine": machine(), "versions": versions, "races": out}
    (OUT / "rings.json").write_text(json.dumps(whole, indent=1, sort_keys=True) + "\n")
    drawn = out["2025q2"]
    bars(
        {name: row | ({"times_laicai": row["times"]} if "times" in row else {}) for name, row in drawn.items()},
        "Looking through every American fund at once",
        "SEC filings, 2025 Q2, with the two funds that own each other. Median of ten rounds, four cores.",
        "rings.svg",
        lambda row: row["median_ns"],
        duration,
        "time",
    )


def harm(old, directory, rounds, out):
    """Old and new by turns on the quarter with its ring cut, by the example
    both have. It asks for the clients too, so clients.py has to have run."""
    times = {"old": [], "new": []}
    for round_ in range(rounds + 1):
        for name in ("old", "new") if round_ % 2 else ("new", "old"):
            program = old if name == "old" else OURS.with_name("nport")
            done = subprocess.run([program, directory, "2"], check=True, capture_output=True, text=True)
            if round_:
                times[name].append(json.loads(done.stdout)["flatten_ns"][-1])
    draw = random.Random(1)
    again = lambda ns: statistics.median(draw.choices(ns, k=len(ns)))
    ratios = sorted(again(times["new"]) / again(times["old"]) for _ in range(10_000))
    times["ratio"] = [statistics.median(times["new"]) / statistics.median(times["old"]), ratios[250], ratios[9749]]
    pathlib.Path(out).write_text(json.dumps(times))
    print(times["ratio"])


def plant(directory, to, size):
    """One ring of `size` funds. Each gives 30% to the next and to two more
    drawn from the ring, and its lines shrink to make room."""
    to.mkdir(parents=True, exist_ok=True)
    for same in ("funds.tsv", "issuers.tsv"):
        (to / same).write_bytes((directory / same).read_bytes())
    held = {}
    for fund, kind, child, ppb in rows(directory / "edges-as-filed.tsv"):
        held.setdefault(int(fund), {})[(kind, int(child))] = int(ppb)
    draw = random.Random(size)
    ring = draw.sample(sorted(held), size)
    for at, fund in enumerate(ring):
        lines = {what: ppb * 7 // 10 for what, ppb in held[fund].items()}
        others = [f for f in ring if f != fund]
        into = [ring[(at + 1) % size], *(draw.choice(others) for _ in range(2))]
        for child in into:
            lines[("f", child)] = lines.get(("f", child), 0) + 10**8
        held[fund] = lines
    with open(to / "edges-as-filed.tsv", "w", encoding="utf-8") as out:
        for fund in sorted(held):
            for (kind, child), ppb in sorted(held[fund].items()):
                if ppb:
                    out.write(f"{fund}\t{kind}\t{child}\t{ppb}\n")
    (to / "planted").write_text(f"{size}\n")


def check(edges, lines, *how):
    done = subprocess.run([sys.executable, "-I", ROOT / "scripts/real/exact.py", edges, lines, *how], check=True, capture_output=True, text=True)
    return json.loads(done.stdout)


def exact(directories):
    for directory in directories:
        with tempfile.NamedTemporaryFile(suffix=".tsv") as to:
            ours(directory, "flatten", 1, to.name)
            print(directory, json.dumps(check(directory / "edges-as-filed.tsv", to.name)), flush=True)


def error(directories):
    chosen = {}  # as in the race
    for directory in directories:
        edges = directory / "edges-as-filed.tsv"
        with tempfile.NamedTemporaryFile("w", suffix=".tsv") as to:
            ours(directory, "flatten", 1, to.name)
            print(directory, "laicai", json.dumps(check(edges, to.name, "truth")), flush=True)
        for rival in RIVALS:
            engine = rival(directory)
            planted = (directory / "planted").exists()
            try:
                if planted or engine.name not in chosen:
                    fastest(engine)
                    if not planted:
                        chosen[engine.name] = engine.way
                engine.way = engine.way or chosen.get(engine.name)
                if not engine.way:
                    print(directory, engine.name, f"over {LIMIT} s", flush=True)
                    continue
                engine.forget()
                engine.flatten()
                with tempfile.NamedTemporaryFile("w", suffix=".tsv") as to:
                    for fund, issuer, share in engine.lines():
                        kind = "i\t" + str(issuer) if issuer is not None else "u\t0"
                        to.write(f"{fund}\t{kind}\t{float(share) * 1e9!r}\n")
                    to.flush()
                    print(directory, engine.name, engine.way, json.dumps(check(edges, to.name, "truth")), flush=True)
            except TooLong:
                print(directory, engine.name, f"over {LIMIT} s", flush=True)
            finally:
                engine.close()


def main(what, *args):
    if what not in ("plant", "report"):
        subprocess.run(["cargo", "build", "--quiet", "--release", "-p", "laicai-lens", "--examples"], cwd=ROOT, check=True)
    path = lambda arg: pathlib.Path(arg).resolve()
    if what == "plant":
        plant(path(args[0]), path(args[1]), int(args[2]))
    elif what == "report":
        report(args)
    elif what == "exact":
        exact([path(arg) for arg in args])
    elif what == "race":
        race(args[0], int(args[1]), [path(arg) for arg in args[2:]])
    elif what == "harm":
        harm(path(args[0]), path(args[1]), int(args[2]), args[3])
    elif what == "error":
        error([path(arg) for arg in args])
    elif what == "correct":
        print(ours(path(args[0]), "correct", *args[1:]), end="")
    else:
        sys.exit(__doc__)


if __name__ == "__main__":
    main(*sys.argv[1:])
