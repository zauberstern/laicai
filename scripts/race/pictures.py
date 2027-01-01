#!/usr/bin/env python3
"""Draws the race on real payments as three pictures a newcomer can read.

    scripts/race/pictures.py

Reads docs/bench/race-real.json and nothing else, and writes beside it

    race-real-all.svg   every comparison in the file as one dot, lost ones too
    race-real-lap.svg   the engines going round at the speed they were measured at
    race-real-lap-still.svg   the same, stopped when laicai has gone round once
    race-real-kill.svg   the wait after a kill, in real time
    race-real-kill-still.svg   the same, when the last engine is back

They have to work as plain pictures in a README and on a telephone. The still
ones are for readers who have asked their browser for less motion. Standard
library only.
"""

import json
import math
import pathlib
import statistics
import sys

sys.path.insert(0, str(pathlib.Path(__file__).resolve().parent.parent))
from bench_report import COPPER, GRID, INK, MUTED, OUT, SERIF, SURFACE, TEAL, W, duration  # noqa: E402
from logos import mark  # noqa: E402

STONE = "#8D8A84"
LETTERS = {"PostgreSQL": "PG"}
WAYS = {
    None: "laicai with history in memory",
    "against_disk": "laicai with history on disk",
    "against_served": "laicai behind a socket",
}
SHAPES = {"full": "full batches", "hundred": "batches of a hundred", "single": "one payment at a time"}
MEASURES = {
    "post": "payments a second",
    "batch_median": "the median batch",
    "batch_p99": "the slowest batch in a hundred",
    "restart": "the first balance after a kill",
    "statement": "an account's ten latest",
}


class Picture:
    def __init__(self, height, title, subtitle, says):
        self.height = height
        self.parts = [
            f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {W} {height}" font-family="{SERIF}" role="img" aria-label="{says}">',
            f'<rect width="{W}" height="{height}" rx="6" fill="{SURFACE}"/>',
        ]
        self.text(28, 40, title, size=25, fill=INK, weight=600)
        self.text(28, 67, subtitle, size=17.5)

    def add(self, part):
        self.parts.append(part)

    def text(self, x, y, s, size=17, fill=MUTED, anchor="start", weight=400):
        self.add(
            f'<text x="{x:.1f}" y="{y:.1f}" font-size="{size}" fill="{fill}" text-anchor="{anchor}" font-weight="{weight}">{s}</text>'
        )

    def save(self, name):
        (OUT / name).write_text("\n".join(self.parts + ["</svg>"]) + "\n")


def comparisons(report):
    """(ratio, verdict, what was compared) for every comparison the race made."""
    for shape, workload in report["workloads"].items():
        for measure, told in MEASURES.items():
            for engine, row in workload.get(measure, {}).items():
                for way, ours in WAYS.items():
                    against = row if way is None else row.get(way)
                    if against and "laicai_is" in against:
                        what = f"{told}, {SHAPES[shape]}: {ours} against {engine}"
                        yield against["times_laicai"], against["laicai_is"], what


def spoken(ratio):
    if ratio >= 1:
        return f"{ratio:,.0f} times as fast" if ratio >= 10 else f"{ratio:.1f} times as fast"
    return f"{1 / ratio:,.0f} times slower" if ratio <= 0.1 else f"{1 / ratio:.1f} times slower"


