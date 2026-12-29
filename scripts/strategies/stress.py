#!/usr/bin/env python3
"""The two that passed, looked at again after the answer was known.

    stress.py DATA

Nothing here can turn a fail into a pass. It asks how much of a pass hangs on
the weekday, on a few coins, on costs and on one kind of coin. Funding and
price are parted, and the two books are read against each other.
"""
import os, sys, multiprocessing as mp, numpy as np, pandas as pd
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import rules as Z
FROM = "2023-01-01"; WEEK = "Monday Tuesday Wednesday Thursday Friday Saturday Sunday".split()

def look(n):
    n = n[FROM:]; return f"{n.mean() * 365:+9.1%} a year  Sharpe {n.mean() / n.std() * 365 ** .5:+.2f}  " + " ".join(f"{y}: {v:+.2f}" for y, v in n.groupby(n.index.year).sum().items()) + ("   LOST MORE THAN ALL OF IT IN A DAY" if n.min() <= -1 else "")
def run(a):
    k, name, day, share, top, fee, side, drop = a; ok = (RANK <= top) & ~C.columns.isin(drop); w = Z.legs(S[k], ok, share); w = w.clip(lower=0) if side > 0 else w.clip(upper=0) if side < 0 else w
    return k, name, Z.hold(Z.only(w, C.index.dayofweek == day), D["ret"], fee, -D["funding"])[0]

if __name__ == "__main__":
    d = Z.Data(sys.argv[1], "2026-12-24"); D = d.coins(); C = D["close"]; RANK = D["usd"].rolling(30, min_periods=20).median().where(D["age"] >= 60).rank(axis=1, ascending=False)
    S = {"02": C.pct_change(28, fill_method=None), "08": D["buy"].rolling(7).sum() / D["usd"].rolling(7).sum()}; todo = []; words = {}
    for k in S:
        w = Z.only(Z.legs(S[k], RANK <= 50), C.index.dayofweek == 6).ffill().shift(1); price, paid = (w * D["ret"])[FROM:].sum(), (-w * D["funding"])[FROM:].sum(); g = (price + paid).sort_values(); held = int((w[FROM:].fillna(0) != 0).any().sum())
        words[k] = f"{held} coins held; of what they added up to, {paid.sum() / g.sum():.0%} was funding; the five best coins were {g.tail(5).sum() / g.sum():.0%} of it: {', '.join(g.tail(5).index[::-1])}"; base = (.2, 50, .001, 0, [])
        todo += [(k, n, i, *base) for i, n in enumerate(WEEK)] + [(k, "30 basis points a side", 6, .2, 50, .003, 0, []), (k, "50 basis points a side", 6, .2, 50, .005, 0, []), (k, "only what it owned", 6, .2, 50, .001, 1, []), (k, "only what it was short", 6, .2, 50, .001, -1, []), (k, "of the 20 most traded coins", 6, .25, 20, .001, 0, []), (k, "of the 100 most traded", 6, .2, 100, .001, 0, []),
                 *[(k, f"without its {n} best and {n} worst coins", 6, .2, 50, .001, 0, list(g.index[:n]) + list(g.index[-n:])) for n in (5, 10)]]
    with mp.get_context("fork").Pool(3) as p: got = {(k, n): s for k, n, s in p.imap(run, todo)}
    for k in S:
        print(f"\nRule {k}. {words[k]}")
        for (j, n), s in got.items():
            if j == k: print(f"  {n:42} {look(s)}")
        print(f"  {'a seventh of it on each weekday':42} {look(sum(got[k, n] for n in WEEK) / 7)}")
    print(f"\nThe two together, day by day: correlation {got['02', 'Sunday'][FROM:].corr(got['08', 'Sunday'][FROM:]):.2f}"); print(f"Turnover of the 50th coin, median day of 2026: {D['usd']['2026-01-01':].where(RANK['2026-01-01':] == 50).max(axis=1).median() / 1e6:.0f} million dollars")
