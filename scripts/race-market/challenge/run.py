#!/usr/bin/env python3
"""Races engines through the public matching benchmark, taking turns.

    run.py HARNESS_DIR out.jsonl a.so b.so ... [--rounds 10]

The benchmark's own script runs one engine to the end and then the next, so
a machine that slows down in between favours one of them. This gives every
engine one run a round. Each run is the benchmark's program, which stops the
race if an answer is not the published one. `report` prints the middle speed
of each engine in each scenario:

    run.py HARNESS_DIR out.jsonl --report

Each engine hands its answers over through the benchmark's own queue, or
through one it brings itself. To race them over ours instead:

    run.py HARNESS_DIR out.jsonl a.so b.so ... --queue libqueue.so
"""

import argparse
import collections
import json
import pathlib
import statistics
import subprocess
import sys
import tempfile

SCENARIOS = ["static", "normal", "swing-25", "swing-40", "flash-crash"]


def one(home, engine, scenario, cores):
    results = home / "results"
    before = set(results.glob("*.json"))
    said = subprocess.run(
        ["./harness", "--engine", str(engine), "--scenario", scenario, "--mode", "perf",
         "--matcher-core", str(cores[0]), "--drainer-core", str(cores[1])],
        cwd=home, capture_output=True, text=True, check=False)
    new = set(results.glob("*.json")) - before
    if said.returncode or len(new) != 1 or "Verdict: VALID" not in said.stdout:
        sys.exit(f"{engine.name}, {scenario}: not valid\n{said.stdout[-800:]}{said.stderr[-400:]}")
    return json.loads(new.pop().read_text())


def over(queue, engine, room):
    """The same engine with another queue under it: a library with nothing in it but the two."""
    made = room / f"{engine.stem.removesuffix('_adapter')}+queue_adapter.so"
    subprocess.run(["gcc", "-shared", "-Wl,--no-as-needed", "-o", made, queue.resolve(), engine], check=True)
    return made


def report(path):
    speeds = collections.defaultdict(lambda: collections.defaultdict(list))
    for line in path.read_text().splitlines():
        run = json.loads(line)
        speeds[run["name"]][run["at"]].append(run["speed"])
    middle = {name: {s: statistics.median(v[s]) for s in SCENARIOS} for name, v in speeds.items()}
    print("| million messages a second |", " | ".join(SCENARIOS), "| slowest |")
    print("|---|" + "---:|" * (len(SCENARIOS) + 1))
    for name, at in sorted(middle.items(), key=lambda m: -min(m[1].values())):
        print(f"| {name} |", " | ".join(f"{at[s]:.2f}" for s in SCENARIOS), f"| {min(at.values()):.2f} |")
    print(f"\n{min(len(v) for s in speeds.values() for v in s.values())} runs of each")


def main():
    args = argparse.ArgumentParser()
    args.add_argument("home", type=pathlib.Path)
    args.add_argument("out", type=pathlib.Path)
    args.add_argument("engines", nargs="*", type=pathlib.Path)
    args.add_argument("--rounds", type=int, default=10)
    args.add_argument("--cores", type=int, nargs=2, default=[2, 3])
    args.add_argument("--report", action="store_true")
    args.add_argument("--queue", type=pathlib.Path)
    args = args.parse_args()
    if not args.report:
        engines = [e.resolve() for e in args.engines]
        if args.queue:
            room = pathlib.Path(tempfile.mkdtemp())
            engines = [over(args.queue, e, room) for e in engines]
        with args.out.open("a") as out:
            for turn in range(args.rounds):
                for scenario in SCENARIOS:
                    for place in range(len(engines)):
                        engine = engines[(place + turn) % len(engines)]
                        run = one(args.home, engine, scenario, args.cores)
                        name = engine.stem.removeprefix("lib").removesuffix("_adapter")
                        speed = run["throughput_msgs_per_s"] / 1e6
                        out.write(json.dumps({"name": name, "at": scenario, "speed": speed}) + "\n")
                        out.flush()
    report(args.out)


if __name__ == "__main__":
    main()
