#!/usr/bin/env python3
"""What everybody's taker trades made, and whether prices were fair.

    takers.py DIR DAY [DAY ...]

Each trade is seen from the taker's side, as a purchase of one of the two
shares at a price: what it was worth by the middle 30 s later and by how the
round ended, before the fee and after.
"""
import sys, os, numpy as np, pandas as pd
from concurrent.futures import ProcessPoolExecutor
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from rest import ROUND

def day(job):
    D, d = job; z = np.load(f"{D}/{d}.npz"); k = np.argsort(z["r"], kind="stable"); e, r, b, a = (z[n][k] for n in ("e", "r", "b", "a"))
    part = r // 600000; base = float(np.median(pd.Series(r - e).groupby(part).quantile(.001).loc[part].to_numpy()))
    v = np.argsort(e, kind="stable"); E = e[v]; M = (b[v].astype(float) + a[v]) / 2000; rounds = np.unique(E // ROUND); j = np.searchsorted(E, (rounds + 1) * ROUND) - 1
    sure = E[j] > (rounds + 1) * ROUND - 20000; end = pd.Series(np.where(sure & (M[j] > .9), 1.0, np.where(sure & (M[j] < .1), 0.0, np.nan)), rounds)
    t = z["te"]; p = z["tp"] / 1000.; n = z["tz"]; up = z["tup"]; buy = z["tbuy"]
    p = np.where(buy, p, 1 - p); bull = up == buy                       # a sale of one share is a purchase of the other
    i = np.searchsorted(E, t + 30000, "right") - 1; later = np.where(E[i] // ROUND == t // ROUND, M[i], np.nan); worth = end.reindex(t // ROUND).to_numpy()
    before = M[np.maximum(np.searchsorted(E, t - 1, "right") - 1, 0)]
    g = pd.DataFrame(dict(day=d, hour=t // 3600000, left=(t // ROUND + 1) * 300 - t / 1000, p=p, n=n, fee=.07 * p * (1 - p),
                          mid=np.where(bull, later, 1 - later) - p, end=np.where(bull, worth, 1 - worth) - p, edge=np.where(bull, before, 1 - before) - p))
    s = np.arange(E[0] // 1000 + 1, E[-1] // 1000) * 1000; i = np.searchsorted(E, s, "right") - 1; ok = E[i] // ROUND == s // ROUND
    fair = pd.DataFrame(dict(day=d, left=((s // ROUND + 1) * 300 - s / 1000)[ok], m=M[i][ok], up=end.reindex(s // ROUND).to_numpy()[ok]))
    return g, fair

if __name__ == "__main__":
    D, days = sys.argv[1], sys.argv[2:]
    with ProcessPoolExecutor(3) as ex: R = list(ex.map(day, [(D, d) for d in days]))
    g = pd.concat([x for x, _ in R]); f = pd.concat([x for _, x in R]).dropna()
    g["price"] = pd.cut(g.p, [0, .05, .1, .2, .35, .5, .65, .8, .9, .95, 1]); g["when"] = pd.cut(g.left, [0, 10, 30, 60, 120, 300]); g["size"] = pd.cut(g.n, [0, 5, 20, 100, 500, 1e9])
    def table(by):
        def one(x):
            w = x.n; o = dict(shares=w.sum(), fee=100 * (x.fee * w).sum() / w.sum())
            for c in ("mid", "end"):
                k = x[c].notna(); o[c] = 100 * (x[c] * w)[k].sum() / w[k].sum(); d = (x[c] * w)[k].groupby(x.day[k]).sum() - (x.fee * w)[k].groupby(x.day[k]).sum(); o[c + " net, days up"] = f"{(d > 0).sum()}/{len(d)}"
            return pd.Series(o)
        return g.groupby(by, observed=True).apply(one).round(2).to_string()
    print("Takers: cents a share before the fee, by the middle 30 s later and by the end; the fee; days on which they were ahead after it")
    for by in ("price", "when", "size", ["when", "price"]): print(table(by), "\n")
    f["price"] = pd.cut(f.m, np.r_[0, .02, .05, .1, .2, .3, .4, .5, .6, .7, .8, .9, .95, .98, 1]); f["when"] = pd.cut(f.left, [0, 10, 30, 60, 120, 300])
    print("Was the middle price fair? Each second of each round: the price, and how often UP won")
    print(f.groupby(["when", "price"], observed=True).agg(seconds=("up", "size"), price=("m", "mean"), won=("up", "mean")).assign(gap=lambda x: (x.won - x.price) * 100).round(3).to_string())
