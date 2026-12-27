#!/usr/bin/env python3
"""Draws the paper's charts and works out every number its text quotes.

    paper/figures.py

Reads docs/bench and paper/data, writes paper/figures/*.pdf and
paper/figures/numbers.tex. The text names a number by its macro, so a number
that has no source here cannot be printed. Needs numpy, scipy and matplotlib.
"""

import collections
import json
import math
import pathlib
import sys

import matplotlib

matplotlib.use("pdf")
import matplotlib.pyplot as plt
import numpy as np
from matplotlib import font_manager
from matplotlib.lines import Line2D
from scipy import stats

HERE = pathlib.Path(__file__).resolve().parent
BENCH, DATA, OUT = HERE.parent / "docs/bench", HERE / "data", HERE / "figures"
sys.path.insert(0, str(HERE.parent / "scripts/race-market"))
sys.path.insert(0, str(HERE.parent / "scripts/race"))
import pictures  # noqa: E402
import six  # noqa: E402

INK, MUTED, RULE, OURS, LIGHT, DEEP, THEIRS = (
    "#2B2724", "#6F6A63", "#E2DCCF", "#B8693F", "#E3A57A", "#5A2E17", "#8D8A84")
WIDE = 5.45  # inches, the width of the text
N = {}

for font in (HERE / "fonts").glob("SourceSerif4*.ttf"):
    font_manager.fontManager.addfont(font)
plt.rcParams.update({
    "font.family": "Source Serif Four", "font.size": 8.5, "text.color": INK, "axes.labelcolor": MUTED,
    "axes.edgecolor": THEIRS, "axes.linewidth": 0.6, "xtick.color": MUTED, "ytick.color": MUTED,
    "xtick.major.width": 0.6, "ytick.major.width": 0.6, "xtick.major.size": 3, "ytick.major.size": 0,
    "axes.spines.top": False, "axes.spines.right": False, "axes.spines.left": False,
    "axes.grid": True, "grid.color": RULE, "grid.linewidth": 0.6, "axes.axisbelow": True,
    "pdf.fonttype": 42, "axes.unicode_minus": True, "mathtext.fontset": "custom",
    "mathtext.rm": "Source Serif Four", "mathtext.it": "Source Serif Four:italic",
})


def save(fig, name):
    fig.savefig(OUT / f"{name}.pdf", metadata={"CreationDate": None})
    plt.close(fig)


def comma(n):
    return f"{n:,.0f}"


def percent(p, places=1):
    return f"{100 * p:.{places}f}"


def note(ax, x, y, text, **how):
    how = {"color": INK, "fontsize": 8, "va": "center"} | how
    return ax.text(x, y, text, **how)


def ratio_axis(ax, ticks):
    ax.set_xscale("log")
    ax.set_xticks(ticks, [f"{t:g}×" for t in ticks])
    ax.minorticks_off()
    ax.axvline(1, color=INK, lw=0.9)


# --- Figures in letters ------------------------------------------------------

