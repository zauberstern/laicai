#!/usr/bin/env python3
"""Races four ledgers on the same transfers, each through its native client.

    scripts/race/run.py [--rounds 10] [--dir target/race-data] [--file real.moves]

laicai is linked in, with history in memory and with history on disk
(`pages`). SQLite is linked in, PostgreSQL and TigerBeetle are
servers on this machine. The client is one Rust program for all four
(src/main.rs), and a client has one batch in flight at a time. No engine may
acknowledge a batch before it is on the disk. After each round the engine
is killed, started again, timed until it answers, and its balances are held
to the others.

TigerBeetle runs as a cluster of one replica: its log and its storage, and
none of the replication it is built for. It needs Linux and direct I/O. It
runs a second time with four clients, because it works on several requests
at once and one client never sends it more than one.

Rounds are interleaved and each starts with a different engine; the first
is thrown away. Needs a Rust toolchain, Linux and a Postgres. Close
everything else first. Writes <dir>/results.json; report.py draws it.
"""

import argparse
import array
import glob
import json
import os
import pathlib
import platform
import re
import shutil
import signal
import socket
import subprocess
import sys
import time
import urllib.request
import zipfile

HERE = pathlib.Path(__file__).resolve().parent
ROOT = HERE.parent.parent
RACE = ROOT / "target" / "race" / "release" / "race"
TIGERBEETLE = "0.18.2"
# TigerBeetle's largest batch, and what is posted and to how many accounts.
FULL = 8_189
WORKLOADS = {
    "spread": {"kind": "spread", "accounts": 1_000_000, "transfers": 245 * FULL, "batch": FULL},
    "hot": {"kind": "hot", "accounts": 10_000, "transfers": 122 * FULL, "batch": FULL},
    "hundred": {"kind": "hot", "accounts": 10_000, "transfers": 40_000, "batch": 100},
    "single": {"kind": "hot", "accounts": 10_000, "transfers": 4_000, "batch": 1},
}


def tigerbeetle(directory):
    """The server binary, fetched once."""
    binary = directory / "bin" / "tigerbeetle"
    if not binary.exists():
        arch = {"x86_64": "x86_64", "aarch64": "aarch64", "arm64": "aarch64"}[platform.machine()]
        url = f"https://github.com/tigerbeetle/tigerbeetle/releases/download/{TIGERBEETLE}/tigerbeetle-{arch}-linux.zip"
        binary.parent.mkdir(parents=True, exist_ok=True)
        archive, _ = urllib.request.urlretrieve(url, directory / "bin" / "tigerbeetle.zip")
        with zipfile.ZipFile(archive) as z:
            z.extract("tigerbeetle", binary.parent)
        binary.chmod(0o755)
    return binary


class Embedded:
    """An engine that lives in the client."""

    clients = 1

    def __init__(self, name, directory, kind=None):
        self.name, self.dir, self.kind = name, directory / name, kind or name
        self.place = str(self.dir / "data")

    def clear(self):
        shutil.rmtree(self.dir, ignore_errors=True)

    def fresh(self):
        self.clear()
        self.dir.mkdir(parents=True)

    def start(self):
        pass

    def kill(self):
        pass

    def bytes(self):
        return sum(f.stat().st_blocks * 512 for f in self.dir.rglob("*") if f.is_file())


def await_server(family, place):
    """Waits until a server listens. The TigerBeetle client backs off between
    attempts to connect; that is its patience, and not the server's time to
    come up."""
    while True:
        with socket.socket(family) as attempt:
            try:
                return attempt.connect(place)
            except (ConnectionRefusedError, FileNotFoundError):
                time.sleep(0.0001)


class Served(Embedded):
    """laicai's book with history on disk, behind a socket."""

    def __init__(self, directory):
        super().__init__("served", directory)
        self.place, self.server = str(self.dir / "socket"), None

    def start(self):
        self.server = subprocess.Popen([RACE, "serve", self.dir / "data", self.place])
        await_server(socket.AF_UNIX, self.place)

    def kill(self):
        self.server.kill()
        self.server.wait()


class TigerBeetle(Embedded):
    def __init__(self, directory, name="tigerbeetle", clients=1):
        super().__init__(name, directory, "tigerbeetle")
        self.clients = clients
        self.binary, self.place, self.server = tigerbeetle(directory), "127.0.0.1:3917", None

    def fresh(self):
        super().fresh()
        subprocess.run(
            [self.binary, "format", "--cluster=0", "--replica=0", "--replica-count=1", self.dir / "0_0.tigerbeetle"],
            check=True,
            capture_output=True,
        )

    def start(self):
        self.server = subprocess.Popen(
            [self.binary, "start", f"--addresses={self.place}", "--cache-grid=4GiB", self.dir / "0_0.tigerbeetle"],
            stdout=subprocess.DEVNULL,
            stderr=open(self.dir / "log", "a"),
        )
        host, port = self.place.split(":")
        await_server(socket.AF_INET, (host, int(port)))

    def kill(self):
        self.server.kill()
        self.server.wait()


