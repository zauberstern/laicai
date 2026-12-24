#!/usr/bin/env python3
"""Reads a race over many days and says who was faster across them.

    scripts/race-market/across.py results.jsonl [--least 100000]

report.py asks whether one engine beat another on one day, from the
rounds of that day. This asks whether it does so day after day. The first
round is thrown away, and a day's time for an engine is the median of
its other rounds. For each pair that is compared:

- the time for all the days together, one engine's over the other's;
- the day in the middle, and how many days were won;
- a Wilcoxon signed-rank test over the days, two-sided, on the logarithm
  of each day's ratio, corrected over the pairs by Holm's method;
- a 95% interval for the ratio of the totals, from 10,000 resamples of
  the days.

A day with fewer than --least orders is timed in microseconds and says
more about how an engine starts than how it runs, so the tests are made
twice: over every day, and over the days with at least that many.
Needs numpy and scipy.
"""

import argparse
import collections
import json

import numpy as np
from scipy.stats import wilcoxon

from report import PAIRS

RESAMPLES = 10_000


def holm(ps):
    """The smallest p is held to alpha / m, the next to alpha / (m - 1), ..."""
    out, worst = [0.0] * len(ps), 0.0
    for rank, i in enumerate(sorted(range(len(ps)), key=lambda i: ps[i])):
        worst = max(worst, min(1.0, ps[i] * (len(ps) - rank)))
        out[i] = worst
    return out


def main():
    p = argparse.ArgumentParser()
    p.add_argument("results", nargs="+")
    p.add_argument("--least", type=int, default=100_000)
    a = p.parse_args()

    times = collections.defaultdict(lambda: collections.defaultdict(list))
    orders = {}
    for path in a.results:
        with open(path) as f:
            for line in f:
                row = json.loads(line)
                if row["round"] == 0:
                    continue
                times[row["day"]][row["engine"]].append(row["nanos"])
                orders[row["day"]] = row["ops"]
    days = sorted(times, key=lambda d: d.split("__")[-1])
    engines = sorted({e for d in days for e in times[d]})
    median = {e: np.array([np.median(times[d][e]) for d in days]) for e in engines}
    size = np.array([orders[d] for d in days])
    rounds = min(len(times[d][e]) for d in days for e in engines)
    print(f"{len(days)} days, {size.sum():,} orders, {rounds} rounds a day kept\n")

    print("| engine | seconds for all the days | orders a second |")
    print("|---|---|---|")
    for e in sorted(engines, key=lambda e: median[e].sum()):
        total = median[e].sum() / 1e9
        print(f"| {e} | {total:.1f} | {size.sum() / total:,.0f} |")

    rng = np.random.default_rng(1)
    for label, keep in (
        ("every day", size > 0),
        (f"days of {a.least:,} orders or more", size >= a.least),
    ):
        n = int(keep.sum())
        rows, ps = [], []
        for ours, theirs in PAIRS:
            if ours not in median or theirs not in median:
                continue
            x, y = median[ours][keep], median[theirs][keep]
            ratio = y / x
            pick = rng.integers(0, n, size=(RESAMPLES, n))
            low, high = np.percentile(y[pick].sum(axis=1) / x[pick].sum(axis=1), [2.5, 97.5])
            ps.append(wilcoxon(np.log(ratio)).pvalue)
            rows.append((ours, theirs, y.sum() / x.sum(), low, high, np.median(ratio), int((ratio > 1).sum())))
        print(f"\nTimes as fast as the other engine, {label} ({n} days, {size[keep].sum():,} orders)\n")
        print("| laicai | against | all days together | 95% interval | the middle day | days won | p, Holm |")
        print("|---|---|---|---|---|---|---|")
        for (ours, theirs, all_, low, high, mid, won), q in zip(rows, holm(ps)):
            print(f"| {ours} | {theirs} | {all_:.2f} | {low:.2f} to {high:.2f} | {mid:.2f} | {won} of {n} | {q:.2g} |")

    print("\nBy year, all days together\n")
    years = sorted({d.split("__")[-1][:4] for d in days})
    year = np.array([d.split("__")[-1][:4] for d in days])
    shown = [pair for pair in PAIRS if pair[0] in median and pair[1] in median]
    print("| year | days | orders | " + " | ".join(f"{o} / {t}" for o, t in shown) + " |")
    print("|---|---|---|" + "---|" * len(shown))
    for y in years:
        k = year == y
        cells = " | ".join(f"{median[t][k].sum() / median[o][k].sum():.2f}" for o, t in shown)
        print(f"| {y} | {int(k.sum())} | {size[k].sum():,} | {cells} |")


if __name__ == "__main__":
    main()
