#!/usr/bin/env python3
"""Buying the favourite: one taker order a round, at the ask the machine saw.

    late.py DIR DAY [DAY ...]

A rule: from `first` to `last` seconds before the end of a round, the first
second at which the dearer share's ask is from `lo` to `hi`, buy what is
shown there, at most 20 shares, matched 110 ms later if the price is still
there. Held to the end. A round whose end is unsure is valued at its last
middle price.
"""
import sys, os, json, numpy as np, pandas as pd
from concurrent.futures import ProcessPoolExecutor
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from rest import ROUND, SIZE, blocks

HOLD = 110

def day(job):
    D, d, rules = job; z = np.load(f"{D}/{d}.npz"); k = np.argsort(z["r"], kind="stable"); e, r, b, a, bs, as_ = (z[n][k] for n in ("e", "r", "b", "a", "bs", "as_"))
    part = r // 600000; base = float(np.median(pd.Series(r - e).groupby(part).quantile(.001).loc[part].to_numpy()))
    was = np.minimum(np.minimum(np.ceil(e + base), r), (e // ROUND + 1) * ROUND - 1).astype(np.int64); v = np.argsort(was, kind="stable"); V = was[v]
    eo = np.argsort(e, kind="stable"); E = e[eo]; M = (b[eo].astype(float) + a[eo]) / 2000; rounds = np.unique(E // ROUND); j = np.searchsorted(E, (rounds + 1) * ROUND) - 1
    sure = E[j] > (rounds + 1) * ROUND - 20000; end = pd.Series(np.where(sure & (M[j] > .9), 1.0, np.where(sure & (M[j] < .1), 0.0, M[j])), rounds); known = pd.Series(sure & ((M[j] > .9) | (M[j] < .1)), rounds)
    s = np.arange(r[0] // 1000 + 1, r[-1] // 1000) * 1000; i = np.searchsorted(r, s, "right") - 1; ok = (e[i] // ROUND == s // ROUND) & (s - r[i] <= 5000)
    s, i = s[ok], i[ok]; left = (s // ROUND + 1) * 300 - s // 1000; up = b[i].astype(int) + a[i] >= 1000                       # which share is the dearer one
    ask = np.where(up, a[i], 1000 - b[i]) / 1000; shown = np.maximum(np.where(up, as_[i], bs[i]), 0)
    m = np.searchsorted(V, s + HOLD, "right") - 1; then = np.where(up, a[v][m], 1000 - b[v][m]) / 1000; there = np.maximum(np.where(up, as_[v][m], bs[v][m]), 0); same = V[m] // ROUND == s // ROUND
    g = pd.DataFrame(dict(t=s, round=s // ROUND, left=left, up=up, ask=ask, shown=shown, then=then, there=there, same=same)); out = []
    for name, u in rules.items():
        x = g[(g.left <= u["first"]) & (g.left >= u["last"]) & (g.ask >= u["lo"]) & (g.ask <= u["hi"]) & (g.shown > 0)].groupby("round").head(u.get("times", 1))
        n = np.where(x.same & (x.then <= x.ask + 1e-9), np.minimum(np.minimum(x.shown, x.there), SIZE), 0); w = end.reindex(x["round"]).to_numpy(); w = np.where(x.up, w, 1 - w)
        out.append(pd.DataFrame(dict(rule=name, day=d, hour=x.t // 3600000, round=x["round"], shares=n, paid=x.then, usd=n * (w - x.then - .07 * x.then * (1 - x.then)), lost=(w < .5) & (n > 0), unsure=~known.reindex(x["round"]).to_numpy() & (n > 0))))
    return pd.concat(out)

def report(R, days):
    for name, g in R.groupby("rule", sort=False):
        by = g.groupby("day").usd.sum().reindex(days, fill_value=0); lo, hi = blocks(g.groupby("hour").usd.sum()); f = g[g.shares > 0]
        print(f"{name:<26} orders {len(g):5d} filled {len(f):5d} lost {int(f.lost.sum()):4d} unsure {int(f.unsure.sum()):3d}  paid {f.paid.mean():.3f}  ${by.sum():8.2f}  {100 * g.usd.sum() / max(g.shares.sum(), 1):5.2f} c/share  days up {(by > 0).sum()}/{len(days)}  worst day {by.min():7.2f}  99% by hours [{lo:8.2f}, {hi:8.2f}]", flush=True)

def run(D, days, rules):
    with ProcessPoolExecutor(int(os.environ.get("WORKERS", 3))) as ex: return pd.concat(list(ex.map(day, [(D, d, rules) for d in days])))

if __name__ == "__main__":
    D, days = sys.argv[1], sys.argv[2:]; rules = json.load(open(os.environ.get("RULES", os.path.join(os.path.dirname(os.path.abspath(__file__)), "exploring-late.json"))))
    R = run(D, days, rules); R.to_csv(os.environ.get("OUT", "/dev/null"), index=False); report(R, days)