class Postgres(Embedded):
    """Runs as the `postgres` user when started by root, which it refuses to be."""

    SETTINGS = {
        "listen_addresses": "",
        "shared_buffers": "4GB",
        "max_wal_size": "16GB",
        "synchronous_commit": "on",
        "wal_sync_method": "fdatasync",
        "fsync": "on",
        "max_parallel_workers_per_gather": "0",
    }

    def __init__(self, directory, name="postgres"):
        super().__init__(name, directory, name.replace("-", "_"))
        found = sorted(glob.glob("/usr/lib/postgresql/*/bin")) + [os.path.dirname(shutil.which("initdb") or "")]
        self.bin = pathlib.Path(found[-1] if found[-1] else found[-2])
        self.as_user = ["runuser", "-u", "postgres", "--"] if os.geteuid() == 0 else []
        self.data = self.dir / "pg"
        self.place = f"host={self.dir} port=54331 user=bench dbname=postgres"
        self.server = None

    def run(self, *cmd):
        env = dict(os.environ, LC_ALL="C")
        subprocess.run([*self.as_user, *cmd], check=True, capture_output=True, env=env, cwd="/")

    def fresh(self):
        super().fresh()
        if self.as_user:
            shutil.chown(self.dir, "postgres")
        self.run(self.bin / "initdb", "-D", self.data, "-A", "trust", "-U", "bench", "--locale=C", "--encoding=UTF8")

    def start(self):
        options = [f"-c{key}={value}" for key, value in self.SETTINGS.items()]
        self.server = subprocess.Popen(
            [*self.as_user, self.bin / "postgres", "-D", self.data, "-k", self.dir, "-p", "54331", *options],
            stdout=subprocess.DEVNULL,
            stderr=open(self.dir / "log", "a"),
            cwd="/",
        )

    def kill(self):
        # The postmaster's own pid: with runuser in front, ours is another.
        lock = (self.data / "postmaster.pid").read_text().splitlines()
        pid, shared = int(lock[0]), lock[6].split()[1]
        os.kill(pid, signal.SIGKILL)
        self.server.wait()
        # Its children leave once they notice, and must before a new start.
        # So must their hold on the shared memory, or it refuses to start.
        while (subprocess.run(["pgrep", "-f", f"postgres.*{self.data}|postgres: "], capture_output=True).stdout
               or attached(shared)):
            time.sleep(0.01)


def attached(shared):
    """Whether any process still has this System V shared memory."""
    segments = pathlib.Path("/proc/sysvipc/shm")
    rows = [line.split() for line in segments.read_text().splitlines()[1:]] if segments.exists() else []
    return any(row[1] == shared and row[6] != "0" for row in rows)


def race(*args):
    out = subprocess.run([RACE, *map(str, args)], check=True, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, text=True, timeout=1800).stdout
    return json.loads(out)


def round_of(engine, shape):
    engine.fresh()
    engine.start()
    out = race("post", engine.kind, engine.place, shape["kind"], shape["accounts"], shape["transfers"], shape["batch"], engine.clients)
    engine.kill()
    out["bytes"] = engine.bytes()
    # Everything written so far is on its way to the disk already; let it
    # finish, so that no engine restarts under another's writes.
    os.sync()
    start = time.perf_counter_ns()
    engine.start()
    started = time.perf_counter_ns() - start
    back = race("reopen", engine.kind, engine.place, shape["accounts"])
    engine.kill()
    out["restart_ns"] = started + back["first_answer_ns"]
    out["back_ns"] = started + back["back_ns"]
    out["memory_after_restart"] = back["memory"]
    out["statement_ns"] = back["statement_ns"]
    # Nothing of one engine's is on the disk while another runs.
    engine.clear()
    # With several clients the batches interleave, and so do the statements.
    comparable = back["statement_ns"] and engine.clients == 1
    return out, (back["balances"], back["statements"] if comparable else None)


def sync_ns(directory):
    """What one small durable write costs here: the median of 200."""
    each = []
    with open(directory / "sync", "wb", buffering=0) as f:
        for _ in range(200):
            f.write(b"x" * 512)
            start = time.perf_counter_ns()
            os.fdatasync(f.fileno())
            each.append(time.perf_counter_ns() - start)
    (directory / "sync").unlink()
    return sorted(each)[100]


