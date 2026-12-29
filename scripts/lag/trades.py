#!/usr/bin/env python3
"""Did anybody really buy at the old price? Other people's trades, by how
long after the move they came.

    trades.py DIR          after judge.py DIR
"""
import sys, os, numpy as np
from concurrent.futures import ProcessPoolExecutor
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from judge import able, by_day, fee, pd, period

STEPS = [0, 50, 100, 150, 250, 350, 500, 1000, 2000]

def one(job):
    D, day, base, moves = job; z = np.load(f"{D}/{day}.npz")
    o = np.argsort(z["te"], kind="stable"); T, P, N, BUY, UP = z["te"][o] + base, z["tp"][o] / 1000, z["tz"][o], z["tbuy"][o], z["tup"][o]
    o = np.argsort(z["e"], kind="stable"); V, M = z["e"][o] + base, (z["b"][o] + z["a"][o]) / 2000; out = []
    for q in moves.itertuples():
        i, j = np.searchsorted(T, [q.t, q.t + 2000]); w = slice(i, j)
        takes = (UP[w] == BUY[w]) == (q.sg > 0)                          # bought the favoured share, or sold the other
        p = np.where(UP[w] == (q.sg > 0), P[w], 1 - P[w]); m = M[max(np.searchsorted(V, q.t + 30000, "right") - 1, 0)]; m = m if q.sg > 0 else 1 - m
        old = takes & (p <= q.seen + 1e-9); late = T[w] - q.t
        for lo, hi in zip(STEPS, STEPS[1:]):
            k = old & (late >= lo) & (late < hi); out.append((q.t, lo, k.any(), N[w][k].sum(), ((m - p - fee(p)) * N[w])[k].sum()))
    return out

if __name__ == "__main__":
    D = sys.argv[1]; d = pd.read_csv(f"{D}/moves.csv"); d = able(d[d.kind == "real"]); base = pd.read_csv(f"{D}/clocks.csv").set_index("day").venue_ms
    with ProcessPoolExecutor(int(os.environ.get("WORKERS", 3))) as ex: R = [r for x in ex.map(one, [(D, k, base[k], g) for k, g in d.groupby("day")]) for r in x]
    R = pd.DataFrame(R, columns=["t", "from_ms", "any", "shares", "usd"]); R["period"] = period(R.t.to_numpy()); R = R[R.period != ""]
    print("Trades of others at the old price or better, for each move: how often, shares, and dollars after the fee by the quotes 30 s after the move")
    print(R.groupby(["period", "from_ms"])[["any", "shares", "usd"]].mean().round(3).to_string())
    w = R[(R.from_ms >= 150) & (R.from_ms < 1000)].groupby(["period", "t"]).usd.sum().reset_index()
    for p, g in w.groupby("period"):
        s = by_day(g.usd.to_numpy(), g.t.to_numpy() // 86400000); print(f"{p}, 150 to 1000 ms: {s['mean']:.2f} dollars a move [{s['lo']:.2f}, {s['hi']:.2f}], p {s['p']:.4f}, days up {s['up']} of {s['days']}")
