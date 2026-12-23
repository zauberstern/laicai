#!/usr/bin/env python3
"""Turns the last benchmark run into docs/bench: results.json and the charts.

Reads Criterion's estimates under target/criterion, the latency recorder's
target/latency.json, the load sweep's target/load.json and the size sweep's
target/scale.json. Standard library only, so the report can be rebuilt on any
machine that can run the benchmarks.

Every chart is drawn from results.json and nothing else. If a number in the
prose of docs/BENCHMARKS.md disagrees with a chart, the prose is wrong.
"""

import json
import math
import pathlib
import platform
import subprocess

ROOT = pathlib.Path(__file__).resolve().parent.parent
OUT = ROOT / "docs" / "bench"

# The brand's ivory and inks, and three series colours checked for
# colour-blind separation against that ivory.
SURFACE, INK, MUTED, GRID = "#F6F3EC", "#2B2724", "#6F6A63", "#E2DCCF"
COPPER, TEAL, VIOLET = "#B8693F", "#0A8AA0", "#8A4FBF"
SERIF = "'Source Serif 4', 'Iowan Old Style', Georgia, serif"
W, H = 720, 400
LEFT, RIGHT, TOP, BOTTOM = 70, 150, 64, 52


def collect():
    """Median time in nanoseconds for every benchmark, keyed group/function/parameter."""
    found = {}
    for estimates in sorted((ROOT / "target" / "criterion").glob("**/new/estimates.json")):
        meta = json.loads((estimates.parent / "benchmark.json").read_text())
        key = "/".join(p for p in (meta["group_id"], meta.get("function_id"), meta.get("value_str")) if p)
        entry = {"median_ns": round(json.loads(estimates.read_text())["median"]["point_estimate"], 1)}
        throughput = meta.get("throughput") or {}
        if "Elements" in throughput:
            entry["elements"] = throughput["Elements"]
        if "Bytes" in throughput:
            entry["bytes"] = throughput["Bytes"]
        found[key] = entry
    return found


def machine():
    def sh(*cmd):
        try:
            return subprocess.run(cmd, capture_output=True, text=True, check=True).stdout.strip()
        except (OSError, subprocess.CalledProcessError):
            return ""

    linux = pathlib.Path("/proc/cpuinfo")
    named = [line for line in linux.read_text().splitlines() if line.startswith("model name")] if linux.exists() else []
    cpu = (
        sh("sysctl", "-n", "machdep.cpu.brand_string")
        or (f"{named[0].split(': ')[1]}, {len(named)} cores" if named else "")
        or platform.processor()
        or platform.machine()
    )
    return {"cpu": cpu, "os": f"{platform.system()} {platform.release()}", "rustc": sh("rustc", "--version")}


def human(value):
    """1234567 -> '1.2M'. Axis and label text only; results.json keeps the digits."""
    for limit, suffix in ((1e9, "B"), (1e6, "M"), (1e3, "K")):
        if value >= limit:
            scaled = value / limit
            return f"{scaled:.0f}{suffix}" if scaled >= 10 or scaled == int(scaled) else f"{scaled:.1f}{suffix}"
    return f"{value:.0f}" if value >= 10 or value == int(value) else f"{value:.1f}"


def duration(ns):
    for limit, unit in ((1e9, "s"), (1e6, "ms"), (1e3, "µs")):
        if ns >= limit:
            scaled = ns / limit
            return f"{scaled:.0f} {unit}" if scaled >= 10 else f"{scaled:.1f} {unit}"
    return f"{ns:.0f} ns"


