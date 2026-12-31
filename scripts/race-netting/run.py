#!/usr/bin/env python3
"""The netting race: how fast is the most that cancels around loops found?

    scripts/race-netting/run.py fetch <dir>     20 days of payments, some 300 MB of download each
    scripts/race-netting/run.py race <dir>      ten rounds a graph; carries on where it stopped
    scripts/race-netting/run.py report <dir>    the figures
    scripts/race-netting/run.py worth <dir>     what a clearing of each graph comes to
    scripts/race-netting/run.py chains <dir>    how many chains each day's clearing takes
    scripts/race-netting/run.py lent <dir>      what cash from outside adds, by who is given it
    scripts/race-netting/run.py real <dir>      the same on real debts (obligations.py)

    needs g++, LEMON (liblemon-dev), and the ortools, duckdb, pandas and
    numpy packages for Python

The payments are USDT and USDC on Ethereum (scripts/race/stablecoins.py),
read as if each were a debt from payer to payee. They were not. This
measures the shape of a real payment graph and nothing anybody would have
saved. The rules were written down before the days were fetched; they are
in docs/BENCHMARKS.md.
"""

import concurrent.futures
import datetime
import json
import pathlib
import random
import statistics
import struct
import subprocess
import sys

import numpy as np

HERE = pathlib.Path(__file__).resolve().parent
LOOKED_AT = [datetime.date(2025, 6, d) for d in (1, 2, 3)]
SIZES = {"hour": 24, "six hours": 4, "day": 1}
ROUNDS = 10
# The fastest settings of each on the days looked at. Where two were close
# both run, and the faster of them counts on each graph.
RIVALS = {
    "hour": ["ortools least", "ns-first most", "ns-first least", "ns-block most", "cs-augment most"],
    "six hours": ["ortools least", "ns-candidate least", "ns-block least", "cs-partial most"],
    "day": ["ortools least", "ns-candidate least", "ns-block least", "cs-partial most"],
}


def drawn():
    """The 20 days, and where in each the shorter stretches begin."""
    first, last = datetime.date(2024, 1, 1), datetime.date(2025, 10, 31)
    days = [first + datetime.timedelta(n) for n in range((last - first).days + 1)]
    draw = random.Random(20261225)
    days = draw.sample([d for d in days if d not in LOOKED_AT], 20)
    return [(str(day), {size: draw.randrange(parts) for size, parts in SIZES.items()}) for day in days]


