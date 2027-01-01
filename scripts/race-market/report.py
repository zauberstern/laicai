#!/usr/bin/env python3
"""Reads what run.py wrote and says who was faster, and how sure that is.

    scripts/race-market/report.py results.jsonl [more.jsonl ...]

The first round of each day is thrown away. For each engine: the median
time and a 95% interval for it from 10,000 bootstrap resamples. For each
pair that is compared: the ratio of the medians with its bootstrap
interval, and an exact two-sided Mann-Whitney test. All the tests of all
the days are then corrected together by Holm's method, so that the more
pairs are compared the harder each has to try. Needs numpy and scipy.
"""

import collections
import json
import sys

import numpy as np
from scipy.stats import mannwhitneyu

# laicai's engine, then the engines it is held against, in each class.
PAIRS = [
    ("laicai-orders", "lobster"),
    ("laicai-orders", "orderbook-rs"),
    ("laicai-orders", "cpptrader"),
    ("laicai-orders", "cpptrader native"),
    ("laicai-orders", "liquibook"),
    ("laicai-orders", "liquibook native"),
    ("laicai-orders", "matchcore"),
    ("laicai-orders", "coralme"),
    ("laicai-orders", "go-orderbook"),
    ("laicai-floor x4 16k", "exchange-core 0.6 base"),
    ("laicai-floor x4 16k", "exchange-core 0.6 latency"),
    ("laicai-floor x4 16k", "exchange-core 0.6 revelator direct"),
    ("laicai-floor x4 16k", "exchange-core 0.6 revelator latency"),
    ("laicai-floor", "exchange-core 0.6 revelator latency"),
    ("laicai-venue x4", "exchange-core base"),
    ("laicai-venue x4", "exchange-core latency"),
    ("laicai-venue", "exchange-core base"),
    ("laicai-venue", "exchange-core latency"),
    ("laicai-floor x4 16k", "exchange-core base"),
    ("laicai-floor x4 16k", "exchange-core latency"),
    ("laicai-floor x4", "exchange-core base"),
    ("laicai-floor x4", "exchange-core latency"),
    ("laicai-floor", "exchange-core base"),
    ("laicai-floor", "exchange-core latency"),
]
RESAMPLES = 10_000


def interval(rng, draw):
    return np.percentile([draw(rng) for _ in range(RESAMPLES)], [2.5, 97.5])


def main():
    runs = collections.defaultdict(list)
    ops = {}
    for path in sys.argv[1:]:
        for line in open(path):
            r = json.loads(line)
            if r["round"] == 0 or r.get("timed"):
                continue
            runs[r["day"], r["engine"]].append(r["nanos"] / 1e9)
            ops[r["day"]] = r["ops"]
    rng = np.random.default_rng(20260309)
    days = sorted(ops)
    for day in days:
        print(f"\n{day}: {ops[day]:,} orders\n")
        print("| engine | runs | median s | 95% interval | orders a second |")
        print("|---|---|---|---|---|")
        for (d, engine), times in runs.items():
            if d != day:
                continue
            t = np.array(times)
            lo, hi = interval(rng, lambda g: np.median(g.choice(t, len(t))))
            m = np.median(t)
            print(f"| {engine} | {len(t)} | {m:.2f} | {lo:.2f} to {hi:.2f} | {ops[day] / m:,.0f} |")
    tests = []
    for day in days:
        for ours, theirs in PAIRS:
            a, b = np.array(runs[day, ours]), np.array(runs[day, theirs])
            if not len(a) or not len(b):
                continue
            ratio = np.median(b) / np.median(a)
            lo, hi = interval(
                rng, lambda g: np.median(g.choice(b, len(b))) / np.median(g.choice(a, len(a)))
            )
            p = mannwhitneyu(a, b, alternative="two-sided", method="exact").pvalue
            tests.append([day, ours, theirs, ratio, lo, hi, p])
    # Holm: the smallest p is held to alpha / m, the next to alpha / (m - 1), ...
    order = sorted(range(len(tests)), key=lambda i: tests[i][6])
    worst = 0.0
    for rank, i in enumerate(order):
        worst = max(worst, min(1.0, tests[i][6] * (len(tests) - rank)))
        tests[i].append(worst)
    print("\nTimes as fast as the other engine (above 1, laicai is faster)\n")
    print("| day | laicai | against | times as fast | 95% interval | p | p, Holm |")
    print("|---|---|---|---|---|---|---|")
    for day, ours, theirs, ratio, lo, hi, p, holm in tests:
        print(f"| {day} | {ours} | {theirs} | {ratio:.2f} | {lo:.2f} to {hi:.2f} | {p:.4f} | {holm:.4f} |")


if __name__ == "__main__":
    main()