class Chart:
    def __init__(self, title, subtitle, height=H, left=LEFT, right=RIGHT):
        self.h, self.left, self.right = height, left, right
        self.parts = [
            f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {W} {height}" font-family="{SERIF}" role="img" aria-label="{title}. {subtitle}">',
            f'<rect width="{W}" height="{height}" rx="6" fill="{SURFACE}"/>',
            f'<text x="24" y="30" font-size="17" font-weight="600" fill="{INK}">{title}</text>',
            f'<text x="24" y="49" font-size="12.5" fill="{MUTED}">{subtitle}</text>',
        ]

    # Plot area.
    @property
    def x0(self):
        return self.left

    @property
    def x1(self):
        return W - self.right

    @property
    def y0(self):
        return self.h - BOTTOM

    def text(self, x, y, s, size=12, fill=MUTED, anchor="start", weight="400"):
        self.parts.append(
            f'<text x="{x:.1f}" y="{y:.1f}" font-size="{size}" fill="{fill}" text-anchor="{anchor}" font-weight="{weight}">{s}</text>'
        )

    def line(self, xa, ya, xb, yb, stroke=GRID, width=1, dash=None):
        extra = f' stroke-dasharray="{dash}"' if dash else ""
        self.parts.append(
            f'<line x1="{xa:.1f}" y1="{ya:.1f}" x2="{xb:.1f}" y2="{yb:.1f}" stroke="{stroke}" stroke-width="{width}"{extra}/>'
        )

    def scale(self, lo, hi, a, b, log):
        if log:
            lo, hi = math.log10(lo), math.log10(hi)
            return lambda v: a + (math.log10(v) - lo) / (hi - lo) * (b - a)
        return lambda v: a + (v - lo) / (hi - lo) * (b - a)

    def y_axis(self, ticks, scale, fmt, label):
        for t in ticks:
            y = scale(t)
            self.line(self.x0, y, self.x1, y)
            self.text(self.x0 - 8, y + 4, fmt(t), anchor="end")
        self.text(self.x0 - 8, TOP + 6, label, size=11, anchor="end")

    def x_axis(self, ticks, scale, fmt, label):
        for t in ticks:
            self.text(scale(t), self.y0 + 18, fmt(t), anchor="middle")
        self.text((self.x0 + self.x1) / 2, self.y0 + 38, label, size=11, anchor="middle")

    def series(self, points, sx, sy, colour, name, label_dy=4):
        path = " ".join(f"{'M' if i == 0 else 'L'}{sx(x):.1f},{sy(y):.1f}" for i, (x, y) in enumerate(points))
        self.parts.append(
            f'<path d="{path}" fill="none" stroke="{colour}" stroke-width="2" stroke-linejoin="round" stroke-linecap="round"/>'
        )
        for x, y in points:
            self.parts.append(
                f'<circle cx="{sx(x):.1f}" cy="{sy(y):.1f}" r="4" fill="{colour}" stroke="{SURFACE}" stroke-width="2"/>'
            )
        x, y = points[-1]
        self.text(sx(x) + 10, sy(y) + label_dy, name, fill=INK)

    def save(self, name):
        (OUT / name).write_text("\n".join(self.parts + ["</svg>"]) + "\n")


def decades(lo, hi):
    return [10**e for e in range(math.floor(math.log10(lo)), math.ceil(math.log10(hi)) + 1)]


def per_second(entry):
    return entry["elements"] * 1e9 / entry["median_ns"]


def family(results, prefix):
    """[(numeric parameter, entry)] for keys 'prefix/<n>', in order."""
    rows = [(int(k.rsplit("/", 1)[1]), v) for k, v in results.items() if k.startswith(prefix + "/")]
    return sorted(rows)


def ledger(results):
    memory = [(n, per_second(e)) for n, e in family(results, "book_batch")]
    durable = [(n, per_second(e)) for n, e in family(results, "book_durable")]
    c = Chart(
        "Transfers per second, by batch size",
        "One thread. The durable line flushes every batch to the disk before it is applied.",
    )
    ys = decades(min(v for _, v in durable), max(v for _, v in memory))
    sx = c.scale(1, 10_000, c.x0, c.x1, log=True)
    sy = c.scale(ys[0], ys[-1], c.y0, TOP + 16, log=True)
    c.y_axis(ys, sy, human, "transfers/s")
    c.x_axis([1, 10, 100, 1_000, 8_190], sx, lambda t: f"{t:,}", "transfers per batch (log scale)")
    c.series(memory, sx, sy, COPPER, "in memory")
    c.series(durable, sx, sy, TEAL, "flushed to disk")
    c.save("ledger.svg")


