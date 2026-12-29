#!/usr/bin/env python3
"""Checks of the tools themselves, on the design years only.

    check.py DATA

No rule may know the future: with the record cut off a year earlier, every day
before the cut must come out the same. And the arithmetic against sums done by hand.
"""
import os, sys, multiprocessing as mp, numpy as np, pandas as pd
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import rules as Z

def by_hand():
    i = pd.date_range("2020-01-01", periods=5); R = pd.DataFrame(dict(a=[0, .10, -.10, .5, 0], b=[0, .0, .20, .0, np.nan]), i)
    W = pd.DataFrame(dict(a=[1., np.nan, 0, np.nan, np.nan], b=[-1., np.nan, 1, np.nan, np.nan]), i); n, c = Z.hold(W, R, .01)
    # bought 1 a and sold 1 b: 0.02. a made .10. Then a is 1.1/1.1 = 1 and b -1/1.1: -.10 - .2/1.1
    b2 = -1 / 1.1 * 1.2 / (1 - .1 - .2 / 1.1); a2 = .9 / (1 - .1 - .2 / 1.1); want = [-.02, .10, -.1 - .2 / 1.1 - .01 * (a2 + 1 - b2), 0., -.01]
    assert np.allclose(n, want), (n.tolist(), want); assert abs(c.sum() - (.02 + .01 * (a2 + 1 - b2) + .01)) < 1e-12

def one(a): n, end = a; return n, end, Z.RULES[n](DATA[end])[0]

if __name__ == "__main__":
    by_hand(); ends = ("2021-10-18", "2022-12-31"); DATA = {e: Z.Data(sys.argv[1], e) for e in ends}
    for d in DATA.values(): d.load()
    got = {}
    with mp.get_context("fork").Pool(3) as p:
        for n, e, s in p.imap_unordered(one, [(n, e) for n in Z.RULES for e in ends if n[:2] not in ("23", "24")]): got[n, e] = s
    bad = 0
    for n in Z.RULES:
        if (n, ends[0]) not in got: continue
        a, b = got[n, ends[0]], got[n, ends[1]]; i = a.index.intersection(b.index); i = i[i <= pd.Timestamp(ends[0]) - pd.Timedelta(days=5)]; off = (a[i] - b[i]).abs(); off = off[off > 1e-9]; bad += len(off) > 0
        print(f"{n:42} {len(i)} days, {len(off)} differ" + (f", first {off.index[0].date()}, most {off.max():.5f}" if len(off) else ""))
    print("the future is not used" if not bad else f"{bad} rules change"); sys.exit(bad > 0)
