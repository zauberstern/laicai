#!/usr/bin/env python3
"""Races matching engines on one day of real order flow.

    scripts/race-market/run.py DAY.ops [DAY.ops ...] --out results.jsonl [--rounds 7] [--only a,b]

DAY.ops comes from extract.py and then the `flow` binary: see README.md.
Every engine reads the same file and must end with the same digest of
trades, or the race stops. Rounds are interleaved, each starts with a
different engine, and report.py throws the first away. One line of JSON
per run is appended to --out, so a race can be stopped and taken up
again with --from.

The Rust engines are linked into one program (src/bin/race.rs).
exchange-core runs in a Java 11 virtual machine of its own; it is given a
warm-up pass over a tenth of the day first, and only its second pass, in
a fresh engine, is timed. Needs cargo, and for exchange-core Maven and a
Java 11 to run it (JAVA11 says where; any later javac compiles it). Close everything else first.
"""

import argparse
import json
import os
import pathlib
import subprocess
import sys

HERE = pathlib.Path(__file__).resolve().parent
RACE = HERE / "target/release/race"
XC = HERE / "exchange-core"
JAVA11 = os.environ.get("JAVA11", "/usr/lib/jvm/java-11-openjdk-amd64/bin")

# name -> (class, command after the ops file)
ENGINES = {
    "laicai-orders": ("matching", ["rust", "laicai-orders"]),
    "lobster": ("matching", ["rust", "lobster"]),
    "orderbook-rs": ("matching", ["rust", "orderbook-rs"]),
    "laicai-venue": ("settled", ["rust", "laicai-venue"]),
    "laicai-venue x4": ("settled", ["rust", "laicai-venue", "--writers", "4"]),
    "laicai-floor": ("settled", ["rust", "laicai-floor"]),
    "laicai-floor x4": ("settled", ["rust", "laicai-floor", "--writers", "4"]),
    # As many orders in hand as exchange-core's default configuration has.
    "laicai-floor x4 16k": ("settled", ["rust", "laicai-floor", "--writers", "4", "--round", "16384"]),
    "exchange-core base": ("settled", ["java", "base"]),
    "exchange-core latency": ("settled", ["java", "latency"]),
    "exchange-core throughput": ("settled", ["java", "throughput"]),
}


def build(names):
    subprocess.run(["cargo", "build", "--release", "--quiet"], cwd=HERE, check=True)
    if not any(ENGINES[n][1][0] == "java" for n in names):
        return
    if not (XC / "lib").exists():
        subprocess.run(
            ["mvn", "-q", "dependency:copy-dependencies", "-DoutputDirectory=lib"],
            cwd=XC,
            check=True,
        )
    (XC / "classes").mkdir(exist_ok=True)
    subprocess.run(
        ["javac", "--release", "11", "-nowarn", "-cp", "lib/*", "-d", "classes", "Race.java"],
        cwd=XC,
        check=True,
        env=clean(),
    )


def clean():
    env = dict(os.environ)
    env.pop("JAVA_TOOL_OPTIONS", None)
    env.pop("_JAVA_OPTIONS", None)
    return env


def run(name, ops, extra, limit=None):
    """What the engine printed, or why there is nothing: it ran out of the
    time it was given, or it stopped (out of memory, most often)."""
    kind, *rest = ENGINES[name][1]
    if kind == "rust":
        cmd, where, env = [str(RACE), rest[0], ops, *rest[1:], *extra], None, None
    else:
        cmd = [f"{JAVA11}/java", "-Xms6g", "-Xmx6g", "-cp", "classes:lib/*", "Race"]
        cmd += [ops, str(2**31 - 1), rest[0]]
        where, env = XC, clean()
    try:
        out = subprocess.run(cmd, check=True, capture_output=True, text=True, cwd=where, env=env, timeout=limit).stdout
    except subprocess.TimeoutExpired:
        return {"failed": f"not done in {limit} seconds"}
    except subprocess.CalledProcessError as e:
        return {"failed": f"stopped with status {e.returncode}"}
    line = [l for l in out.splitlines() if l.startswith("{")][-1]
    return json.loads(line)


def main():
    p = argparse.ArgumentParser()
    p.add_argument("ops", nargs="+", help="one day's file of asks, or several")
    p.add_argument("--out", required=True)
    p.add_argument("--rounds", type=int, default=7)
    p.add_argument("--from", dest="start", type=int, default=0)
    p.add_argument("--only")
    p.add_argument("--times", action="store_true", help="time every order, Rust engines only")
    p.add_argument("--limit", type=int, help="seconds an engine may take over one day before it is stopped")
    a = p.parse_args()
    names = a.only.split(",") if a.only else list(ENGINES)
    build(names)
    days = [str(pathlib.Path(f).resolve()) for f in a.ops]
    digests = {}
    # A race that was stopped goes on where it stopped: what the file
    # already holds is not run again.
    have, gave_up = set(), set()
    if os.path.exists(a.out):
        with open(a.out) as f:
            for line in f:
                row = json.loads(line)
                have.add((row["round"], row["day"], row["engine"]))
                if "failed" in row:
                    gave_up.add((row["day"], row["engine"]))
                else:
                    digests.setdefault(row["day"], (row["trades"], row["quantity"], row["digest"]))
    with open(a.out, "a") as out:
        for r in range(a.start, a.rounds):
            for d, ops in enumerate(days):
                day = pathlib.Path(ops).stem
                first = (r + d) % len(names)
                for name in names[first:] + names[:first]:
                    # An engine that could not finish a day is not asked again.
                    if (r, day, name) in have or (day, name) in gave_up:
                        continue
                    got = run(name, ops, ["--times"] if a.times else [], a.limit)
                    if "failed" in got:
                        gave_up.add((day, name))
                        got.update(engine=name, round=r, day=day)
                        out.write(json.dumps(got) + "\n")
                        out.flush()
                        print(f"round {r} {day} {name}: {got['failed']}", flush=True)
                        continue
                    said = (got["trades"], got["quantity"], got["digest"])
                    if digests.setdefault(day, said) != said:
                        sys.exit(f"{day}: {name} traded differently: {said} against {digests[day]}")
                    if got.get("refused"):
                        sys.exit(f"{day}: {name} refused {got['refused']} orders")
                    got.update(engine=name, round=r, day=day, timed=a.times)
                    got["class"] = ENGINES[name][0]
                    out.write(json.dumps(got) + "\n")
                    out.flush()
                    if len(days) == 1:
                        print(f"round {r} {name:26} {got['nanos'] / 1e9:8.2f} s", flush=True)
            if len(days) > 1:
                print(f"round {r} done", flush=True)


if __name__ == "__main__":
    main()
