#!/usr/bin/env python3
"""Turns a race into docs/bench/race.json and its two charts.

    scripts/race/report.py <results.json>

The statistics are those of scripts/real/report.py: medians over rounds,
95% bootstrap intervals, and an exact Mann-Whitney test of every engine
against laicai, once with history in memory and once with it on disk. That
is dozens of tests, of which a few would come out by luck, so a verdict of
faster or slower is given on p values corrected for all of them (Holm, 1979)
and everything else is a tie. Standard library only.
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
    "pages": "laicai, history on disk",
    "tigerbeetle": "TigerBeetle",
    "tigerbeetle-4": "TigerBeetle, 4 clients",
    "sqlite": "SQLite",
    "postgres": "PostgreSQL",
}


OURS = ("laicai", "laicai, history on disk")
MEASURES = ("post", "batch_median", "batch_p99", "restart")


def standings(engines, measure, rng):
    """The usual summary, and the others' standing against laicai with its history on disk."""
    on_disk = OURS[1]
    out = summary(engines, measure, rng)
    if on_disk in engines:
        others = {name: e for name, e in engines.items() if name not in OURS}
        for name, row in summary({"laicai": engines[on_disk], **others}, measure, rng).items():
            if name != "laicai":
                out[name]["against_disk"] = {k: row[k] for k in ("times_laicai", "times_low", "times_high", "p")}
    return out


def judge(workloads):
    """Marks each comparison with another ledger faster, slower or tie, for laicai."""
    found = [
        row
        for workload in workloads.values()
        for measure in MEASURES
        for name, engine in workload[measure].items()
        if name not in OURS
        for row in (engine, engine.get("against_disk"))
        if row
    ]
    held = 0
    for rank, row in enumerate(sorted(found, key=lambda row: row["p"])):
        held = max(held, min(1, row["p"] * (len(found) - rank)))
        row["p_corrected"] = held
        row["laicai_is"] = "tie" if held > 0.05 else "faster" if row["times_laicai"] > 1 else "slower"
    return len(found)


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
        post = standings(engines, lambda e: [r["post_ns"] for r in e], rng)
        for row in post.values():
            row["per_second"] = round(transfers * 1e9 / row["median_ns"])
        report["workloads"][name] = {
            "shape": dict(workload["shape"], transfers=transfers),
            "post": post,
            "batch_median": standings(engines, lambda e: [statistics.median(r["batch_ns"]) for r in e], rng),
            "batch_p99": standings(engines, lambda e: [percentile(r["batch_ns"], 99) for r in e], rng),
            "restart": standings(engines, lambda e: [r["restart_ns"] for r in e], rng),
            "disk_bytes": {key: round(statistics.median(r["bytes"] for r in e)) for key, e in engines.items()},
        }
    report["comparisons"] = judge(report["workloads"])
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
        left=180,
    )
    bars(
        main_event["restart"],
        "From killed to answering again",
        f"After {what}.",
        "race-restart.svg",
        lambda row: row["median_ns"],
        duration,
        "time",
        left=180,
    )
    for name, w in report["workloads"].items():
        print(f"\n{name} {w['shape']}")
        for engine in w["post"]:
            p, m, t, r = (w[k][engine] for k in ("post", "batch_median", "batch_p99", "restart"))
            print(
                f"  {engine:24} {p['per_second']:>9,}/s x{p.get('times_laicai', 1)} ({p.get('times_low', '')}-{p.get('times_high', '')}) p={p.get('p', 0):.3f}"
                f" {p.get('laicai_is', '')}/{p.get('against_disk', {}).get('laicai_is', '')}"
                f" | batch {duration(m['median_ns'])} p99 {duration(t['median_ns'])} x{t.get('times_laicai', 1)} p={t.get('p', 0):.3f}"
                f" {t.get('laicai_is', '')}/{t.get('against_disk', {}).get('laicai_is', '')}"
                f" | back {duration(r['median_ns'])} {r.get('laicai_is', '')}/{r.get('against_disk', {}).get('laicai_is', '')} | {w['disk_bytes'][engine] / 1e6:,.0f} MB"
            )


if __name__ == "__main__":
    main(sys.argv[1])