def lens_scale(results):
    rows = [(n, e["median_ns"] / n) for n, e in family(results, "lens_scale")]
    c = Chart(
        "Look-through cost per leaf, as the portfolio grows",
        "Flat is the goal: a million leaves should cost a thousand times a thousand leaves.",
        right=40,
    )
    top = math.ceil(max(v for _, v in rows))
    sx = c.scale(rows[0][0], rows[-1][0], c.x0 + 20, c.x1 - 20, log=True)
    sy = c.scale(0, top, c.y0, TOP + 16, log=False)
    c.y_axis(range(0, top + 1), sy, lambda t: f"{t}", "ns per leaf")
    c.x_axis([n for n, _ in rows], sx, human, "leaves reached in one refresh (log scale)")
    c.series(rows, sx, sy, COPPER, "")
    c.save("lens-scale.svg")


def lens_cores(results):
    rows = family(results, "lens_many/workers")
    base = rows[0][1]["median_ns"]
    speedup = [(n, base / e["median_ns"]) for n, e in rows]
    c = Chart(
        "4,096 portfolios across cores",
        "Speed-up over one thread, on four fast cores and four slow ones. Same bytes out at every setting.",
    )
    sx = c.scale(1, 8, c.x0 + 20, c.x1 - 20, log=False)
    sy = c.scale(0, 8, c.y0, TOP + 16, log=False)
    c.y_axis([0, 2, 4, 6, 8], sy, lambda t: f"{t}×", "speed-up")
    c.x_axis([n for n, _ in rows], sx, str, "worker threads")
    c.line(sx(1), sy(1), sx(8), sy(8), stroke=MUTED, width=1.5, dash="6 4")
    c.text(sx(8) + 10, sy(8) + 4, "perfect scaling")
    c.series(speedup, sx, sy, COPPER, "measured")
    c.save("lens-cores.svg")


def bars(c, rows, colour, fmt, top=None):
    """Horizontal bars, one per (label, value)."""
    top = top or max(v for _, v in rows)
    sx = c.scale(0, top, c.x0, c.x1, log=False)
    for i, (label, value) in enumerate(rows):
        y = TOP + 18 + i * 34
        c.text(c.x0 - 10, y + 13, label, fill=INK, anchor="end")
        w = max(sx(value) - c.x0, 1)
        c.parts.append(
            f'<path d="M{c.x0},{y} h{w - 4:.1f} a4,4 0 0 1 4,4 v10 a4,4 0 0 1 -4,4 h-{w - 4:.1f} z" fill="{colour}"/>'
            if w > 8
            else f'<rect x="{c.x0}" y="{y}" width="{w:.1f}" height="18" fill="{colour}"/>'
        )
        c.text(c.x0 + w + 8, y + 13, fmt(value), fill=INK)


def call_parts(results):
    parts = [
        ("sign the tree head", results["seal_head/sign"]["median_ns"]),
        ("policy, first time *", results["flow/policy_allow"]["median_ns"]),
        ("policy, asked before", results["flow/policy_asked_before"]["median_ns"]),
        ("verify a token *", results["flow/token_verify"]["median_ns"]),
        ("canonical JSON", results["core/canonical_json"]["median_ns"]),
        ("hash the answer", results["core/blake3"]["median_ns"]),
    ]
    whole = results["call/nav"]["median_ns"]
    rows = [("whole call (nav)", whole)] + sorted(parts, key=lambda r: -r[1])
    c = Chart(
        "Where one call's time goes",
        "Each part measured alone, so they need not add up. * Paid once per session, not per call.",
        height=TOP + 18 + len(rows) * 34 + 20,
        left=170,
        right=90,
    )
    bars(c, rows, COPPER, duration)
    c.save("call-parts.svg")


def lens_vector(results):
    rows = []
    for width in (8, 64, 512):
        scalar = results[f"lens_batch/scalar/{width}"]
        vector = results[f"lens_batch/vector/{width}"]
        rows.append((width, per_second(scalar), per_second(vector)))
    c = Chart(
        "Vector kernel against the scalar kernel",
        "Leaves per second on one thread, for portfolios that hold the same instruments.",
        height=TOP + 18 + 3 * 62 + 44,
        left=120,
        right=90,
    )
    top = max(max(s, v) for _, s, v in rows)
    sx = c.scale(0, top, c.x0, c.x1, log=False)
    for i, (width, scalar, vector) in enumerate(rows):
        y = TOP + 18 + i * 62
        c.text(c.x0 - 10, y + 24, f"{width} portfolios", fill=INK, anchor="end")
        for j, (value, colour) in enumerate(((scalar, COPPER), (vector, TEAL))):
            w = sx(value) - c.x0
            c.parts.append(
                f'<path d="M{c.x0},{y + j * 20} h{w - 4:.1f} a4,4 0 0 1 4,4 v10 a4,4 0 0 1 -4,4 h-{w - 4:.1f} z" fill="{colour}"/>'
            )
            c.text(c.x0 + w + 8, y + j * 20 + 13, human(value), fill=INK)
    legend = c.h - 18
    for x, colour, name in ((c.x0, COPPER, "scalar"), (c.x0 + 90, TEAL, "vector")):
        c.parts.append(f'<rect x="{x}" y="{legend - 10}" width="12" height="12" rx="2" fill="{colour}"/>')
        c.text(x + 18, legend, name, fill=INK)
    c.save("lens-vector.svg")


