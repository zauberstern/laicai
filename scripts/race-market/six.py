#!/usr/bin/env python3
"""The six records side by side: a table, and a picture.

    scripts/race-market/six.py docs/bench/campaign docs/bench/race-market-six.svg

The directory holds, for each record, NAME.jsonl with the engines that
settle and NAME-m.jsonl with those that only match, as run.py wrote them.
lobster on Hyperliquid's fills ran once, in hl-lobster.jsonl. A day's time
is the median of its rounds but the first; times as fast is all the days
together; the interval is from 10,000 resamples of the days; a day that one
of the two did not finish counts for neither. Needs numpy.
"""

import collections
import json
import math
import pathlib
import re
import sys

import numpy as np

sys.path.insert(0, str(pathlib.Path(__file__).resolve().parent.parent))
import logos  # noqa: E402

RECORDS = [
    ("v1", "Polymarket, 2022 to 2026", "fills"),
    ("v2", "Polymarket's second exchange", "fills"),
    ("onchain", "Polymarket, another party's record", "fills"),
    ("kalshi", "Kalshi, every month since 2021", "fills"),
    ("hl", "Hyperliquid™, eleven venues", "fills"),
    ("l4", "Hyperliquid™, orders as they were sent", "orders and cancels"),
]
PAIRS = [
    ("laicai-orders", "lobster"),
    ("laicai-orders", "orderbook-rs"),
    ("laicai-floor x4 16k", "exchange-core base"),
    ("laicai-floor x4 16k", "exchange-core latency"),
    ("laicai-floor x4", "exchange-core base"),
    ("laicai-floor", "exchange-core base"),
]
INK, MUTED, PAPER, RULE, OURS, DEEP = "#2B2724", "#6F6A63", "#F6F3EC", "#E2DCCF", "#B8693F", "#5A2E17"


def read(where, name):
    times, orders, gave_up = collections.defaultdict(list), {}, set()
    for suffix, once in (("", False), ("-m", False), ("-lobster", True)):
        path = where / f"{name}{suffix}.jsonl"
        for line in path.read_text().splitlines() if path.exists() else ():
            row = json.loads(line)
            if "failed" in row:
                gave_up.add((row["engine"], row["day"]))
            elif row["round"] or once:
                times[row["engine"], row["day"]].append(row["nanos"])
                orders[row["day"]] = row["ops"]
    median = {key: float(np.median(ns)) for key, ns in times.items() if key not in gave_up}
    return median, orders


def compare(median, orders, ours, theirs):
    days = [d for d in orders if (ours, d) in median and (theirs, d) in median]
    if not days:
        return None
    x = np.array([median[ours, d] for d in days])
    y = np.array([median[theirs, d] for d in days])
    pick = np.random.default_rng(1).integers(0, len(days), size=(10_000, len(days)))
    low, high = np.percentile(y[pick].sum(axis=1) / x[pick].sum(axis=1), [2.5, 97.5])
    return y.sum() / x.sum(), low, high, int((y > x).sum()), len(days)


