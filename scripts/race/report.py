#!/usr/bin/env python3
"""Turns a race into docs/bench/race.json and its two charts.

    scripts/race/report.py <results.json> [name]

With a name, writes <name>.json, <name>-post.svg and <name>-restart.svg.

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
    "served": "laicai, behind a socket",
    "sqlite": "SQLite",
    "sqlite-indexed": "SQLite, indexed",
    "postgres": "PostgreSQL",
    "postgres-indexed": "PostgreSQL, indexed",
}


OURS = ("laicai", "laicai, history on disk", "laicai, behind a socket")
# What the others are held to beside laicai with everything in memory.
AGAINST = {"against_disk": OURS[1], "against_served": OURS[2]}
MEASURES = ("post", "batch_median", "batch_p99", "restart", "statement")
# Until every account can be asked for. The others answer the first question
# no sooner than any other; laicai does, so it is held to this as well.
WHOLE = ("back",)


def standings(engines, measure, rng):
    """The usual summary, and the others' standing against laicai's other ways to run."""
    out = summary(engines, measure, rng)
    others = {name: e for name, e in engines.items() if name not in OURS}
    for against, ours in AGAINST.items():
        if ours in engines:
            for name, row in summary({"laicai": engines[ours], **others}, measure, rng).items():
                if name != "laicai":
                    out[name][against] = {k: row[k] for k in ("times_laicai", "times_low", "times_high", "p")}
    return out


def judge(workloads, measures):
    """Marks each comparison with another ledger faster, slower or tie, for laicai."""
    found = [
        row
        for workload in workloads.values()
        for measure in measures
        for name, engine in workload.get(measure, {}).items()
        if name not in OURS
        for row in (engine, *map(engine.get, AGAINST))
        if row
    ]
    held = 0
    for rank, row in enumerate(sorted(found, key=lambda row: row["p"])):
        held = max(held, min(1, row["p"] * (len(found) - rank)))
        row["p_corrected"] = held
        row["laicai_is"] = "tie" if held > 0.05 else "faster" if row["times_laicai"] > 1 else "slower"
    return len(found)


def main(path, called="race"):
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
            "shape": dict(workload["shape"], kind=pathlib.Path(workload["shape"]["kind"]).name, transfers=transfers),
            "post": post,
            "batch_median": standings(engines, lambda e: [statistics.median(r["batch_ns"]) for r in e], rng),
            "batch_p99": standings(engines, lambda e: [percentile(r["batch_ns"], 99) for r in e], rng),
            "restart": standings(engines, lambda e: [r["restart_ns"] for r in e], rng),
            "back": standings(engines, lambda e: [r["back_ns"] for r in e], rng),
            "disk_bytes": {key: round(statistics.median(r["bytes"] for r in e)) for key, e in engines.items()},
        }
        speaking = {name: e for name, e in engines.items() if e[0].get("statement_ns")}
        if speaking:
            statement = standings(speaking, lambda e: [statistics.median(r["statement_ns"]) for r in e], rng)
            report["workloads"][name]["statement"] = statement
    report["comparisons"] = judge(report["workloads"], MEASURES)
    report["comparisons_until_all_is_back"] = judge(report["workloads"], WHOLE)
    (OUT / f"{called}.json").write_text(json.dumps(report, indent=1, sort_keys=True) + "\n")
    main_event = report["workloads"].get("spread") or next(iter(report["workloads"].values()))
    shape = main_event["shape"]
    what = f"{shape['transfers']:,} transfers between {shape['accounts']:,} accounts"
    bars(
        main_event["post"],
        "Transfers a second, each batch on the disk before it counts",
        f"{what}, {shape['batch']:,} to a batch, every engine through its native client.",
        f"{called}-post.svg",
        lambda row: row["per_second"],
        lambda v: f"{human(v)} /s",
        "rate",
        left=180,
    )
    bars(
        main_event["restart"],
        "From killed to the first balance",
        f"After {what}.",
        f"{called}-restart.svg",
        lambda row: row["median_ns"],
        duration,
        "time",
        left=180,
    )
    for name, w in report["workloads"].items():
        print(f"\n{name} {w['shape']}")
        for engine in w["post"]:
            told = [
                f"{engine:24} {w['post'][engine]['per_second']:>9,}/s",
                f"{w['disk_bytes'][engine] / 1e6:>7,.0f} MB",
            ]
            for measure in MEASURES + WHOLE:
                row = w.get(measure, {}).get(engine)
                if row:
                    stands = "/".join(
                        f"x{r['times_laicai']}{'' if r['laicai_is'] == 'faster' else ' ' + r['laicai_is'].upper()}"
                        for r in (row, *map(row.get, AGAINST))
                        if r and "laicai_is" in r
                    )
                    told.append(f"{measure} {duration(row['median_ns'])} {stands}")
            print("  " + " | ".join(told))


if __name__ == "__main__":
    main(*sys.argv[1:])