def proofs(results):
    def curve(prefix):
        return [(n, e["median_ns"]) for n, e in family(results, prefix)]

    lines = [
        (curve("seal_proofs/inclusion"), COPPER, "build a proof", 4),
        (curve("seal_verify/consistency"), VIOLET, "check append-only", 4),
        (curve("seal_verify/inclusion"), TEAL, "check inclusion", 4),
    ]
    c = Chart(
        "Proofs stay small as the log grows",
        "Time to build or check one proof. A thousand times more entries costs a few more hashes.",
    )
    top = max(v for pts, *_ in lines for _, v in pts)
    step = next(s for s in (250, 500, 1_000, 2_000, 5_000, 10_000) if top / s <= 6)
    ticks = list(range(0, int(math.ceil(top / step) * step) + 1, step))
    sx = c.scale(1_000, 1_000_000, c.x0 + 20, c.x1 - 20, log=True)
    sy = c.scale(0, ticks[-1], c.y0, TOP + 16, log=False)
    c.y_axis(ticks, sy, lambda t: f"{t / 1000:g}", "microseconds")
    c.x_axis([1_000, 10_000, 100_000, 1_000_000], sx, human, "entries in the log (log scale)")
    # Keep end labels apart where two curves finish close together.
    ends = sorted(lines, key=lambda l: -l[0][-1][1])
    last_y = None
    for pts, colour, name, _ in ends:
        y = sy(pts[-1][1])
        dy = 4
        if last_y is not None and y - last_y < 14:
            dy += 14 - (y - last_y)
        last_y = y + dy - 4
        c.series(pts, sx, sy, colour, name, label_dy=dy)
    c.save("proofs.svg")


def latency(results):
    tools = [("nav", "net worth"), ("exposure", "look-through"), ("verify_claims", "claim check")]
    marks = [("p50_ns", COPPER, "median"), ("p99_ns", TEAL, "99th percentile"), ("p999_ns", VIOLET, "99.9th")]
    c = Chart(
        "Latency of a whole call",
        f"{results['latency']['nav']['calls']:,} calls per tool, every one timed: request in, signed answer out.",
        height=TOP + 30 + len(tools) * 46 + 78,
        left=120,
        right=40,
    )
    worst = max(results["latency"][tool]["p999_ns"] for tool, _ in tools)
    grid = [t for t in (10_000, 30_000, 100_000, 300_000, 1_000_000, 3_000_000, 10_000_000) if t < worst * 3.4]
    sx = c.scale(grid[0], grid[-1], c.x0, c.x1 - 60, log=True)
    bottom = TOP + 30 + len(tools) * 46
    for t in grid:
        c.line(sx(t), TOP + 14, sx(t), bottom)
        c.text(sx(t), bottom + 18, duration(t), anchor="middle")
    for i, (tool, name) in enumerate(tools):
        y = TOP + 44 + i * 46
        row = results["latency"][tool]
        c.text(c.x0 - 12, y + 4, name, fill=INK, anchor="end")
        c.line(sx(row["p50_ns"]), y, sx(row["p999_ns"]), y, stroke=MUTED, width=1.5)
        for key, colour, _ in marks:
            c.parts.append(
                f'<circle cx="{sx(row[key]):.1f}" cy="{y}" r="5" fill="{colour}" stroke="{SURFACE}" stroke-width="2"/>'
            )
        c.text(sx(row["p50_ns"]), y - 12, duration(row["p50_ns"]), fill=INK, anchor="middle")
        c.text(sx(row["p999_ns"]) + 10, y + 4, duration(row["p999_ns"]), fill=INK)
    x = c.x0
    for _, colour, name in marks:
        c.parts.append(f'<circle cx="{x + 5}" cy="{c.h - 22}" r="5" fill="{colour}"/>')
        c.text(x + 16, c.h - 18, name, fill=INK)
        x += 28 + len(name) * 7
    c.save("latency.svg")


