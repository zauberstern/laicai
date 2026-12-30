#!/usr/bin/env python3
"""The race on days nobody had raced: tables, and a picture.

    scripts/race-market/fresh.py docs/bench/race-market-fresh.jsonl docs/bench/race-market-fresh.svg

One file holds the rows of every engine as run.py wrote them, those that only
match and those that settle. A session's time is the median of its rounds
but the first (an engine that ran once has that one), times as fast is all the
sessions together, the interval is from 10,000 resamples of the sessions,
and p is a two-sided Wilcoxon signed-rank test over the sessions' ratios with
Holm's correction over the rivals of one class. An engine that was built or
configured in several ways counts as it was fastest over all of them.
Needs numpy and scipy.
"""

import collections
import json
import math
import pathlib
import sys

import numpy as np
from scipy.stats import wilcoxon

sys.path.insert(0, str(pathlib.Path(__file__).resolve().parent.parent))
import logos  # noqa: E402
from across import holm  # noqa: E402

MARKETS = [
    ("CME futures", "every order, as it was sent", ("es", "mnq", "gc", "mgc")),
    ("Kalshi", "every change at every price", ("l2",)),
    ("Hyperliquid™, perpetuals", "fills", ("hl",)),
    ("Hyperliquid™, stocks and goods", "fills of the venue xyz", ("xyz",)),
    ("Hyperliquid™, spot", "fills", ("spot",)),
    ("Hyperliquid™, outcomes", "fills", ("hip4",)),
    ("Polymarket", "fills of two exchanges", ("v1", "v2")),
]
CLASSES = {
    "matching": ("laicai-orders", ["cpptrader native", "cpptrader", "liquibook native", "liquibook", "matchcore", "coralme", "go-orderbook", "orderbook-rs", "lobster"]),
    "settled": ("laicai-floor x4 16k", ["exchange-core 0.6 revelator latency", "exchange-core 0.6 revelator direct", "exchange-core 0.6 latency", "exchange-core 0.6 base", "laicai-floor x4", "laicai-floor"]),
}
INK, MUTED, PAPER, RULE, OURS, DEEP = "#2B2724", "#6F6A63", "#F6F3EC", "#E2DCCF", "#B8693F", "#5A2E17"


def read(path):
    rounds, asks, gave_up = collections.defaultdict(dict), {}, {}
    for line in pathlib.Path(path).read_text().splitlines():
        row = json.loads(line)
        key = row["engine"], row["day"]
        if "failed" in row:
            gave_up[key] = row["failed"]
        else:
            rounds[key][row["round"]] = row["nanos"]
            asks[row["day"]] = row["ops"]
    median = {}
    for key, times in rounds.items():
        kept = [ns for r, ns in times.items() if r] or list(times.values())
        median[key] = float(np.median(kept))
    return median, asks, {k: v for k, v in gave_up.items() if k not in median}


def compare(median, days, ours, theirs):
    days = [d for d in days if (ours, d) in median and (theirs, d) in median]
    if not days:
        return None
    x = np.array([median[ours, d] for d in days])
    y = np.array([median[theirs, d] for d in days])
    pick = np.random.default_rng(1).integers(0, len(days), size=(10_000, len(days)))
    low, high = np.percentile(y[pick].sum(axis=1) / x[pick].sum(axis=1), [2.5, 97.5])
    return {"times": y.sum() / x.sum(), "low": low, "high": high, "won": int((y > x).sum()), "of": len(days),
            "least": (y / x).min(), "p": wilcoxon(np.log(y / x)).pvalue if len(days) > 5 else float("nan")}


def main():
    median, asks, gave_up = read(sys.argv[1])
    where = {day: next(m for m in MARKETS if day.split("-")[0] in m[2]) for day in asks}
    best = {}
    for name, (ours, rivals) in CLASSES.items():
        rivals = [r for r in rivals if any(e == r for e, _ in median)]
        if not rivals:
            continue
        got = {r: compare(median, asks, ours, r) for r in rivals}
        ps = holm([got[r]["p"] for r in rivals])
        print(f"\n| {ours} against | all sessions together | 95% interval | sessions won | least on any | p, Holm |\n|---|---:|---:|---:|---:|---:|")
        for r, p in zip(rivals, ps):
            g = got[r]
            print(f"| {r} | {g['times']:.2f} | {g['low']:.2f} to {g['high']:.2f} | {g['won']} of {g['of']} | {g['least']:.2f} | {p:.1e} |")
        print("\n| | asks | sessions | " + " | ".join(rivals) + " |\n|---|---:|---:|" + "---:|" * len(rivals))
        for market in MARKETS:
            days = [d for d in asks if where[d] is market]
            cells = [compare(median, days, ours, r) for r in rivals]
            print(f"| {market[0]} | {sum(asks[d] for d in days) / 1e6:.1f}M | {len(days)} | " + " | ".join(f"{c['times']:.2f}" + ("" if c["of"] == len(days) else f" ({c['of']})") if c else "did not finish" for c in cells) + " |")
        others = [r for r in rivals if not r.startswith("laicai")]
        # The rival that was fastest over all, which has to have finished them all.
        whole = [r for r in others if got[r]["of"] == len(asks)] or others
        best[name] = min(whole, key=lambda r: got[r]["times"])
        done = [d for d in asks if (ours, d) in median]
        rate = sum(asks[d] for d in done) / sum(median[ours, d] for d in done) * 1e9
        print(f"\nfastest rival: {best[name]}; {ours}: {len(done)} of {len(asks)} sessions, {rate:,.0f} asks a second")
    print(f"\n{len(asks)} sessions, {sum(asks.values()):,} asks")
    for (engine, day), why in sorted(gave_up.items()):
        print(f"  {engine} on {day}: {why}")
    if len(sys.argv) > 2:
        draw(sys.argv[2], median, asks, where, best)


