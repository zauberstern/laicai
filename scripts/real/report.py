#!/usr/bin/env python3
"""Turns the real-data runs into docs/bench/real.json and its charts.

    scripts/real/report.py <look-through results.json> <ledger results.json>

Every engine was measured once per round. What is reported for each is the
median over rounds, with a 95% interval from ten thousand bootstrap
resamples of the rounds, and how many times slower than laicai it was,
with the interval of that ratio. The Mann-Whitney p-value asks the blunt
question: could rounds this different have come from the same engine?
Standard library only.
"""

import json
import pathlib
import random
import statistics
import sys

sys.path.insert(0, str(pathlib.Path(__file__).resolve().parent.parent))
from bench_report import COPPER, INK, MUTED, OUT, TOP, Chart, duration, human, machine  # noqa: E402

RESAMPLES = 10_000
STONE = "#8D8A84"


def interval(values, rng, statistic=statistics.median):
    """The statistic and its 95% bootstrap interval."""
    draws = sorted(statistic(rng.choices(values, k=len(values))) for _ in range(RESAMPLES))
    return statistic(values), draws[RESAMPLES * 25 // 1000], draws[RESAMPLES * 975 // 1000]


def ratio(theirs, ours, rng):
    """How many times `ours` goes into `theirs`, with its interval."""
    draws = sorted(
        statistics.median(rng.choices(theirs, k=len(theirs))) / statistics.median(rng.choices(ours, k=len(ours)))
        for _ in range(RESAMPLES)
    )
    point = statistics.median(theirs) / statistics.median(ours)
    return point, draws[RESAMPLES * 25 // 1000], draws[RESAMPLES * 975 // 1000]


def mann_whitney(a, b):
    """Exact two-sided p for two small samples without ties."""
    u = sum(x > y for x in a for y in b)
    # ways[k]: arrangements of the pooled ranks that give U = k.
    ways = {(0, 0): {0: 1}}
    for i in range(len(a) + 1):
        for j in range(len(b) + 1):
            if i == j == 0:
                continue
            here = {}
            for k, n in ways.get((i - 1, j), {}).items():
                here[k + j] = here.get(k + j, 0) + n
            for k, n in ways.get((i, j - 1), {}).items():
                here[k] = here.get(k, 0) + n
            ways[(i, j)] = here
    spread = ways[(len(a), len(b))]
    total = sum(spread.values())
    extreme = min(u, len(a) * len(b) - u)
    tail = sum(n for k, n in spread.items() if k <= extreme)
    return min(1.0, 2 * tail / total)


def summary(engines, measure, rng):
    """Per engine: the median of `measure(engine)` over rounds, and its standing against laicai."""
    ours = measure(engines["laicai"])
    out = {}
    for name, engine in engines.items():
        values = measure(engine)
        point, low, high = interval(values, rng)
        row = {"median_ns": round(point), "low_ns": round(low), "high_ns": round(high), "rounds": len(values)}
        if name != "laicai":
            times, low, high = ratio(values, ours, rng)
            row["times_laicai"] = round(times, 2)
            row["times_low"], row["times_high"] = round(low, 2), round(high, 2)
            row["p"] = mann_whitney(values, ours)
        out[name] = row
    return out


def percentile(values, q):
    ordered = sorted(values)
    return ordered[min(len(ordered) - 1, len(ordered) * q // 100)]


def times(row):
    if "times_laicai" not in row:
        return ""
    t = row["times_laicai"]
    if t >= 1:
        return f"{t:.0f}× slower" if t >= 10 else f"{t:.1f}× slower"
    return f"{1 / t:.1f}× faster"


def waits(report, spans):
    """A dot at each engine's median client, a line from its tenth to its ninety-ninth percentile."""
    rows = sorted(report.items(), key=lambda kv: kv[1]["median_ns"])
    c = Chart(
        "What one client waits for",
        "Ten largest issuers, looked through every fund. Dot: median client. Line: 10th to 99th percentile.",
        height=TOP + 30 + len(rows) * 46 + 44,
        left=110,
        right=150,
    )
    lo = min(span[0] for span in spans.values())
    hi = max(span[1] for span in spans.values())
    ticks = [t for t in (1e4, 1e5, 1e6, 1e7, 1e8, 1e9) if lo / 3 <= t <= hi * 3]
    sx = c.scale(ticks[0], ticks[-1], c.x0, c.x1, log=True)
    for t in ticks:
        c.line(sx(t), TOP + 14, sx(t), c.y0)
        c.text(sx(t), c.y0 + 18, duration(t), anchor="middle")
    c.text((c.x0 + c.x1) / 2, c.y0 + 38, "time per client (log scale)", size=11, anchor="middle")
    for i, (name, row) in enumerate(rows):
        y = TOP + 44 + i * 46
        colour = COPPER if name == "laicai" else STONE
        low, high = spans[name]
        c.text(c.x0 - 12, y + 4, name, fill=INK, anchor="end", weight="600" if name == "laicai" else "400")
        c.line(sx(low), y, sx(high), y, stroke=colour, width=2)
        c.parts.append(f'<circle cx="{sx(row["median_ns"]):.1f}" cy="{y}" r="6" fill="{colour}" stroke="#F6F3EC" stroke-width="2"/>')
        c.text(sx(high) + 12, y - 2, duration(row["median_ns"]), fill=INK, weight="600")
        c.text(sx(high) + 12, y + 13, times(row), size=11)
    c.save("real-ask.svg")


def bars(report, title, subtitle, name, value, fmt, note):
    rows = sorted(report.items(), key=lambda kv: -value(kv[1]) if note == "rate" else value(kv[1]))
    c = Chart(title, subtitle, height=TOP + 26 + len(rows) * 40 + 14, left=110, right=170)
    top = max(value(row) for _, row in rows)
    sx = c.scale(0, top, c.x0, c.x1, log=False)
    for i, (engine, row) in enumerate(rows):
        y = TOP + 22 + i * 40
        colour = COPPER if engine == "laicai" else STONE
        w = max(sx(value(row)) - c.x0, 6)
        c.text(c.x0 - 12, y + 14, engine, fill=INK, anchor="end", weight="600" if engine == "laicai" else "400")
        c.parts.append(f'<path d="M{c.x0},{y} h{w - 4:.1f} a4,4 0 0 1 4,4 v12 a4,4 0 0 1 -4,4 h-{w - 4:.1f} z" fill="{colour}"/>')
        c.text(c.x0 + w + 10, y + 10, fmt(value(row)), fill=INK, weight="600")
        c.text(c.x0 + w + 10, y + 24, times(row), size=11)
    c.save(name)


def main(look, ledger):
    rng = random.Random(20_250_630)
    look, ledger = json.loads(pathlib.Path(look).read_text()), json.loads(pathlib.Path(ledger).read_text())
    engines = look["engines"]
    ask = summary(engines, lambda e: [statistics.median(r) for r in e["client_ns"]], rng)
    tail = summary(engines, lambda e: [percentile(r, 99) for r in e["client_ns"]], rng)
    flatten = summary(engines, lambda e: e["flatten_ns"], rng)
    spans = {
        name: (percentile([x for r in e["client_ns"] for x in r], 10), percentile([x for r in e["client_ns"] for x in r], 99))
        for name, e in engines.items()
    }
    post = summary(ledger["engines"], lambda e: e["post_ns"], rng)
    transfers = ledger["shape"]["transfers"]
    for row in post.values():
        row["per_second"] = round(transfers * 1e9 / row["median_ns"])
    batch = summary(ledger["engines"], lambda e: [percentile(r, 99) for r in e["batch_ns"]], rng)
    report = {
        "machine": machine(),
        "look_through": {
            "data": "SEC Form N-PORT, 2025 Q2, long USD holdings",
            "shape": look["shape"],
            "rounds": look["rounds"],
            "versions": {n: e["version"] for n, e in engines.items() if "version" in e},
            "agreement": {n: e["against_laicai"] for n, e in engines.items() if "against_laicai" in e},
            "ask_median": ask,
            "ask_p99": tail,
            "flatten": flatten,
        },
        "ledger": {
            "data": "PaySim, every transfer with a positive amount",
            "shape": ledger["shape"],
            "rounds": ledger["rounds"],
            "versions": {n: e["version"] for n, e in ledger["engines"].items() if "version" in e},
            "balances_that_differ": {n: e["balances_that_differ"] for n, e in ledger["engines"].items() if n != "laicai"},
            "post": post,
            "batch_p99": batch,
        },
    }
    (OUT / "real.json").write_text(json.dumps(report, indent=1, sort_keys=True) + "\n")
    waits(ask, spans)
    shape = look["shape"]
    bars(
        flatten,
        "Flattening a quarter of the fund market",
        f"{shape['funds']:,} funds, {shape['holdings']:,} holdings, to {shape['leaves']:,} lines of who holds what in the end.",
        "real-flatten.svg",
        lambda row: row["median_ns"],
        duration,
        "time",
    )
    bars(
        post,
        "Transfers a second, each batch on the disk before it counts",
        f"{transfers:,} PaySim transfers between {ledger['shape']['accounts']:,} accounts, {ledger['shape']['batch']:,} to a batch.",
        "real-ledger.svg",
        lambda row: row["per_second"],
        lambda v: f"{human(v)} /s",
        "rate",
    )
    print(json.dumps(report, indent=1, sort_keys=True))


if __name__ == "__main__":
    main(sys.argv[1], sys.argv[2])
