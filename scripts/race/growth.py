#!/usr/bin/env python3
"""Does laicai slow down as its history grows?

    scripts/race/growth.py [--rounds 3] [--dir target/race-data]

Posts two million transfers between a million accounts, then twenty
million, to a book that keeps everything in memory and to one that keeps
settled history on disk, and kills and restarts each. This is the last check
of docs/decisions/0017: with history on disk, restart, the slowest batch and
memory should not follow history. Rounds alternate which goes first.
Rewrites docs/bench/growth.json and prints a table. Linux only, because it
asks /proc about memory. Needs 15 GB of memory and 20 GB of disk.
"""

import argparse
import json
import os
import pathlib
import statistics
import subprocess
import sys

from run import FULL, HERE, ROOT, Embedded, round_of

sys.path.insert(0, str(HERE.parent / "real"))
from report import OUT, machine, percentile  # noqa: E402

ACCOUNTS = 1_000_000
SIZES = {"2 million": 245 * FULL, "20 million": 2_450 * FULL}
NAMES = {"laicai": "in memory", "pages": "history on disk"}
FIGURES = {
    "per_second": lambda r: r["transfers"] * 1e9 / r["post_ns"],
    "batch_p99_ms": lambda r: percentile(r["batch_ns"], 99) / 1e6,
    "batch_slowest_ms": lambda r: max(r["batch_ns"]) / 1e6,
    "restart_ms": lambda r: r["restart_ns"] / 1e6,
    "memory_mb": lambda r: r["memory"] / 1e6,
    "memory_after_restart_mb": lambda r: r["memory_after_restart"] / 1e6,
    "disk_mb": lambda r: r["bytes"] / 1e6,
}


def main():
    args = argparse.ArgumentParser()
    args.add_argument("--rounds", type=int, default=3)
    args.add_argument("--dir", type=pathlib.Path, default=ROOT / "target" / "race-data")
    args = args.parse_args()
    directory = args.dir.resolve()
    directory.mkdir(parents=True, exist_ok=True)
    subprocess.run(
        ["cargo", "build", "--release", "--quiet", "--manifest-path", HERE / "Cargo.toml"],
        check=True,
        env=dict(os.environ, CARGO_TARGET_DIR=str(ROOT / "target" / "race")),
    )
    engines = [Embedded(name, directory) for name in NAMES]
    kept = {name: {size: [] for size in SIZES} for name in NAMES}
    for n in range(args.rounds):
        for size, transfers in SIZES.items():
            shape = {"kind": "spread", "accounts": ACCOUNTS, "transfers": transfers, "batch": FULL}
            balances = []
            for engine in engines[n % 2 :] + engines[: n % 2]:
                measured, found = round_of(engine, shape)
                engine.fresh()
                balances.append(found)
                kept[engine.name][size].append(measured)
                print(f"{n + 1}/{args.rounds} {size} {engine.name}: "
                      + ", ".join(f"{k} {f(measured):,.0f}" for k, f in FIGURES.items()), file=sys.stderr, flush=True)
            if balances[0] != balances[1]:
                sys.exit(f"{size}: the two do not agree on the balances")
    report = {"machine": machine(), "rounds": args.rounds, "accounts": ACCOUNTS, "batch": FULL, "transfers": SIZES, "books": {}}
    for name, sizes in kept.items():
        rows = report["books"][NAMES[name]] = {}
        for figure, of in FIGURES.items():
            small, large = (sorted(of(r) for r in sizes[size]) for size in SIZES)
            row = {size: [round(v, 1) for v in all_of] for size, all_of in zip(SIZES, (small, large))}
            row["times"] = round(statistics.median(large) / statistics.median(small), 2)
            rows[figure] = row
            print(f"{NAMES[name]:16} {figure:24} {statistics.median(small):>12,.1f} {statistics.median(large):>12,.1f}  x{row['times']}")
    (OUT / "growth.json").write_text(json.dumps(report, indent=1) + "\n")


if __name__ == "__main__":
    main()
