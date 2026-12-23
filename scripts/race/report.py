#!/usr/bin/env python3
"""Turns a race into docs/bench/race.json and its two charts.

    scripts/race/report.py <results.json>

The statistics are those of scripts/real/report.py: medians over rounds,
95% bootstrap intervals, and an exact Mann-Whitney test of every engine
against laicai. Standard library only.
"""

import json
import pathlib
import random
import statistics
import sys

sys.path.insert(0, str(pathlib.Path(__file__).resolve().parent.parent / "real"))
from report import OUT, bars, duration, human, machine, percentile, summary  # noqa: E402

NAMES = {
    "laicai": "laicai",
    "tigerbeetle": "TigerBeetle",
    "tigerbeetle-4": "TigerBeetle, 4 clients",
    "sqlite": "SQLite",
    "postgres": "PostgreSQL",
}


def main(path):
    results = json.loads(pathlib.Path(path).read_text())
    rng = random.Random(20_261_223)
    report = {
        "machine": machine(),
        "rounds": results["rounds"],
        "versions": results["versions"],
        "one_small_sync_ns": results["sync_ns"],
        "workloads": {},
    }
    for name, workload in results["workloads"].items():
        engines = {NAMES[key]: rounds for key, rounds in workload["engines"].items()}
        transfers = engines["laicai"][0]["transfers"]
        post = summary(engines, lambda e: [r["post_ns"] for r in e], rng)
        for row in post.values():
            row["per_second"] = round(transfers * 1e9 / row["median_ns"])
        report["workloads"][name] = {
            "shape": dict(workload["shape"], transfers=transfers),
            "post": post,
            "batch_median": summary(engines, lambda e: [statistics.median(r["batch_ns"]) for r in e], rng),
            "batch_p99": summary(engines, lambda e: [percentile(r["batch_ns"], 99) for r in e], rng),
            "restart": summary(engines, lambda e: [r["restart_ns"] for r in e], rng),
            "disk_bytes": {key: round(statistics.median(r["bytes"] for r in e)) for key, e in engines.items()},
        }
    (OUT / "race.json").write_text(json.dumps(report, indent=1, sort_keys=True) + "\n")
    main_event = report["workloads"].get("spread") or next(iter(report["workloads"].values()))
    shape = main_event["shape"]
    what = f"{shape['transfers']:,} transfers between {shape['accounts']:,} accounts"
    bars(
        main_event["post"],
        "Transfers a second, each batch on the disk before it counts",
        f"{what}, {shape['batch']:,} to a batch, every engine through its native client.",
        "race-post.svg",
        lambda row: row["per_second"],
        lambda v: f"{human(v)} /s",
        "rate",
        left=160,
    )
    bars(
        main_event["restart"],
        "From killed to answering again",
        f"After {what}.",
        "race-restart.svg",
        lambda row: row["median_ns"],
        duration,
        "time",
        left=160,
    )
    for name, w in report["workloads"].items():
        print(f"\n{name} {w['shape']}")
        for engine in w["post"]:
            p, m, t, r = (w[k][engine] for k in ("post", "batch_median", "batch_p99", "restart"))
            print(
                f"  {engine:24} {p['per_second']:>9,}/s x{p.get('times_laicai', 1)} ({p.get('times_low', '')}-{p.get('times_high', '')}) p={p.get('p', 0):.3f}"
                f" | batch {duration(m['median_ns'])} p99 {duration(t['median_ns'])} x{t.get('times_laicai', 1)} p={t.get('p', 0):.3f}"
                f" | back {duration(r['median_ns'])} | {w['disk_bytes'][engine] / 1e6:,.0f} MB"
            )


if __name__ == "__main__":
    main(sys.argv[1])
