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
import math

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


INK, MUTED, PAPER, RULE, OURS, THEIRS = "#2B2724", "#6F6A63", "#F6F3EC", "#E2DCCF", "#B8693F", "#8D8A84"
ROWS = [
    ("Matching only", None, None),
    ("laicai, order book alone", "laicai-orders", None),
    ("lobster", "lobster", "laicai-orders"),
    ("orderbook-rs", "orderbook-rs", "laicai-orders"),
    ("Matching and settling every trade", None, None),
    ("laicai market, four threads", "laicai-floor x4 16k", None),
    ("exchange-core, default", "exchange-core base", "laicai-floor x4 16k"),
    ("exchange-core, for latency", "exchange-core latency", "laicai-floor x4 16k"),
    ("laicai market, one thread", "laicai-floor", "exchange-core base"),
]


def chart(path, rate, days, orders):
    """Orders a second over all the days, one dot an engine, on a log scale."""
    left, right, top, step = 250.0, 560.0, 70.0, 30.0
    low, high = math.log10(300_000), math.log10(30_000_000)
    x = lambda v: left + (math.log10(v) - low) / (high - low) * (right - left)
    height = top + step * len(ROWS) + 48
    title = "Orders a second, on the trades a real exchange settled"
    sub = f"{orders / 1e6:.1f} million orders from {days} days, 2022 to 2026. Every engine reported the same trades."
    out = [
        f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 720 {height:.0f}" font-family="\'Source Serif 4\', \'Iowan Old Style\', Georgia, serif" role="img" aria-label="{title}. {sub}">',
        f'<rect width="720" height="{height:.0f}" rx="6" fill="{PAPER}"/>',
        f'<text x="24" y="30" font-size="17" font-weight="600" fill="{INK}">{title}</text>',
        f'<text x="24" y="49" font-size="12.5" fill="{MUTED}">{sub}</text>',
    ]
    bottom = top + step * len(ROWS)
    for tick, name in ((1e6, "1M"), (3e6, "3M"), (1e7, "10M")):
        out.append(f'<line x1="{x(tick):.1f}" y1="{top:.1f}" x2="{x(tick):.1f}" y2="{bottom:.1f}" stroke="{RULE}" stroke-width="1"/>')
        out.append(f'<text x="{x(tick):.1f}" y="{bottom + 18:.1f}" font-size="12" fill="{MUTED}" text-anchor="middle">{name}</text>')
    out.append(f'<text x="{(left + right) / 2:.1f}" y="{bottom + 38:.1f}" font-size="11" fill="{MUTED}" text-anchor="middle">orders a second (log scale)</text>')
    for i, (label, engine, against) in enumerate(ROWS):
        y = top + step * i + step / 2
        if engine is None:
            out.append(f'<text x="24" y="{y + 4:.1f}" font-size="11" fill="{MUTED}" letter-spacing="0.6">{label.upper()}</text>')
            continue
        ours = engine.startswith("laicai")
        v = rate[engine]
        said = f"{v / 1e6:.1f}M /s" if v >= 1e6 else f"{v / 1e3:.0f}K /s"
        if against:
            behind = " than exchange-core" if ours else ""
            said += f"  ·  {rate[against] / v:.1f}× slower{behind}"
        out.append(f'<text x="{left - 14:.1f}" y="{y + 4:.1f}" font-size="12" fill="{INK}" text-anchor="end" font-weight="{600 if ours else 400}">{label}</text>')
        out.append(f'<line x1="{left:.1f}" y1="{y:.1f}" x2="{x(v):.1f}" y2="{y:.1f}" stroke="{OURS if ours else THEIRS}" stroke-width="2"/>')
        out.append(f'<circle cx="{x(v):.1f}" cy="{y:.1f}" r="6" fill="{OURS if ours else THEIRS}" stroke="{PAPER}" stroke-width="2"/>')
        out.append(f'<text x="{x(v) + 12:.1f}" y="{y + 4:.1f}" font-size="12" fill="{INK}" font-weight="600">{said}</text>')
    out.append("</svg>")
    with open(path, "w") as f:
        f.write("\n".join(out) + "\n")


def main():
    p = argparse.ArgumentParser()
    p.add_argument("results", nargs="+")
    p.add_argument("--least", type=int, default=100_000)
    p.add_argument("--chart", help="also draw orders a second into this SVG")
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

    if a.chart:
        chart(a.chart, {e: size.sum() / (median[e].sum() / 1e9) for e in engines}, len(days), size.sum())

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