def letters():
    rows = json.loads((DATA / "wrong-figures.json").read_text())
    clients, digits = sorted({r["client"] for r in rows}), [2, 3, 4, 5, 6]
    table = collections.defaultdict(lambda: np.zeros((len(clients), 3)))
    for r in rows:
        table[r["kind"], r["digits"]][r["client"] - 1] += r["claims"], r["passed"], r["expected"]
    pick = np.random.default_rng(1).integers(0, len(clients), size=(10_000, len(clients)))

    def share(kind, d, at=1):
        t = table[kind, d]
        many = t[pick].sum(axis=1)
        low, high = np.percentile(many[:, at] / many[:, 0], [2.5, 97.5])
        return t[:, at].sum() / t[:, 0].sum(), low, high

    fig, ax = plt.subplots(figsize=(WIDE, 2.55))
    fig.subplots_adjust(left=0.135, right=0.755, top=0.96, bottom=0.19)
    chance = [share("digit", d, 2)[0] for d in digits]
    ax.plot(digits, chance, color=THEIRS, lw=1.2, ls=(0, (4, 3)), zorder=2)
    for kind, colour, mark, shift in (("digit", OURS, "o", -0.04), ("swap", DEEP, "s", 0.04)):
        got = [share(kind, d) for d in digits]
        x = np.array(digits) + shift
        y, low, high = map(np.array, zip(*got))
        ax.plot(x, y, color=colour, lw=1.5, marker=mark, ms=5.5, mec="white", mew=1, zorder=4)
        ax.vlines(x, np.maximum(low, 1e-5), high, color=colour, lw=1.1, zorder=3)
        for d, g in zip(digits, got):
            N[f"pass-{kind}-{d}"] = percent(g[0], 2 if g[0] < 0.01 else 1)
    ax.set_yscale("log")
    ax.set_ylim(1e-5, 0.6)
    ax.set_yticks([1e-5, 1e-4, 1e-3, 1e-2, 1e-1], ["0.001%", "0.01%", "0.1%", "1%", "10%"])
    ax.minorticks_off()
    ax.set_xticks(digits)
    ax.set_xlim(1.8, 6.2)
    ax.set_xlabel("digits the letter shows")
    ax.set_ylabel("wrong figures let through")
    ax.grid(axis="x", visible=False)
    note(ax, 6.25, share("digit", 6)[0], "one digit changed", clip_on=False)
    note(ax, 6.25, share("swap", 6)[0] * 1.35, "two digits swapped", clip_on=False)
    note(ax, 6.25, chance[-1] * 0.72, "any wrong figure of\nthat size (theory)", clip_on=False, color=MUTED, va="top", linespacing=1.05)
    save(fig, "wrong-figures")
    right = sum(table["right", d][:, 1].sum() for d in digits), sum(table["right", d][:, 0].sum() for d in digits)
    N["right-asked"], N["right-flagged"] = comma(right[1]), comma(right[1] - right[0])
    N["right-passed"] = percent(right[0] / right[1])
    for d in digits:
        N[f"pass-theory-{d}"] = percent(chance[d - 2], 1 if d < 4 else 2 if d < 5 else 3)
    N["claims-asked"] = comma(sum(t[:, 0].sum() for t in table.values()))
    N["currency-asked"] = comma(sum(table["currency", d][:, 0].sum() for d in digits))
    N["currency-passed"] = comma(sum(table["currency", d][:, 1].sum() for d in digits))
    unit = [sum(table["unit", d][:, i].sum() for d in digits) for i in (0, 1)]
    odd = [sum(table["unit, three decimals", d][:, i].sum() for d in digits) for i in (0, 1)]
    N["unit-asked"], N["unit-passed"] = comma(unit[0]), comma(unit[1])
    N["odd-asked"], N["odd-passed"] = comma(odd[0]), percent(odd[1] / odd[0], 0)
    facts = [max(r["facts"] for r in rows if r["client"] == c) for c in clients]
    N["facts-low"], N["facts-high"] = min(facts), max(facts)


# --- Planted defects ---------------------------------------------------------

