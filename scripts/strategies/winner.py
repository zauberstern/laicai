#!/usr/bin/env python3
"""Rule 08 by itself: against luck, against leverage, against a second sum, against damage.

    winner.py DATA LAICAI WORKDIR OUT [luck|leverage|sums|damage ...]      after weekdays.py, whose tapes it reads

PROTOCOL.md, point 9, says what is asked. Writes OUT/winner-*.json and .csv.
"""
import json, os, random, subprocess, sys, time, multiprocessing as mp, numpy as np, pandas as pd
from decimal import Decimal as Dec, getcontext
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
WEEK = "Monday Tuesday Wednesday Thursday Friday Saturday Sunday".split(); LEVELS = (1, 1.5, 2, 2.5, 3, 4, 5); LOTS = 1000

def read(path):
    """A tape as a list of days: the date, the line of every contract, and what is wanted (None: leave alone)."""
    days = []
    for l in open(path).read().splitlines()[1:]:
        if l[0] == "d": days.append([int(l[4:]), {}, None])
        elif l[0] == "p": days[-1][1][int(l[2:l.index(",", 2)])] = l
        elif l[0] == "f": days[-1][2] = {}
        else: _, j, w = l.split(","); days[-1][2][int(j)] = int(w)
    return days

def write(path, days, wants, times=1, funding=True):
    """The same days with other wants, and only the contracts that are held or wanted."""
    held = set(); out = ["laicai replay tape 1"]
    for (date, p, _), w in zip(days, wants):
        out.append(f"day,{date}"); now = held | set(w or ())
        for j in sorted(now & p.keys()):
            if funding: out.append(p[j])
            else: c = p[j].split(",")[4]; out.append(f"p,{j},{c},{c},{c},0")
        if w is not None: out.append("flat"); out += [f"w,{j},{round(v * times)}" for j, v in w.items()]; held = set(w)
        held &= p.keys()
    open(path, "w").write("\n".join(out) + "\n")

def replay(path, *more):
    r = subprocess.run([EXE, "replay", "--tape", path, "--purse", "10000", "--json", *more], capture_output=True, text=True, check=True); d = [json.loads(l) for l in r.stdout.splitlines()]; return d[:-1], d[-1]

def score(days, end):
    n = np.array([d["after"] / d["before"] - 1 for d in days if d["before"]]); return end["ended"] / end["began"], n.mean() / n.std() * 365 ** .5, end["ruined"], 1 - min(x / m for x, m in zip([d["after"] for d in days], np.maximum.accumulate([d["after"] for d in days])))

# ------------------------------------------------------------------------- luck

def lot(a):
    day, seed = a; days, pool = DAYS[day], POOL[day]; r = random.Random(1000 * day + seed); wants = []
    for (_, p, w), names in zip(days, pool):
        if w is None: wants.append(None); continue
        k = max(round(len(names) * .2), 5); x = r.sample(names, 2 * k); wants.append({j: (1 if i < k else -1) * round(1e6 / k) for i, j in enumerate(x) if j in p})
    path = f"{WORK}/lot-{day}-{seed}.tape"; write(path, days, wants); s = score(*replay(path, "--fee", "0")); os.remove(path); return (day, seed, *s)