def everything(report):
    found = sorted(comparisons(report))
    if len(found) != report["comparisons"]:
        sys.exit(f"found {len(found)} comparisons and the race made {report['comparisons']}")
    count = {verdict: sum(v == verdict for _, v, _ in found) for verdict in ("faster", "slower", "tie")}
    middle = statistics.median(ratio for ratio, _, _ in found)

    per_decade, step = 10, 7.5
    bins = {}
    for ratio, verdict, what in found:
        bins.setdefault(math.floor(math.log10(ratio) * per_decade), []).append((ratio, verdict, what))
    base = 118 + max(map(len, bins.values())) * step
    height = round(base + 92)

    lost = [what for _, verdict, what in found if verdict == "slower"]
    restarts = sum(MEASURES["restart"] in what and "SQLite" in what for what in lost)
    title = f"{count['faster']} of {len(found)} comparisons won"
    c = Picture(
        height,
        title,
        "Each dot is laicai against another ledger, at one thing, on real payments.",
        f"{title} on real payments, {count['slower']} lost and {count['tie']} level. "
        f"The middle one has laicai {spoken(middle)}. Of the lost ones {restarts} are the first balance after a kill, against SQLite.",
    )

    def x(decades):
        return W / 2 + decades * per_decade * step

    for d in range(-4, 5):
        c.add(f'<line x1="{x(d):.1f}" y1="{base + 6:.1f}" x2="{x(d):.1f}" y2="{base + 12:.1f}" stroke="{MUTED}"/>')
    c.add(f'<line x1="{x(-4.5):.1f}" y1="{base + 6:.1f}" x2="{x(4.5):.1f}" y2="{base + 6:.1f}" stroke="{GRID}" stroke-width="2"/>')
    c.add(f'<line x1="{x(0):.1f}" y1="86" x2="{x(0):.1f}" y2="{base + 12:.1f}" stroke="{INK}" stroke-dasharray="2 4"/>')
    for d, label in ((-3, "1,000×"), (-2, "100×"), (-1, "10×"), (0, "level"), (1, "10×"), (2, "100×"), (3, "1,000×")):
        c.text(x(d), base + 34, label, size=16, anchor="middle")
    c.text(x(-4.5), base + 66, "← the other was faster", size=18, fill=INK)
    c.text(x(4.5), base + 66, "laicai was faster →", size=18, fill=INK, anchor="end", weight=600)

    colours = {"faster": COPPER, "slower": TEAL, "tie": STONE}
    for place, dots in bins.items():
        for i, (ratio, verdict, what) in enumerate(dots):
            c.add(
                f'<circle cx="{x(place / per_decade) + step / 2:.1f}" cy="{base - i * step:.1f}" r="3.4" fill="{colours[verdict]}">'
                f"<title>{what}. laicai: {'level' if verdict == 'tie' else spoken(ratio)}</title></circle>"
            )

    c.text(x(-2.2), base - 96, f"{count['slower']} lost, {'all' if restarts == len(lost) else restarts} to SQLite", fill=INK, anchor="middle", weight=600)
    c.text(x(-2.2), base - 74, "at the first balance after a kill", anchor="middle")
    c.text(x(4.5), 116, "The middle dot:", anchor="end")
    c.text(x(4.5), 138, spoken(middle), fill=INK, anchor="end", weight=600)
    c.text(x(4.5), 166, f"{count['tie']} in grey {'is' if count['tie'] == 1 else 'are'} level", anchor="end")
    c.save("race-real-all.svg")


def coin(name, x, y, group="", r=15):
    """An engine as a coin: the arch for laicai, its owner's mark, or two letters where there is no mark."""
    size = round(r * 1.2)
    theirs = mark(name, x - size / 2, y - size / 2, size)
    if theirs:
        return f'<g{group}><circle cx="{x}" cy="{y}" r="{r}" fill="#FFFFFF" stroke="{STONE}" stroke-width="2"/>{theirs}</g>'
    if name.startswith("laicai"):
        colour, face = COPPER, f'<path d="M{x - 6},{y + 7} v-7 a6,6 0 0 1 12,0 v7" fill="none" stroke="#FFFFFF" stroke-width="3.5"/>'
    else:
        letters = LETTERS[name]
        colour, face = STONE, f'<text x="{x}" y="{y + 4.5}" font-size="{r - 2}" font-weight="600" fill="#FFFFFF" text-anchor="middle">{letters}</text>'
    return f'<g{group}><circle cx="{x}" cy="{y}" r="{r}" fill="{colour}" stroke="{SURFACE}" stroke-width="2"/>{face}</g>'