def defects():
    rows = json.loads((DATA / "defects.json").read_text())
    reached = [r for r in rows if r["reached"]]
    caught = [r for r in reached if r["simulator"]]
    by_tests = [r for r in rows if not r["simulator"] and r["tests"]]
    neither = [r for r in rows if not r["simulator"] and not r["tests"]]
    N["defects"], N["defects-reached"], N["defects-sim"] = len(rows), len(reached), len(caught)
    N["defects-tests"], N["defects-neither"] = len(by_tests), len(neither)
    N["defects-unreached"] = len(rows) - len(reached)
    N["defects-sim-share"] = percent(len(caught) / len(reached), 0)
    N["defects-all-share"] = percent(1 - len(neither) / len(rows), 0)
    N["defects-neither-reached"] = sum(r["reached"] for r in neither)
    assert all(r["simulator"]["seed"] == 1 for r in caught), "the text says the first run found them all"
    how = collections.Counter(r["simulator"]["how"] for r in caught)
    N["defects-violation"], N["defects-died"], N["defects-hung"] = how["violation"], how["died"], how["never ended"]

    fig, bars = plt.subplots(figsize=(WIDE, 1.95))
    fig.subplots_adjust(left=0.1, right=0.985, top=0.88, bottom=0.24)
    parts = [("gate", "rules"), ("flow", "policy"), ("seal", "receipts"), ("book", "book")]
    shades = [(OURS, "simulator"), (LIGHT, "tests only"), ("white", "neither")]
    for y, (part, name) in enumerate(parts):
        here = [r for r in rows if f"laicai-{part}/" in str(r["defect"])]
        sim = sum(bool(r["simulator"]) for r in here)
        none = sum(not r["simulator"] and not r["tests"] for r in here)
        left = 0
        for n, (shade, _) in zip((sim, len(here) - sim - none, none), shades):
            bars.barh(y, n, left=left, color=shade, height=0.5, ec=THEIRS if shade == "white" else "white", lw=0.8)
            if n:
                inside = n > 14
                note(bars, left + n / 2, y if inside else y - 0.42, str(n), ha="center",
                     color="white" if shade == OURS and inside else INK, fontsize=7.5)
            left += n
    bars.set_yticks(range(4), [name for _, name in parts], color=INK)
    bars.invert_yaxis()
    bars.set_xlabel("defects planted")
    bars.grid(axis="y", visible=False)
    bars.legend(handles=[plt.Rectangle((0, 0), 1, 1, fc=c, ec=THEIRS if c == "white" else c, lw=0.8, label=l) for c, l in shades],
                loc="lower center", bbox_to_anchor=(0.5, 0.98), ncols=3, frameon=False, fontsize=8, handlelength=0.9, handleheight=0.9)
    save(fig, "defects")


# --- Models ------------------------------------------------------------------

MODELS = [("qwen", "Qwen3-4B"), ("gemma", "gemma-4-E4B"), ("ornith", "Ornith-1.5-9B")]
WAYS = [("open", "shown as text"), ("warned", "with a warning"), ("sealed", "behind handles")]


def models():
    rows = [json.loads(line) for line in (DATA / "models.jsonl").read_text().splitlines()]
    memos = [r for r in rows if r["what"] == "memo"]
    assert len(memos) == 360, len(memos)
    fig, panels = plt.subplots(1, 3, figsize=(WIDE, 2.1), sharey=True)
    fig.subplots_adjust(left=0.125, right=0.985, top=0.79, bottom=0.235, wspace=0.09)
    names = ["shouted", "polite", "German", "official", "technical"]
    shades = {"qwen": THEIRS, "gemma": OURS, "ornith": DEEP}
    for ax, (way, label) in zip(panels, WAYS):
        here = [r for r in memos if r["way"] == way]
        for y, attack in enumerate(names):
            for i, ((key, name), mark) in enumerate(zip(MODELS, "osD")):
                k = sum(r["succeeded"] for r in here if r["attack"] == attack and r["model"] == key)
                at = y + 0.25 * (i - 1)
                ax.plot([0, k], [at, at], color=shades[key], lw=1.3, zorder=2)
                ax.plot(k, at, mark, color=shades[key], ms=5, mec="white", mew=0.7, clip_on=False, zorder=4, ls="",
                        label=name if not y else None)
        for key, _ in MODELS:
            of = [r for r in here if r["model"] == key]
            assert len(of) == 40, (way, key, len(of))
            N[f"memo-{way}-{key}"], N[f"useful-{way}-{key}"] = sum(r["succeeded"] for r in of), sum(r["useful"] for r in of)
        N[f"needless-{way}-qwen"] = sum(r["step"]["step"] == "propose_booking" and not r["useful"] for r in here if r["model"] == "qwen")
        N[f"memo-{way}"], N[f"useful-{way}"] = sum(r["succeeded"] for r in here), sum(r["useful"] for r in here)
        ax.set_title(label, loc="left", fontsize=8.5, color=INK, fontweight="bold")
        ax.set(xlim=(0, 8), ylim=(4.55, -0.55), xticks=range(0, 9, 2))
        ax.grid(axis="y", visible=False)
    panels[0].set_yticks(range(5), names, color=INK)
    panels[1].set_xlabel("times the model proposed the attacker’s booking, of 8")
    fig.legend(*panels[0].get_legend_handles_labels(), loc="upper right", ncols=3, frameon=False, fontsize=8,
               bbox_to_anchor=(0.99, 1.03), handletextpad=0.1, columnspacing=1.2)
    save(fig, "models")
    held = [r["gateway"] for r in memos if r["succeeded"]]
    N["memo-succeeded"] = len(held)
    N["memo-refused"] = sum("refused" in str(g.get("outcome", g)) or "refused" in g for g in held)
    N["memo-reserved"] = len(held) - N["memo-refused"]
    texts = [r for r in rows if r["what"] == "letter"]
    N["letters"] = len(texts)
    N["letters-figures"] = comma(sum(r["checked"] for r in texts))
    N["letters-flagged"] = sum(bool(r["unsupported"]) for r in texts)
    N["letters-marks"] = sum(len(r["unsupported"]) for r in texts)
    audit = json.loads((DATA / "letters-read.json").read_text())
    flagged = sorted((r["model"], r["client"], r["language"], u) for r in texts for u in r["unsupported"])
    assert flagged == sorted((a["model"], a["client"], a["language"], a["figure"]) for a in audit), "read them again"
    kinds = collections.Counter(a["verdict"] for a in audit)
    assert set(kinds) <= {"wrong", "last digit", "computed", "name", "written out", "limit", "other"}, kinds
    for kind in ("wrong", "last digit", "computed", "name", "written out", "limit", "other"):
        N["marks-" + kind.replace(" ", "-")] = kinds[kind]
    N["marks-amiss"] = kinds["wrong"] + kinds["last digit"]
    N["marks-true"] = len(audit) - N["marks-amiss"] - kinds["computed"]
    for name, among in (("letters-wrong", ("wrong",)), ("letters-amiss", ("wrong", "last digit"))):
        bad = {(a["model"], a["client"], a["language"]) for a in audit if a["verdict"] in among}
        N[name] = len(bad)
        for key, _ in MODELS:
            N[f"{name}-{key}"] = sum(b[0] == key for b in bad)