def extent(file, limit):
    """How many accounts and transfers a file of real ones holds, up to a limit."""
    if file.suffix != ".moves":
        lines = [tuple(map(int, line.split("\t")[:2])) for line in open(file, encoding="utf-8")]
        return max(map(max, lines)), len(lines)
    count = min(limit or sys.maxsize, file.stat().st_size // 16)
    most = 0
    with open(file, "rb") as f:
        for at in range(0, count, 1 << 20):
            words = array.array("I", f.read(16 * min(1 << 20, count - at)))
            most = max(most, max(words[0::4]), max(words[1::4]))
    return most, count


def main():
    args = argparse.ArgumentParser()
    args.add_argument("--rounds", type=int, default=10)
    args.add_argument("--dir", type=pathlib.Path, default=ROOT / "target" / "race-data")
    args.add_argument("--file", type=pathlib.Path, help="transfers to post in place of the invented ones")
    args.add_argument("--transfers", type=int, help="only the first so many of a .moves file")
    args.add_argument("--small", action="store_true", help="with --file, also batches of a hundred and of one")
    args.add_argument("--engines", help="only these, separated by commas")
    args.add_argument("--only", help="one workload, for trying things out")
    args = args.parse_args()
    directory = args.dir.resolve()
    directory.mkdir(parents=True, exist_ok=True)
    subprocess.run(
        ["cargo", "build", "--release", "--quiet", "--manifest-path", HERE / "Cargo.toml"],
        check=True,
        env=dict(os.environ, CARGO_TARGET_DIR=str(ROOT / "target" / "race")),
    )
    workloads = {name: shape for name, shape in WORKLOADS.items() if args.only in (None, name)}
    if args.file:
        accounts, transfers = extent(args.file, args.transfers)
        whole = {"kind": str(args.file.resolve()), "accounts": accounts, "transfers": transfers, "batch": FULL}
        workloads = {"full": whole}
        if args.small:
            for name, batch, count in (("hundred", 100, 200_000), ("single", 1, 4_000)):
                accounts, transfers = extent(args.file, min(count, transfers))
                workloads[name] = dict(whole, accounts=accounts, transfers=transfers, batch=batch)
    engines = [
        Embedded("laicai", directory),
        Embedded("pages", directory),
        Served(directory),
        TigerBeetle(directory),
        TigerBeetle(directory, "tigerbeetle-4", 4),
        Embedded("sqlite", directory),
        Embedded("sqlite-indexed", directory, "sqlite_indexed"),
        Postgres(directory),
        Postgres(directory, "postgres-indexed"),
    ]
    if args.engines:
        engines = [engine for engine in engines if engine.name in args.engines.split(",")]
    versions = {
        "tigerbeetle": TIGERBEETLE,
        "postgres": subprocess.run([Postgres(directory).bin / "postgres", "--version"], capture_output=True, text=True).stdout.split()[2],
        "sqlite": re.search(r'^#define SQLITE_VERSION\s+"([^"]+)"', next(
            pathlib.Path(p).read_text(errors="replace")
            for p in glob.glob(str(pathlib.Path.home() / ".cargo/registry/src/*/libsqlite3-sys-*/sqlite3/sqlite3.h"))
        ), re.M).group(1),
    }
    results = {"rounds": args.rounds, "versions": versions, "sync_ns": sync_ns(directory), "workloads": {}}
    for name, shape in workloads.items():
        kept = {engine.name: [] for engine in engines}
        for n in range(args.rounds + 1):
            balances = {}
            for engine in engines[n % len(engines) :] + engines[: n % len(engines)]:
                measured, balances[engine.name] = round_of(engine, shape)
                if n > 0:
                    kept[engine.name].append(measured)
                took = measured["post_ns"] / 1e9
                print(f"{name} {n}/{args.rounds} {engine.name}: {measured['transfers'] / took:,.0f}/s, "
                      f"back in {measured['restart_ns'] / 1e6:,.0f} ms", file=sys.stderr, flush=True)
            for n, what in enumerate(("balances", "statements")):
                said = {engine: json.dumps(both[n]) for engine, both in balances.items() if both[n] is not None}
                if len(set(said.values())) > 1:
                    sys.exit(f"{name}: the ledgers do not agree on the {what}: "
                             + "; ".join(f"{engine} {text[:60]}" for engine, text in said.items()))
            # After every round, so that an interrupted race is not lost.
            results["workloads"][name] = {"shape": shape, "engines": kept}
            (directory / "results.json").write_text(json.dumps(results))


if __name__ == "__main__":
    main()