def load(results):
    sweep = results["load"]
    lines = [
        ([(r["connections"], r["per_second"]) for r in sweep["memory"]], COPPER, "records in memory"),
        ([(r["connections"], r["per_second"]) for r in sweep["durable"]], TEAL, "synced to disk"),
    ]
    c = Chart(
        "Requests per second over HTTP, as agents are added",
        f"Each agent asks, waits for its signed answer, and asks again, for {sweep['seconds']} seconds. One writer thread.",
    )
    values = [v for pts, *_ in lines for _, v in pts]
    ys = decades(min(values), max(values))
    sx = c.scale(1, 256, c.x0 + 20, c.x1 - 20, log=True)
    sy = c.scale(ys[0], ys[-1], c.y0, TOP + 16, log=True)
    c.y_axis(ys, sy, human, "requests/s")
    c.x_axis([r["connections"] for r in sweep["memory"]], sx, str, "agents connected (log scale)")
    # The two lines meet at the right edge, where their names are written.
    gap = sy(lines[0][0][-1][1]) - sy(lines[1][0][-1][1])
    nudge = max(0, 14 - abs(gap)) / 2
    for (points, colour, name), dy in zip(lines, (4 - nudge, 4 + nudge)):
        c.series(points, sx, sy, colour, name, label_dy=dy)
    c.save("load.svg")


def scale(results):
    sizes = results["scale"]["sizes"]
    names = (("nav", COPPER, "net asset value"), ("exposure", TEAL, "exposure"), ("transactions", VIOLET, "transactions"))
    c = Chart(
        "One client's calls, as the office around them grows",
        "Median over HTTP for the same client, in synthetic offices of 250 to 4,000 clients.",
    )
    top = max(row[tool]["p50_us"] for row in sizes for tool, *_ in names)
    step = 10 ** math.floor(math.log10(top))
    ys = [n * step for n in range(0, math.ceil(top / step) + 2)]
    sx = c.scale(sizes[0]["clients"], sizes[-1]["clients"], c.x0 + 20, c.x1 - 20, log=True)
    sy = c.scale(0, ys[-1], c.y0, TOP + 16, log=False)
    c.y_axis(ys, sy, lambda v: f"{v:g} µs", "median")
    c.x_axis([row["clients"] for row in sizes], sx, lambda v: f"{v:,}", "clients in the office (log scale)")
    # Flat lines end close together; their names are spread to stay legible.
    ends = sorted(names, key=lambda n: -sizes[-1][n[0]]["p50_us"])
    for place, (tool, colour, name) in enumerate(ends):
        natural = sy(sizes[-1][tool]["p50_us"])
        wanted = sy(sizes[-1][ends[0][0]]["p50_us"]) + 14 * place
        points = [(row["clients"], row[tool]["p50_us"]) for row in sizes]
        c.series(points, sx, sy, colour, name, label_dy=4 + max(0, wanted - natural))
    c.save("scale.svg")


def main():
    results = collect()
    if not results:
        raise SystemExit("no benchmark results under target/criterion: run scripts/bench.sh first")
    lat = json.loads((ROOT / "target" / "latency.json").read_text())
    results["latency"] = lat
    results["load"] = json.loads((ROOT / "target" / "load.json").read_text())
    results["scale"] = json.loads((ROOT / "target" / "scale.json").read_text())
    OUT.mkdir(parents=True, exist_ok=True)
    report = {"machine": machine(), "results": results}
    (OUT / "results.json").write_text(json.dumps(report, indent=1, sort_keys=True) + "\n")
    for draw in (ledger, lens_scale, lens_cores, lens_vector, call_parts, proofs, latency, load, scale):
        draw(results)
    print(f"wrote {OUT.relative_to(ROOT)}/results.json and {len(list(OUT.glob('*.svg')))} charts")


if __name__ == "__main__":
    main()