def lap(report, moving):
    """Rings with a coin on each. One turn is so many payments, and takes as long as they took."""
    laps_of = 2_000_000
    rates = {name: row["per_second"] for name, row in report["workloads"]["full"]["post"].items()}
    ours = "laicai, behind a socket"
    field = [ours] + sorted(("TigerBeetle", "SQLite", "PostgreSQL"), key=lambda name: -rates[name])
    cx, cy, outer, gap = 190, 262, 148, 37
    c = Picture(
        460,
        "The race, at its real speed" if moving else "Where each is when laicai has gone round once",
        "Once round is two million payments, every batch on the disk before it counts.",
        "Payments a second: " + ", ".join(f"{name} {rates[name]:,}" for name in field) + ".",
    )
    first = laps_of / rates[ours]
    rules = [
        "@keyframes round{from{transform:rotate(0)}to{transform:rotate(360deg)}}",
        "@keyframes upright{from{transform:rotate(0)}to{transform:rotate(-360deg)}}",
    ]
    rings, coins, table = [], [], []
    for i, name in enumerate(field):
        r, seconds = outer - i * gap, laps_of / rates[name]
        angle = 360 * first / seconds
        for group, about, turn, name_of in ((f".r{i}", cy, angle, "round"), (f".u{i}", cy - r, -angle, "upright")):
            does = f"animation:{name_of} {seconds:.2f}s linear infinite" if moving else f"transform:rotate({turn:.1f}deg)"
            rules.append(f"{group}{{transform-origin:{cx}px {about}px;{does}}}")
        rings.append(f'<circle cx="{cx}" cy="{cy}" r="{r}" fill="none" stroke="{GRID}" stroke-width="3"/>')

        coins.append(f'<g class="r{i}">{coin(name, cx, cy - r, f" class={chr(34)}u{i}{chr(34)}", r=13)}</g>')
        y = 146 + i * 76
        table.append(coin(name, 400, y + 2))
        table.append(f'<text x="428" y="{y}" font-size="20" fill="{INK}" font-weight="600">{name}</text>')
        table.append(
            f'<text x="428" y="{y + 23}" font-size="17" fill="{MUTED}">{rates[name]:,} a second · {duration(seconds * 1e9)} a lap</text>'
        )
    c.add(f"<style>{''.join(rules)}</style>")
    c.parts += rings
    c.add(f'<line x1="{cx}" y1="{cy - outer - 14}" x2="{cx}" y2="{cy - outer + (len(field) - 1) * gap + 14}" stroke="{INK}" stroke-dasharray="2 4"/>')
    c.parts += coins + table
    c.save("race-real-lap.svg" if moving else "race-real-lap-still.svg")


def kill(report, moving):
    """A bar for each engine that fills for as long as it kept everybody waiting."""
    full = report["workloads"]["full"]
    ours = "laicai, behind a socket"
    field = [(name, full["restart"][name]["median_ns"], full["back"][name]["median_ns"]) for name in (ours, "SQLite", "PostgreSQL", "TigerBeetle")]
    longest = max(back for _, _, back in field)
    turn = longest * 1.2  # A pause at the end, before it starts again.
    left, width = 28, W - 56
    c = Picture(
        400,
        "Recovery after ten million payments",
        "From a kill to the next answer" + (", in real time." if moving else "."),
        "Recovery after ten million payments. " + " ".join(f"{name}: one balance after {duration(one)}, 2,197 of them after {duration(back)}." for name, one, back in field),
    )
    rules = []
    for i, (name, one, back) in enumerate(field):
        y, long = 120 + i * 74, max(width * back / longest, 3)
        colour = COPPER if name == ours else STONE
        c.add(coin(name, left + 15, y - 7))
        c.text(left + 41, y, name, size=20, fill=INK, weight=600)
        # An engine that is back all at once has one figure, not two.
        waits = f"one balance {duration(one)}, 2,197 of them {duration(back)}" if back > one * 1.1 else f"any balance {duration(back)}"
        c.text(W - left, y, waits, size=16.5, fill=INK if name == ours else MUTED, anchor="end", weight=600 if name == ours else 400)
        c.add(f'<rect x="{left}" y="{y + 14}" width="{width}" height="16" rx="3" fill="{GRID}"/>')
        c.add(f'<rect class="b{i}" x="{left}" y="{y + 14}" width="{long:.1f}" height="16" rx="{min(3, long / 2):.1f}" fill="{colour}"/>')
        rules.append(
            f"@keyframes w{i}{{from{{transform:scaleX(0)}}{100 * back / turn:.3f}%,to{{transform:scaleX(1)}}}}"
            f".b{i}{{transform-origin:{left}px 0;animation:w{i} {turn / 1e9:.2f}s linear infinite}}"
        )
    if moving:
        c.add(f"<style>{''.join(rules)}</style>")
    c.save("race-real-kill.svg" if moving else "race-real-kill-still.svg")


if __name__ == "__main__":
    report = json.loads((OUT / "race-real.json").read_text())
    everything(report)
    lap(report, moving=True)
    lap(report, moving=False)
    kill(report, moving=True)
    kill(report, moving=False)
