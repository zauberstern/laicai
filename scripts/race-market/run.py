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
exchange-core runs in a virtual machine of its own, 0.5.3 in Java 11 and
0.6.0 in Java 25 (JAVA25); it is given a
warm-up pass over a tenth of the day first, and only its second pass, in
a fresh engine, is timed. Needs cargo, and for exchange-core Maven and a
Java 11 to run it (JAVA11 says where; any later javac compiles it). CppTrader,
Liquibook, the Go order book and CoralME are built by others/build.sh, and
CoralME runs on a Java of 21 or later (JAVA21). Close everything else first.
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
BUILT = HERE / "others/build"
XC6 = HERE / "exchange-core-0.6"
JAVA25 = os.environ.get("JAVA25", "/usr/lib/jvm/java-25-openjdk-amd64/bin")
# What exchange-core 0.6.0's own build gives the virtual machine.
OPENED = ["--enable-native-access=ALL-UNNAMED"] + [
    f"--add-{how}=java.base/{what}=ALL-UNNAMED"
    for how, what in (
        ("exports", "sun.nio.ch"), ("exports", "jdk.internal.ref"), ("opens", "java.lang"),
        ("opens", "java.lang.reflect"), ("opens", "java.nio"), ("opens", "java.io"),
        ("opens", "sun.nio.ch"), ("opens", "jdk.internal.ref"),
    )
]
JAVA21 = os.environ.get("JAVA21", "/usr/lib/jvm/java-21-openjdk-amd64/bin")
JAVA11 = os.environ.get("JAVA11", "/usr/lib/jvm/java-11-openjdk-amd64/bin")

# name -> (class, command after the ops file)
ENGINES = {
    "laicai-orders": ("matching", ["rust", "laicai-orders"]),
    "lobster": ("matching", ["rust", "lobster"]),
    "orderbook-rs": ("matching", ["rust", "orderbook-rs"]),
    "matchcore": ("matching", ["rust", "matchcore"]),
    "cpptrader": ("matching", ["built", "cpptrader"]),
    "cpptrader native": ("matching", ["built", "cpptrader-native"]),
    "liquibook": ("matching", ["built", "liquibook"]),
    "liquibook native": ("matching", ["built", "liquibook-native"]),
    "go-orderbook": ("matching", ["built", "go-orderbook"]),
    "coralme": ("matching", ["coral"]),
    "laicai-venue": ("settled", ["rust", "laicai-venue"]),
    "laicai-venue x4": ("settled", ["rust", "laicai-venue", "--writers", "4"]),
    "laicai-floor": ("settled", ["rust", "laicai-floor"]),
    "laicai-floor x4": ("settled", ["rust", "laicai-floor", "--writers", "4"]),
    # As many orders in hand as exchange-core's default configuration has.
    "laicai-floor x4 16k": ("settled", ["rust", "laicai-floor", "--writers", "4", "--round", "16384"]),
    "exchange-core base": ("settled", ["java", "base"]),
    "exchange-core latency": ("settled", ["java", "latency"]),
    "exchange-core throughput": ("settled", ["java", "throughput"]),
    # 0.6.0 is a program of its own: another Java and another client. Its
    # "revelator" pipeline is new and called experimental by its makers.
    "exchange-core 0.6 base": ("settled", ["java25", "base"]),
    "exchange-core 0.6 latency": ("settled", ["java25", "latency"]),
    "exchange-core 0.6 revelator direct": ("settled", ["java25", "revelator-direct"]),
    "exchange-core 0.6 revelator latency": ("settled", ["java25", "revelator-latency"]),
    "exchange-core 0.6 throughput": ("settled", ["java25", "throughput"]),
}


def build(names):
    subprocess.run(["cargo", "build", "--release", "--quiet"], cwd=HERE, check=True)
    kinds = {ENGINES[n][1][0] for n in names}
    if kinds & {"built", "coral"} and not BUILT.exists():
        subprocess.run([str(HERE / "others/build.sh")], check=True)
    for kind, at, javac, release in (("java", XC, "javac", "11"), ("java25", XC6, f"{JAVA25}/javac", "25")):
        if kind not in kinds:
            continue
        if not (at / "lib").exists():
            subprocess.run(
                ["mvn", "-q", "dependency:copy-dependencies", "-DoutputDirectory=lib"], cwd=at, check=True)
        (at / "classes").mkdir(exist_ok=True)
        subprocess.run(
            [javac, "--release", release, "-nowarn", "-cp", "lib/*", "-d", "classes", "Race.java"],
            cwd=at, check=True, env=clean())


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
    elif kind == "built":
        cmd, where, env = [str(BUILT / rest[0]), ops], None, None
    elif kind == "coral":
        heap = os.environ.get("CORAL_HEAP", "6g")
        cmd = [f"{JAVA21}/java", f"-Xms{heap}", f"-Xmx{heap}", "-cp", str(BUILT / "coralme"), "Race", ops]
        where, env = None, clean()
    elif kind == "java25":
        cmd = [f"{JAVA25}/java", *OPENED, "-Xms6g", "-Xmx6g", "-cp", "classes:lib/*", "Race"]
        cmd += [ops, str(2**31 - 1), rest[0]]
        where, env = XC6, clean()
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