def graph(moves, out):
    """Adds payments up by payer and payee, in cents, and writes the graph."""
    cents = (moves["amount"] // 10**4).astype(np.uint64)
    moves, cents = moves[cents > 0], cents[cents > 0]
    names, at = np.unique(np.concatenate([moves["debit"], moves["credit"]]), return_inverse=True)
    payer, payee = at[: len(moves)].astype(np.uint64), at[len(moves) :].astype(np.uint64)
    pairs, at = np.unique(payer << np.uint64(32) | payee, return_inverse=True)
    arcs = np.zeros(len(pairs), np.dtype([("from", "<u4"), ("to", "<u4"), ("amount", "<u8")]))
    arcs["from"], arcs["to"] = pairs >> np.uint64(32), pairs & np.uint64(2**32 - 1)
    np.add.at(arcs["amount"], at, cents)
    with open(out, "wb") as file:
        np.array([len(names), len(arcs)], "<u4").tofile(file)
        arcs.tofile(file)
    # What setting off within each pair alone would cancel.
    back = (pairs << np.uint64(32)) | (pairs >> np.uint64(32))
    where = np.minimum(np.searchsorted(pairs, back), len(pairs) - 1)
    both = pairs[where] == back
    set_off = int(np.minimum(arcs["amount"], arcs["amount"][where])[both].sum())
    return {"payments": len(moves), "parties": len(names), "debts": len(arcs), "gross": int(cents.sum()), "pairs": set_off}


def fetch(root):
    for day, begins in drawn():
        where = root / day
        if (where / "graphs.json").exists():
            continue
        subprocess.run([sys.executable, HERE.parent / "race" / "stablecoins.py", where, "--from", day, "--days", "1"], check=True)
        moves = np.fromfile(where / "stablecoins.moves", np.dtype([("debit", "<u4"), ("credit", "<u4"), ("amount", "<u8")]))
        about = {}
        for size, parts in SIZES.items():
            one = len(moves) // parts
            about[size] = graph(moves[begins[size] * one :][:one], where / f"{size}.graph")
        for leftover in ("stablecoins.moves", f"days/{day}.parquet"):
            (where / leftover).unlink()
        (where / "graphs.json").write_text(json.dumps(about))
        print(day, about["day"], flush=True)


def build(root, rivals=True):
    subprocess.run(["cargo", "build", "--release", "--quiet"], cwd=HERE, check=True)
    if not rivals:
        return
    flags = ["-O3", "-march=native", "-DNDEBUG", "-std=c++17"]
    subprocess.run(["g++", *flags, "-o", root / "lemon", HERE / "lemon.cc"], check=True)


def command(root, who, path):
    solver, _, question = who.partition(" ")
    if solver == "laicai":
        return [HERE / "target/release/race-netting", path]
    if solver == "ortools":
        return [sys.executable, HERE / "ortools_side.py", path, question]
    return [root / "lemon", path, solver, question]


def compete(root, names, path):
    """Rounds in turn, a different one first each time. Everybody has the
    graph in memory already and waits to be told to go."""
    pipes = {"stdin": subprocess.PIPE, "stdout": subprocess.PIPE, "text": True}
    sides = {who: subprocess.Popen(command(root, who, path), **pipes) for who in names}
    times = {who: [] for who in names}
    answers, checks = set(), []
    for turn in range(ROUNDS + 1):
        for k in range(len(names)):
            who = names[(turn + k) % len(names)]
            sides[who].stdin.write("go\n")
            sides[who].stdin.flush()
            total, took, checked = map(int, sides[who].stdout.readline().split())
            answers.add(total)
            if turn > 0:  # the first is to warm up
                times[who].append(took)
                if who == "laicai":
                    checks.append(checked)
    for side in sides.values():
        side.stdin.close()
        side.wait()
    assert len(answers) == 1, f"{path}: they disagree: {answers}"
    return {"cleared": answers.pop(), "times": times, "checked": statistics.median(checks)}


def race(root):
    build(root)
    done = root / "results.jsonl"
    have = {(r["day"], r["size"]) for r in map(json.loads, done.open())} if done.exists() else set()
    for day, _ in drawn():
        about = json.loads((root / day / "graphs.json").read_text())
        for size in SIZES:
            if (day, size) in have:
                continue
            path = root / day / f"{size}.graph"
            result = {"day": day, "size": size, **about[size], **compete(root, ["laicai", *RIVALS[size]], path)}
            # The same again for the part on loops, which is what laicai cuts
            # the graph down to first. Not part of the test.
            trimmed = root / day / f"{size}.trimmed"
            subprocess.run([*command(root, "laicai", path), "--trimmed", trimmed], check=True)
            on_loops = compete(root, ["laicai", *RIVALS[size]], trimmed)
            assert on_loops["cleared"] == result["cleared"]
            result["trimmed"] = on_loops["times"]
            with done.open("a") as out:
                out.write(json.dumps(result) + "\n")
            print(day, size, "done", flush=True)


def interval(values, alpha):
    """The middle value, and where the middle of resampled days falls."""
    draw = random.Random(1)
    middles = sorted(statistics.median(draw.choices(values, k=len(values))) for _ in range(20_000))
    low, high = int(alpha / 2 * len(middles)), int((1 - alpha / 2) * len(middles)) - 1
    return statistics.median(values), middles[low], middles[high]


def report(root):
    rows = [json.loads(line) for line in (root / "results.jsonl").open()]
    wins = 0
    for size in SIZES:
        some = [r for r in rows if r["size"] == size]
        middle = lambda key: statistics.median(key(r) for r in some)
        print(f"\n{size}: {len(some)} graphs, in the middle {middle(lambda r: r['parties']):,.0f} parties and {middle(lambda r: r['debts']):,.0f} debts")
        share = lambda key: middle(lambda r: 100 * r[key] / r["gross"])
        print(f"  cancelled: pairs {share('pairs'):.1f}%, loops {share('cleared'):.1f}%")
        for field in ("times", "trimmed"):
            took = lambda r, who: statistics.median(r[field][who])
            print("  given the whole graph" if field == "times" else "  given only what is on loops (not part of the test)")
            for who in ["laicai", *RIVALS[size]]:
                print(f"    {who:20} {middle(lambda r: took(r, who)) / 1e6:9.2f} ms")
            for name in ("ortools", "ns", "cs", ""):
                ratios = [min(took(r, w) for w in RIVALS[size] if w.startswith(name)) / took(r, "laicai") for r in some]
                mid, low, high = interval(ratios, 0.05 / 3)
                lost = sum(ratio <= 1 for ratio in ratios)
                print(f"    against {name or 'the fastest on each':20} {mid:6.2f} times as fast, {low:.2f} to {high:.2f}, lost {lost}")
                wins += field == "times" and not name and low > 1
        print(f"  checking takes {middle(lambda r: r['checked']) / 1e6:.2f} ms")
    print(f"\nclear of 1 in {wins} of {len(SIZES)} sizes")


def worth(root):
    """What a clearing comes to; not timed, so other work may go on beside it."""
    build(root)
    for size in SIZES:
        rows = []
        for day, _ in drawn():
            gross = json.loads((root / day / "graphs.json").read_text())[size]["gross"]
            ours = command(root, "laicai", root / day / f"{size}.graph")
            said = subprocess.run([*ours, "--worth"], check=True, capture_output=True, text=True).stdout
            cleared, transfers, with_cash, cash = map(int, said.split())
            rows.append((transfers, 100 * cleared / gross, 100 * with_cash / gross, 100 * cash / gross))
        transfers, alone, more, cash = map(list, zip(*rows))
        middle = statistics.median
        print(f"{size}: a clearing takes {middle(transfers):,.0f} transfers in the middle, {min(transfers):,} to {max(transfers):,}")
        print(f"  cancelled {middle(alone):.1f}% with no cash, {middle(more):.1f}% with cash of {middle(cash):.1f}%")


def chains(root):
    """How many chains of a book's transfers each day's clearing takes."""
    build(root)
    rows = []
    for day, _ in drawn():
        ours = command(root, "laicai", root / day / "day.graph")
        said = subprocess.run([*ours, "--worth"], check=True, capture_output=True, text=True).stdout
        one = int(said.split()[1])
        said = subprocess.run([*ours, "--chains"], check=True, capture_output=True, text=True).stdout
        count, transfers, longest, nanos = map(int, said.split())
        rows.append((count, one, transfers, nanos / 1e6))
        print(f"{day}: {one:,} transfers as one chain; {count} chains of {transfers:,} together, the longest {longest:,}; split in {nanos / 1e6:.1f} ms", flush=True)
    count, one, transfers, millis = map(list, zip(*rows))
    middle = statistics.median
    print(f"days that fit one chain: {sum(c == 1 for c in count)} of {len(rows)}; booked in chains: {len(rows)} of {len(rows)}")
    print(f"chains: {middle(count)} in the middle, {min(count)} to {max(count)}; transfers {middle(transfers) / middle(one):.2f} times those of one chain; split in {middle(millis):.1f} ms, at most {max(millis):.1f}")


def lent(root):
    """The same cash given evenly and where it cancels the most, on every
    day drawn and on the banks' debts if obligations.py fetched them."""
    build(root, rivals=False)
    graphs = {day: root / day / "day.graph" for day, _ in drawn()}
    if (root / "bis.graph").exists():
        graphs["banks"] = root / "bis.graph"
    say = lambda path: subprocess.run([*command(root, "laicai", path), "--lent"], check=True, capture_output=True, text=True)
    with concurrent.futures.ThreadPoolExecutor(3) as pool:
        rows = dict(zip(graphs, (json.loads(said.stdout) for said in pool.map(say, graphs.values()))))
    print(json.dumps(rows, indent=1))
    days = [row for name, row in rows.items() if name != "banks"]
    for name, some in (("the days", days), ("banks", [rows[n] for n in rows if n == "banks"])):
        for n in range(3 if some else 0):
            adds = lambda row, how: (row["lent"][n][how] - row["without"]) / row["lent"][n]["cash"]
            figures = {how: [adds(row, how) for row in some] for how in ("evenly", "best")}
            told = "; ".join(f"{how} {statistics.median(f):.2f} ({min(f):.2f} to {max(f):.2f})" for how, f in figures.items())
            print(f"{name}, cash of {some[0]['lent'][n]['share'] / 100}% of what is owed, each dollar cancels: {told}", file=sys.stderr)


def real(root):
    """The same on real debts, which obligations.py fetched into `root`. Read
    beside the race and no part of its test: these graphs were not drawn."""
    build(root)
    rivals = sorted({name for names in RIVALS.values() for name in names})
    for path in sorted(root.glob("*.graph")):
        bytes_ = path.read_bytes()
        parties, count = struct.unpack_from("<II", bytes_)
        owed = {(a, b): n for a, b, n in struct.iter_unpack("<IIQ", bytes_[8:])}
        gross = sum(owed.values())
        pairs = sum(min(n, owed.get((b, a), 0)) for (a, b), n in owed.items())
        said = subprocess.run([*command(root, "laicai", path), "--worth"], check=True, capture_output=True, text=True).stdout
        cleared, transfers, with_cash, cash = map(int, said.split())
        percent = lambda n: f"{100 * n / gross:.2f}%"
        print(f"\n{path.stem}: {parties:,} parties, {count:,} debts")
        print(f"  cancelled: pairs {percent(pairs)}, loops {percent(cleared)}, with cash {percent(with_cash)} for {percent(cash)}; {transfers:,} transfers")
        trimmed = path.with_suffix(".trimmed")
        subprocess.run([*command(root, "laicai", path), "--trimmed", trimmed], check=True)
        for what, graph in (("whole graph", path), ("only what is on loops", trimmed)):
            if not cleared and graph is trimmed:
                continue  # nothing is on a loop
            times = {who: statistics.median(t) for who, t in compete(root, ["laicai", *rivals], graph)["times"].items()}
            best = min(rivals, key=times.get)
            print(f"  {what}: laicai {times['laicai'] / 1e6:.3f} ms, {best} {times[best] / 1e6:.3f} ms, {times[best] / times['laicai']:.2f} times as fast", flush=True)


if __name__ == "__main__":
    what, root = sys.argv[1], pathlib.Path(sys.argv[2]).resolve()
    root.mkdir(parents=True, exist_ok=True)
    {"fetch": fetch, "race": race, "report": report, "worth": worth, "chains": chains, "lent": lent, "real": real}[what](root)