def draw(path, median, asks, where, best):
    left, right, top, step = 330.0, 690.0, 104.0, 48.0
    bottom = top + step * len(MARKETS)
    low, high = math.log(0.4), math.log(4)
    x = lambda v: left + (math.log(v) - low) / (high - low) * (right - left)
    title = f"{sum(asks.values()) / 1e6:.0f} million orders nobody had raced, in seven kinds of market"
    against = {"matching": "CppTrader, tuned for this machine", "settled": "exchange-core 0.6.0 with its new pipeline"}
    said, body = [], []
    parties = [m[0].split(",")[0].split(" ")[0] for m in MARKETS]
    for i, market in enumerate(MARKETS):
        y = top + step * i + step / 2
        if i == 0 or parties[i] != parties[i - 1]:
            rows = parties.count(parties[i])
            body.append(logos.mark(parties[i].strip("™"), 24, y + step * (rows - 1) / 2 - 11, 22))
            if i:
                body.append(f'<line x1="24" y1="{y - step / 2:.1f}" x2="{right:.0f}" y2="{y - step / 2:.1f}" stroke="{RULE}" stroke-width="1"/>')
        days = [d for d in asks if where[d] is market]
        body.append(f'<text x="62" y="{y - 3:.1f}" font-size="13.5" font-weight="600" fill="{INK}">{market[0]}</text>')
        body.append(f'<text x="62" y="{y + 13:.1f}" font-size="11.5" fill="{MUTED}">{sum(asks[d] for d in days) / 1e6:.0f} million, {market[1]}</text>')
        words = []
        for name, colour, dy in (("settled", DEEP, 9), ("matching", OURS, -4)):
            if name not in best:
                continue
            got = compare(median, days, CLASSES[name][0], best[name])
            body.append(f'<line x1="{x(max(0.4, got["low"])):.1f}" y1="{y + dy:.1f}" x2="{x(min(4, got["high"])):.1f}" y2="{y + dy:.1f}" stroke="{colour}" stroke-width="2.5"/>')
            body.append(f'<circle cx="{x(got["times"]):.1f}" cy="{y + dy:.1f}" r="6" fill="{colour}" stroke="{PAPER}" stroke-width="2"/>')
            body.append(f'<text x="{x(min(4, got["high"])) + 9:.1f}" y="{y + dy + 4:.1f}" font-size="12" font-weight="600" fill="{INK}" stroke="{PAPER}" stroke-width="4" paint-order="stroke">{got["times"]:.1f}×</text>')
            words.append(f"{'order book' if name == 'matching' else 'settled market'} {got['times']:.1f} times")
        said.append(f"{market[0]}: {', '.join(words)}")
    out = [
        f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 720 {bottom + 40:.0f}" font-family="\'Source Serif 4\', \'Iowan Old Style\', Georgia, serif" role="img" aria-label="{title}. {"; ".join(said)}.">',
        f'<rect width="720" height="{bottom + 40:.0f}" rx="6" fill="{PAPER}"/>',
        f'<text x="24" y="32" font-size="18" font-weight="600" fill="{INK}">{title}</text>',
        f'<circle cx="30" cy="51" r="5" fill="{OURS}"/><text x="42" y="55" font-size="12.5" fill="{MUTED}">the order book alone, against the fastest of seven: {against["matching"]}</text>',
        f'<circle cx="30" cy="69" r="5" fill="{DEEP}"/><text x="42" y="73" font-size="12.5" fill="{MUTED}">matching and settling every trade, against {against["settled"]}</text>',
    ]
    for tick in (0.5, 1, 2, 3):
        out.append(f'<line x1="{x(tick):.1f}" y1="{top - 6:.1f}" x2="{x(tick):.1f}" y2="{bottom:.1f}" stroke="{INK if tick == 1 else RULE}" stroke-width="1"/>')
        out.append(f'<text x="{x(tick):.1f}" y="{bottom + 18:.1f}" font-size="12" fill="{MUTED}" text-anchor="middle">{tick}×</text>')
    out.append(f'<text x="{x(1):.1f}" y="{top - 12:.1f}" font-size="11.5" font-style="italic" fill="{MUTED}" text-anchor="middle">the other engine</text>')
    pathlib.Path(path).write_text("\n".join(filter(None, out + body + ["</svg>"])) + "\n")


if __name__ == "__main__":
    main()