def main():
    where, svg = pathlib.Path(sys.argv[1]), sys.argv[2]
    found, asks, days = {}, 0, 0
    print("| record | orders | " + " | ".join(f"{o} / {t}" for o, t in PAIRS) + " |")
    print("|---|---:|" + "---:|" * len(PAIRS))
    for name, label, _ in RECORDS:
        median, orders = read(where, name)
        if not orders:
            continue
        asks, days = asks + sum(orders.values()), days + len(orders)
        cells = []
        for pair in PAIRS:
            got = found[name, pair] = compare(median, orders, *pair)
            cells.append("did not finish" if got is None else f"{got[0]:.2f} ({got[1]:.2f} to {got[2]:.2f}), {got[3]} of {got[4]}")
        print(f"| {label} | {sum(orders.values()) / 1e6:.1f}M | " + " | ".join(cells) + " |")
        for engine in sorted({e for e, _ in median}):
            done = [d for d in orders if (engine, d) in median]
            seconds = sum(median[engine, d] for d in done) / 1e9
            print(f"  {name} {engine}: {len(done)} of {len(orders)} days, {seconds:.1f} s, {sum(orders[d] for d in done) / seconds:,.0f}/s", file=sys.stderr)

    left, right, top, step = 344.0, 690.0, 104.0, 54.0
    bottom = top + step * len(RECORDS)
    low, high = math.log(0.8), math.log(40)
    x = lambda v: left + (math.log(v) - low) / (high - low) * (right - left)
    title = f"{asks / 1e6:.0f} million orders, six records of real trading"
    said = []
    body = []
    parties = [re.split("[, ']", label)[0] for _, label, _ in RECORDS]
    for i, (name, label, kind) in enumerate(RECORDS):
        y = top + step * i + step / 2
        party = parties[i]
        if i == 0 or party != parties[i - 1]:  # One mark for all of a party's records, halfway down them.
            rows = parties.count(party)
            middle = y + step * (rows - 1) / 2
            body.append(logos.mark(party.strip("™"), 24, middle - 11, 22))
            if i:
                body.append(f'<line x1="24" y1="{y - step / 2:.1f}" x2="{right:.0f}" y2="{y - step / 2:.1f}" stroke="{RULE}" stroke-width="1"/>')
        body.append(f'<text x="62" y="{y - 3:.1f}" font-size="13.5" font-weight="600" fill="{INK}">{label}</text>')
        _, orders = read(where, name)
        body.append(f'<text x="62" y="{y + 13:.1f}" font-size="11.5" fill="{MUTED}">{sum(orders.values()) / 1e6:.0f} million {"orders" if kind == "fills" else kind}</text>')
        book = min((found[name, pair] for pair in PAIRS[:2] if found[name, pair]), key=lambda got: got[0])
        settled = found[name, PAIRS[2]]
        for got, colour in ((settled, DEEP), (book, OURS)):
            body.append(f'<line x1="{x(got[1]):.1f}" y1="{y:.1f}" x2="{x(got[2]):.1f}" y2="{y:.1f}" stroke="{colour}" stroke-width="2.5"/>')
            body.append(f'<circle cx="{x(got[0]):.1f}" cy="{y:.1f}" r="7" fill="{colour}" stroke="{PAPER}" stroke-width="2"/>')
            body.append(f'<text x="{x(got[0]):.1f}" y="{y - 12:.1f}" font-size="12.5" font-weight="600" fill="{INK}" stroke="{PAPER}" stroke-width="4" paint-order="stroke" text-anchor="middle">{got[0]:.1f}×</text>')
        said.append(f"{label}: settled {settled[0]:.1f} times exchange-core 0.5.3, order book {book[0]:.1f} times lobster or orderbook-rs")
    out = [
        f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 720 {bottom + 40:.0f}" font-family="\'Source Serif 4\', \'Iowan Old Style\', Georgia, serif" role="img" aria-label="{title}. {"; ".join(said)}.">',
        f'<rect width="720" height="{bottom + 40:.0f}" rx="6" fill="{PAPER}"/>',
        f'<text x="24" y="32" font-size="18" font-weight="600" fill="{INK}">{title}</text>',
        f'<circle cx="30" cy="51" r="5" fill="{DEEP}"/><text x="42" y="55" font-size="12.5" fill="{MUTED}">matching and settling every trade, four threads, against exchange-core 0.5.3</text>',
        f'<circle cx="30" cy="69" r="5" fill="{OURS}"/><text x="42" y="73" font-size="12.5" fill="{MUTED}">the order book alone, against the faster of lobster and orderbook-rs</text>',
    ]
    for tick in (1, 2, 5, 10, 20):
        out.append(f'<line x1="{x(tick):.1f}" y1="{top - 6:.1f}" x2="{x(tick):.1f}" y2="{bottom:.1f}" stroke="{INK if tick == 1 else RULE}" stroke-width="1"/>')
        out.append(f'<text x="{x(tick):.1f}" y="{bottom + 18:.1f}" font-size="12" fill="{MUTED}" text-anchor="middle">{tick}×</text>')
    pathlib.Path(svg).write_text("\n".join(filter(None, out + body + ["</svg>"])) + "\n")


if __name__ == "__main__":
    main()