def luck(folder):
    global POOL
    import rules as Z
    c = Z.Data(folder, "2026-12-24").coins(); ok = c["usd"].rolling(30, min_periods=20).median().where(c["age"] >= 60).rank(axis=1, ascending=False) <= 50; POOL = []
    for day, days in enumerate(DAYS):
        at = lambda d: pd.Timestamp(str(d)) - pd.Timedelta(days=(pd.Timestamp(str(d)).dayofweek - day) % 7); POOL.append([None if w is None else [int(j) for j in np.flatnonzero(ok.loc[at(d)])] for d, _, w in days])
    t = time.time()
    with mp.get_context("fork").Pool(4) as p: got = p.map(lot, [(d, s) for d in range(7) for s in range(LOTS)], chunksize=20)
    took = time.time() - t; T = pd.DataFrame(got, columns="weekday seed times sharpe ruined fall".split()); T.to_csv(f"{OUT}/winner-luck.csv", index=False, float_format="%.8g"); rows = []
    for d in range(7):
        x = T[T.weekday == d]; m, s, _, f = score(*replay(BASE[d])); rows.append(dict(weekday=WEEK[d], times=m, sharpe=s, fall=f, as_rich=int((x.times >= m).sum()), as_good=int((x.sharpe >= s).sum()), lots=len(x), middle=x.times.median(), best=x.times.max(), lost=int((x.times < 1).sum()), ruined=int(x.ruined.notna().sum()))); print(rows[-1], flush=True)
    json.dump(dict(seconds=round(took, 1), rows=rows), open(f"{OUT}/winner-luck.json", "w"), indent=1)

# --------------------------------------------------------------------- leverage

def level(a):
    day, x, who = a; days = DAYS[day]; wants = [w for *_, w in days]; path = f"{WORK}/level-{day}-{x}-{who}.tape"; end = least = said = owed = None
    if who.startswith("laicai"):
        write(path, days, wants, x, who == "laicai"); d, e = replay(path); end, least, said = e["ended"] / 1e10, min(v["after"] for v in d) / 1e10, e["ruined"]; owed = int(e["unpaid"]) / 1e10; os.remove(path)
    else:
        import others as R
        i = pd.to_datetime([str(d) for d, *_ in days]); names = sorted({j for w in wants if w for j in w}); C = pd.DataFrame([[int(p[j].split(",")[4]) / 1e9 if j in p else np.nan for j in names] for _, p, _ in days], i, names); W = pd.DataFrame([[np.nan] * len(names) if w is None else [w.get(j, 0) * x / 1e6 for j in names] for w in wants], i, names)
        _, end, least, _, _ = getattr(R, who)(W, C); end, least = end / 1e4, least / 1e4
    return dict(weekday=WEEK[day], level=x, program=who.strip("_"), ended=end, least=least, ruined=said, **({} if owed is None else dict(unpaid=owed)))

def leverage():
    todo = [(d, x, w) for d in range(7) for x in LEVELS for w in ("laicai", "laicai, no funding", "vectorbt")] + [(6, x, w) for x in LEVELS for w in ("bt_", "backtrader")]
    with mp.get_context("spawn").Pool(4, begin, (sys.argv,)) as p: got = p.map(level, todo, chunksize=1)
    for r in got: print(r, flush=True)
    json.dump(got, open(f"{OUT}/winner-leverage.json", "w"), indent=0)

# ------------------------------------------------------------------------- sums

def second(days, fee=Dec("0.001"), purse=Dec(10000)):
    """The account once more, with nothing of laicai's: units and cash in decimals."""
    has, units, last, out, parts = purse, {}, {}, [], [Dec(0)] * 3
    for _, p, w in days:
        q = {j: [Dec(v) for v in l.split(",")[2:]] for j, l in p.items() if j in units or (w and j in w)}; cost = Dec(0)
        for j in list(units):
            if j not in q: cost += abs(units[j] * last[j]) * fee; del units[j]; continue
            was = units[j] * last[j]; made = units[j] * q[j][2] / 10 ** 9 - was; paid = -was * q[j][3] / 10 ** 9; has += made + paid; parts[0] += made; parts[1] += paid; last[j] = q[j][2] / 10 ** 9
        has -= cost; parts[2] -= cost
        if w is not None:
            goal = {j: has * v / 10 ** 6 / (q[j][2] / 10 ** 9) for j, v in w.items()}; c = sum(abs(goal.get(j, 0) - units.get(j, 0)) * (q[j][2] / 10 ** 9) for j in goal.keys() | units.keys()) * fee
            units = goal; last = {j: q[j][2] / 10 ** 9 for j in goal}; has -= c; parts[2] -= c
        out.append(has)
    return out, parts