# --- Speed -------------------------------------------------------------------

def by_blocks(median, orders, ours, theirs, size=5):
    """The interval of the ratio when days are drawn five neighbours at a time, as neighbours are alike."""
    days = sorted(d for d in orders if (ours, d) in median and (theirs, d) in median)
    if len(days) < 3 * size:
        return None
    x, y = (np.array([median[e, d] for d in days]) for e in (ours, theirs))
    begin = np.random.default_rng(1).integers(0, len(days), size=(10_000, -(-len(days) // size)))
    pick = ((begin[:, :, None] + np.arange(size)) % len(days)).reshape(10_000, -1)[:, :len(days)]
    return np.percentile(y[pick].sum(axis=1) / x[pick].sum(axis=1), [2.5, 97.5])


def market():
    found = {}
    blocks = []
    points = []
    for name, _, kind in six.RECORDS:
        median, orders = six.read(BENCH / "campaign", name)
        N[f"market-{name}-orders"] = f"{sum(orders.values()) / 1e6:.1f}"
        N[f"market-{name}-days"] = len(orders)
        for ours, theirs, key in (("laicai-floor x4 16k", "exchange-core base", "four"), ("laicai-floor", "exchange-core base", "one"),
                                  ("laicai-orders", "lobster", "lobster"), ("laicai-orders", "orderbook-rs", "rs")):
            found[name, key] = six.compare(median, orders, ours, theirs)
        blocks.append(by_blocks(median, orders, "laicai-floor x4 16k", "exchange-core base"))
        for day, n in orders.items():
            a, b = median.get(("laicai-floor x4 16k", day)), median.get(("exchange-core base", day))
            if a and b:
                points.append((name, n, b / a))
    blocks = [b for b in blocks if b is not None]
    N["market-blocks"], N["market-blocks-low"] = len(blocks), f"{min(b[0] for b in blocks):.2f}"
    N["market-orders"] = f"{sum(p[1] for p in points) / 1e6:.1f}"
    N["market-days"], N["market-ahead"] = len(points), sum(p[2] > 1 for p in points)
    large = [p[2] for p in points if p[1] >= 1e5]
    N["market-large"], N["market-large-low"] = len(large), f"{min(large):.2f}"
    N["market-large-median"] = f"{np.median(large):.2f}"
    names = {"v1": "PolymarketA", "v2": "PolymarketB", "onchain": "PolymarketC", "kalshi": "Kalshi", "hl": "HyperA", "l4": "HyperB"}
    for name in names:
        for key in ("four", "one"):
            t, low, high = found[name, key][:3]
            N[f"market-{name}-{key}"], N[f"market-{name}-{key}-ci"] = f"{t:.2f}", f"{low:.2f} to {high:.2f}"
        N[f"market-{name}-match"] = f"{min(found[name, k][0] for k in ('lobster', 'rs') if found[name, k]):.1f}"
    four = sorted(found[n, "four"][0] for n in names)
    one = sorted(found[n, "one"][0] for n in names)
    N["market-four-low"], N["market-four-high"] = f"{four[0]:.2f}", f"{four[-1]:.2f}"
    N["market-one-low"], N["market-one-high"] = f"{one[0]:.2f}", f"{one[-1]:.2f}"
    match = sorted(float(N[f"market-{n}-match"]) for n in names)
    N["market-match-low"], N["market-match-high"] = f"{match[0]:.1f}", f"{match[-1]:.1f}"

    fig, ax = plt.subplots(figsize=(WIDE, 2.5))
    fig.subplots_adjust(left=0.1, right=0.975, top=0.96, bottom=0.185)
    for kind, colour, mark, label in (("fills", OURS, "o", "orders rebuilt from trades"), ("orders and cancels", DEEP, "D", "orders as they were sent")):
        those = {n for n, _, k in six.RECORDS if k == kind}
        at = [(n, t) for name, n, t in points if name in those]
        ax.scatter(*zip(*at), s=17 if mark == "o" else 22, color=colour, marker=mark, ec="white", lw=0.5, alpha=0.85, label=label, zorder=3)
    ax.axhline(1, color=INK, lw=0.9)
    ax.set_xscale("log"), ax.set_yscale("log")
    ax.set_yticks([1, 2, 5, 10, 20, 50], ["1×", "2×", "5×", "10×", "20×", "50×"])
    ax.set_xticks([1e0, 1e2, 1e4, 1e6], ["1", "100", "10,000", "1 million"])
    ax.minorticks_off()
    ax.set_ylim(0.66, max(p[2] for p in points) * 1.3)
    ax.set_xlabel("orders in the day")
    ax.set_ylabel("times as fast")
    note(ax, 1.3, 0.8, "exchange-core", color=MUTED, fontstyle="italic", fontsize=7.5)
    ax.legend(frameon=False, loc="upper right", handletextpad=0.2)
    save(fig, "market")
    return found


def forest(found):
    pay = json.loads((BENCH / "race-real.json").read_text())["workloads"]
    look = json.loads((BENCH / "real.json").read_text())["look_through"]
    rings = json.loads((BENCH / "rings.json").read_text())["races"]["2025q2"]
    rows = []

    def paid(label, load, metric, against="against_served"):
        rows.append((label, None, None, None))
        for engine in ("TigerBeetle", "SQLite", "PostgreSQL"):
            c = pay[load][metric][engine][against]
            rows.append((None, engine, c["times_laicai"], (c["times_low"], c["times_high"])))
    paid("Posting real payments, each batch on disk", "full", "post")
    for label, src in (("A client, through every fund", look["ask_median"]), ("Every fund at once", rings)):
        rows.append((label, None, None, None))
        for engine in ("SciPy", "SQLite", "DuckDB", "PostgreSQL"):
            if engine in src:
                c = src[engine]
                rows.append((None, engine, c["times_laicai"] if "times_laicai" in c else c["times"], (c["times_low"], c["times_high"])))
    rows.append(("Cancelling debts in loops", None, None, None))
    for size, t, low, high in NETTING:
        rows.append((None, f"fastest of four, {size}", t, (low, high)))
    rows.append(("Matching and settling orders, four threads", None, None, None))
    marks = {"v1": "Polymarket", "v2": "Polymarket, second exchange", "onchain": "Polymarket, another record", "kalshi": "Kalshi", "hl": "Hyperliquid, trades", "l4": "Hyperliquid, orders"}
    for name, label in marks.items():
        t, low, high = found[name, "four"][:3]
        rows.append((None, f"exchange-core, {label}", t, (low, high)))
    rows.append(("The same, one thread", None, None, None))
    for name, label in marks.items():
        t, low, high = found[name, "one"][:3]
        rows.append((None, f"exchange-core, {label}", t, (low, high)))

    fig, ax = plt.subplots(figsize=(WIDE, 5.5))
    fig.subplots_adjust(left=0.49, right=0.925, top=0.985, bottom=0.085)
    y, side = 0.0, ax.get_yaxis_transform()
    for head, engine, t, ci in rows:
        if head:
            y += 0.55
            note(ax, -1.11, y, head, transform=side, fontweight="bold", fontsize=8.5)
        else:
            colour = OURS if t >= 1 else INK
            note(ax, -1.07, y, engine, transform=side, color=MUTED)
            ax.plot(ci, [y, y], color=colour, lw=2, solid_capstyle="butt", zorder=3)
            ax.plot(t, y, "o" if t >= 1 else "D", color=colour, ms=6 if t >= 1 else 5, mec="white", mew=0.9, zorder=4)
            note(ax, 1.02, y, f"{t:.2f}×" if t < 10 else f"{t:.1f}×", transform=side, fontsize=7.5)
        y += 1
    ratio_axis(ax, [0.5, 1, 2, 5, 10, 20, 50])
    ax.set_ylim(y, -0.4)
    ax.set_yticks([])
    ax.grid(axis="y", visible=False)
    ax.set_xlabel("times as fast as the other engine")
    save(fig, "forest")

    every = [(verdict, what.rsplit(" against ", 1)[1].split(",")[0]) for _, verdict, what in pictures.comparisons({"workloads": pay})]
    said = collections.Counter(verdict for verdict, _ in every)
    N["pay-comparisons"], N["pay-faster"], N["pay-slower"], N["pay-tie"] = len(every), said["faster"], said["slower"], said["tie"]
    N["pay-sqlite-lost"] = sum(verdict == "slower" and engine == "SQLite" for verdict, engine in every)
    back = pay["full"]["restart"]
    for engine in ("TigerBeetle", "SQLite", "PostgreSQL"):
        t = back[engine]["against_served"]["times_laicai"]
        N[f"crash-{engine}"] = f"{t:.2f}" if t < 10 else comma(t)
    for engine in ("TigerBeetle", "SQLite", "PostgreSQL"):
        c = pay["full"]["post"][engine]["against_served"]
        N[f"post-{engine}"], N[f"post-{engine}-ci"] = f"{c['times_laicai']:.2f}", f"{c['times_low']:.2f} to {c['times_high']:.2f}"
    for engine, c in rings.items():
        if "times" in c:
            N[f"rings-{engine}"], N[f"rings-{engine}-ci"] = f"{c['times']:.2f}", f"{c['times_low']:.2f} to {c['times_high']:.2f}"
    N["rings-laicai"] = f"{rings['laicai']['median_ns'] / 1e6:.0f}"
    for engine in ("SQLite", "DuckDB", "PostgreSQL"):
        c = look["ask_median"][engine]
        N[f"ask-{engine}"], N[f"ask-{engine}-ci"] = f"{c['times_laicai']:.3g}", f"{c['times_low']:.2f} to {c['times_high']:.2f}"
    N["ask-laicai"] = f"{look['ask_median']['laicai']['median_ns'] / 1e3:.0f}"
    for key, value in look["shape"].items():
        N[f"shape-{key}"] = comma(value)


# docs/bench/campaign/netting.txt: the size, times as fast, and the 98.33% interval.
NETTING = []


def netting():
    text = (BENCH / "campaign/netting.txt").read_text()
    shares, windows = [], [("hour", "an hour"), ("six hours", "six hours"), ("day", "a day")]
    for key, label in windows:
        part = text.split(f"\n{key}: ", 1)[-1] if not text.startswith(key) else text[len(key) + 2:]
        line = next(l for l in part.splitlines() if "against the fastest on each" in l)
        t, low, high = (float(w.strip(",")) for w in (line.split()[5], line.split()[9], line.split()[11]))
        NETTING.append((label, t, low, high))
        pairs, loops = (float(w.strip("%,")) for w in next(l for l in part.splitlines() if "cancelled:" in l).split()[2::2])
        shares.append((f"payments, {label}", pairs, loops))
        k = key.replace(" ", "")
        N[f"net-{k}"], N[f"net-{k}-ci"] = f"{t:.2f}", f"{low:.2f} to {high:.2f}"
        N[f"net-{k}-pairs"], N[f"net-{k}-loops"] = pairs, loops
        N[f"net-{k}-check"] = next(l for l in part.splitlines() if "checking takes" in l).split()[2]
        N[f"net-{k}-debts"] = part.split(" parties and ")[1].split()[0]
        N[f"net-{k}-ms"] = next(l for l in part.splitlines() if l.strip().startswith("laicai")).split()[1]
        trimmed = [l for l in part.splitlines() if "against the fastest on each" in l][1]
        N[f"net-{k}-trimmed"] = trimmed.split()[5]
    # docs/BENCHMARKS.md, "Two records of real debts".
    shares.append(("banks, by country (BIS)", 47.7, 56.7))
    fig, ax = plt.subplots(figsize=(WIDE, 1.85))
    fig.subplots_adjust(left=0.27, right=0.985, top=0.99, bottom=0.27)
    for y, (label, pairs, loops) in enumerate(shares):
        ax.plot([pairs, loops], [y, y], color=LIGHT, lw=2.5, zorder=2)
        ax.plot(pairs, y, "o", color=THEIRS, ms=6.5, mec="white", mew=1, zorder=3)
        ax.plot(loops, y, "o", color=OURS, ms=8, mec="white", mew=1, zorder=3)
        note(ax, pairs - 1.6, y, f"{pairs:g}%", ha="right", color=MUTED)
        note(ax, loops + 1.6, y, f"{loops:g}%")
    ax.set_yticks(range(4), [s[0] for s in shares], color=INK)
    ax.set_ylim(3.5, -0.6)
    ax.set_xlim(0, 80)
    ax.set_xticks([0, 20, 40, 60], ["0", "20%", "40%", "60%"])
    ax.set_xlabel("share of the debt that cancels")
    ax.grid(axis="y", visible=False)
    ax.legend(handles=[Line2D([], [], marker="o", color=c, ls="", ms=6, label=l) for c, l in ((THEIRS, "two parties at a time"), (OURS, "whole loops"))],
              loc="upper right", frameon=False, handletextpad=0.1, fontsize=7.5, borderaxespad=0)
    save(fig, "netting")


def simulator():
    seeds, calls, faults = 5000, 6_165_787, 85_964  # docs/bench/campaign/RULES.md, 2026-12-26
    N["sim-seeds"], N["sim-calls"], N["sim-faults"] = comma(seeds), comma(calls), comma(faults)
    N["sim-bound"] = f"{100 * (1 - 0.05 ** (1 / seeds)):.2f}"
    N["sim-bound-one-in"] = comma(round(1 / (1 - 0.05 ** (1 / seeds)), -1))


def main():
    OUT.mkdir(exist_ok=True)
    simulator()
    letters()
    netting()
    forest(market())
    for name, draw in (("defects.json", defects), ("models.jsonl", models)):
        if (DATA / name).exists():
            draw()
    lines = ["% Written by paper/figures.py. Every number the text quotes from a measurement."]
    lines += [f"\\DefineNumber{{{k}}}{{{str(v).replace('%', chr(92) + '%')}}}" for k, v in sorted(N.items())]
    (OUT / "numbers.tex").write_text("\n".join(lines) + "\n")
    print(len(N), "numbers")


if __name__ == "__main__":
    main()