def whole(days, fee=1000, purse=10 ** 10):
    """And in whole numbers, rounded as laicai says it rounds: coins to the millionth towards nothing, worth to a millionth of a dollar downwards, funding and fees upwards."""
    has, held, out = purse, {}, []; cut = lambda a, b: abs(a) // b * (1 if a >= 0 else -1); worth = lambda u, p: u * p // 10 ** 9; up = lambda v: -(-v * fee // 10 ** 6)
    for _, p, w in days:
        q = {j: [int(v) for v in l.split(",")[2:]] for j, l in p.items() if j in held or (w and j in w)}; ended = 0; made = 0
        for j, (u, last) in list(held.items()):
            was = worth(u, last)
            if j not in q: ended += abs(was); del held[j]; continue
            made += worth(u, q[j][2]) - was + -(was * q[j][3] // 10 ** 9); held[j] = (u, q[j][2])
        has += made - up(ended)
        if w is not None:
            goal = {j: cut(has * v * 1000, q[j][2]) for j, v in w.items()}; has -= sum(up(abs(worth(goal.get(j, 0) - held.get(j, (0,))[0], q[j][2]))) for j in goal.keys() | held.keys()); held = {j: (u, q[j][2]) for j, u in goal.items() if u}
        out.append(has)
    return out

def sums():
    getcontext().prec = 50; rows = []
    for d in range(7):
        mine, parts = second(DAYS[d]); days, e = replay(BASE[d]); gap = max(abs(a - Dec(b["after"]) / 10 ** 6) for a, b in zip(mine, days)); end, began = e["ended"], e["began"]; fund, fees = int(e["funding"]), int(e["fees"])
        rows.append(dict(weekday=WEEK[d], began=began, prices=end - began - fund + fees, funding=fund, fees=fees, ended=end, days=len(days), gap_dollars=float(gap), days_off_in_whole_numbers=sum(a != b["after"] for a, b in zip(whole(DAYS[d]), days)), second=[float(v) for v in parts])); print(rows[-1], flush=True)
    json.dump(rows, open(f"{OUT}/winner-sums.json", "w"), indent=1)

# ----------------------------------------------------------------------- damage

def damage():
    path = f"{WORK}/winner.journal"; bad = f"{WORK}/bent.journal"; [os.path.exists(p) and os.remove(p) for p in (path, bad)]; replay(BASE[6], "--journal", path); ask = lambda p: subprocess.run([EXE, "check-journal", p], capture_output=True, text=True)
    fine = ask(path); assert fine.returncode == 0; whole = open(path, "rb").read(); used = len(whole.rstrip(b"\0")); r = random.Random(8); n = 300; seen = refused = 0
    for _ in range(n):
        b = bytearray(whole); b[r.randrange(used)] ^= 1 << r.randrange(8); open(bad, "wb").write(b); a = ask(bad); refused += a.returncode != 0; seen += a.returncode != 0 or a.stdout.replace(bad, path) != fine.stdout
    got = dict(bytes=used, bent=n, refused=refused, noticed=seen, check=fine.stdout.replace(WORK + "/", "").splitlines()); print(got); json.dump(got, open(f"{OUT}/winner-damage.json", "w"), indent=1)

def begin(argv):
    global EXE, WORK, OUT, BASE, DAYS
    EXE, WORK, OUT = argv[2:5]; BASE = [f"{WORK}/08-{d}.tape" for d in range(7)]; DAYS = [read(p) for p in BASE]

if __name__ == "__main__":
    begin(sys.argv)
    for what in sys.argv[5:] or ("luck", "leverage", "sums", "damage"): print(f"\n{what}", flush=True); dict(luck=lambda: luck(sys.argv[1]), leverage=leverage, sums=sums, damage=damage)[what]()
