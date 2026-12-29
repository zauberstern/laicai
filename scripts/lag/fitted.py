#!/usr/bin/env python3
"""The second rule: what a share is worth, fitted on October and November.

    fitted.py DIR fit          fits on 17 October to 8 November, writes fitted.json
    fitted.py DIR judge        runs what fitted.json says on December, once

Every half second it says where the middle of the quotes will be in thirty
seconds: from what Bitcoin has done since the round opened against how much
it usually moves in the time left, and from its last quarter second, second
and three. It buys the share for which that is more than the ask, the fee
and a margin; the margin is the one that made the most on the days it was
fitted on.
"""
import sys, os, glob, json, numpy as np
from concurrent.futures import ProcessPoolExecutor
from scipy.special import ndtr
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from judge import by_day, fee, pd

HERE = os.path.dirname(os.path.abspath(__file__)); MARGINS = (0, .005, .01, .02, .03, .05, .08)

def day(f):
    z = np.load(f); d = os.path.basename(f)[:10]; k = np.argsort(z["br"], kind="stable"); t, s = z["br"][k], ((z["bb"] + z["ba"]) / 2)[k]
    k = np.argsort(z["r"], kind="stable"); e, r, b, a, bs, as_ = (z[n][k] for n in ("e", "r", "b", "a", "bs", "as_")); o = np.argsort(e, kind="stable")   # as it arrived
    part = r // 600000; least = pd.Series(r - e).groupby(part).quantile(.001); base = float(np.median(least.loc[part].to_numpy()))
    V, E, B, A, S, T = e[o] + base, e[o], b[o] / 1000, a[o] / 1000, np.maximum(bs[o], 0), np.maximum(as_[o], 0)
    x = np.arange(max(t[0], r[0]) + 400000, min(t[-1], r[-1]) - 31000, 500); mk = x // 300000; left = (mk + 1) * 300 - x / 1000
    def btc(w): return s[np.maximum(np.searchsorted(t, w, "right") - 1, 0)]
    now = btc(x); grid = np.arange(t[0], t[-1], 1000); g = np.diff(np.log(btc(grid)), prepend=np.nan)
    vol = np.sqrt(pd.Series(g * g).rolling(300, min_periods=100).mean().to_numpy())[np.searchsorted(grid, x, "right") - 1]
    k = np.searchsorted(r, x, "right") - 1; bid, ask = b[k] / 1000, a[k] / 1000; m = (bid + ask) / 2
    sd = np.maximum(vol * np.sqrt(np.maximum(left - 40, 1)), 1e-7)       # the last minute is averaged
    fair = ndtr(np.log(now / btc(mk * 300000)) / sd); dens = np.exp(-np.square(np.log(now / btc(mk * 300000)) / sd) / 2) / sd
    X = np.c_[fair - m, *(dens * np.log(now / btc(x - w)) for w in (250, 1000, 3000)), m - .5]
    j = np.searchsorted(V, x + 30000, "right") - 1; later = (B[j] + A[j]) / 2
    ends = {}
    for q in np.unique(mk):
        i = np.searchsorted(E, (q + 1) * 300000) - 1; c = (B[i] + A[i]) / 2
        ends[q] = (1. if c > .9 else 0. if c < .1 else np.nan) if E[i] > (q + 1) * 300000 - 20000 else np.nan
    ok = (left >= 60) & (e[k] // 300000 == mk) & (E[j] // 300000 == mk) & (x - r[k] < 2000) & (m > .05) & (m < .95) & np.isfinite(X).all(1)
    out = dict(X=X, t=x, m=m, bid=bid, ask=ask, later=later, up=np.array([ends[q] for q in mk]))
    for dl in (110, 160):
        i = np.searchsorted(V, x + dl, "right") - 1; same = E[i] // 300000 == mk
        out |= {f"b{dl}": np.where(same, B[i], 0), f"a{dl}": np.where(same, A[i], 1), f"s{dl}": S[i], f"t{dl}": T[i]}
    return {n: v[ok] for n, v in out.items()} | {"day": np.full(ok.sum(), d)}

def orders(d, beta, margin, shift=0):
    """What is sent: at most one order in five seconds, by what was known."""
    say = d["m"] + d["X"] @ beta; up = say - d["ask"] - fee(d["ask"]); dn = d["bid"] - say - fee(d["bid"])
    want = np.flatnonzero((np.maximum(up, dn) > margin) & (d["ask"] >= .1) & (d["bid"] <= .9)); keep = []; last = 0
    for i in want:
        if d["t"][i] - last >= 5000: keep.append(i); last = d["t"][i]
    keep = np.array(keep, int); return keep, np.where(up[keep] > dn[keep], 1, -1)

def result(d, i, sg, dl):
    seen = np.where(sg > 0, d["ask"][i], 1 - d["bid"][i]); p = np.where(sg > 0, d[f"a{dl}"][i], 1 - d[f"b{dl}"][i]); n = np.minimum(np.where(sg > 0, d[f"t{dl}"][i], d[f"s{dl}"][i]), 100)
    hit = (p > 0) & (p <= seen + 1e-9) & (n > 0); worth = lambda w: np.where(sg > 0, w[i], 1 - w[i])
    return [np.where(hit, worth(w) - p - fee(p), 0) * 100 for w in (d["later"], d["up"])] + [hit, n]

def load(D, days):
    F = [f for f in sorted(glob.glob(f"{D}/2026-*.npz")) if days(os.path.basename(f)[:10])]
    with ProcessPoolExecutor(int(os.environ.get("WORKERS", 3))) as ex: return list(ex.map(day, F))

def report(name, R, beta, margin, dl):
    got = [(d["day"][0], *result(d, *orders(d, beta, margin), dl)) for d in R]; days = np.concatenate([np.full(len(g[1]), g[0]) for g in got]); out = {}
    for k, what in ((1, "M1"), (2, "M2")):
        c = np.concatenate([g[k] for g in got]); ok = np.isfinite(c)
        if not ok.any(): print(name, what, "nothing sent"); continue
        out[what] = s = by_day(c[ok], days[ok])
        print(f"{name} {what}: {s['n']} orders on {s['days']} days, filled {np.concatenate([g[3] for g in got]).mean():.2f}, {s['mean']:.2f} cents an order [{s['lo']:.2f}, {s['hi']:.2f}], one-sided 95% {s['lo95']:.2f}, p {s['p']:.4f}, days up {s['up']}")
    return out

if __name__ == "__main__":
    D, what = sys.argv[1:3]; J = f"{HERE}/fitted.json"
    if what == "fit":
        R = load(D, lambda d: d < "2026-12"); X = np.concatenate([d["X"] for d in R]); y = np.concatenate([d["later"] - d["m"] for d in R])
        beta = np.linalg.lstsq(X, y, rcond=None)[0]; best = None
        for g in MARGINS:
            s = report(f"margin {g}", R, beta, g, 160).get("M1")
            if s and (best is None or s["mean"] * s["n"] > best[0]): best = (s["mean"] * s["n"], g)
        json.dump(dict(beta=[round(float(v), 6) for v in beta], margin=best[1]), open(J, "w")); print(open(J).read())
    else:
        w = json.load(open(J)); beta = np.array(w["beta"]); R = load(D, lambda d: d >= "2026-12")
        cut = lambda d, lo, hi: {k: v[(d["t"] >= lo) & (d["t"] < hi)] for k, v in d.items()}
        for name, lo, hi, dl in (("10-13 Dec", 0, 1797206400000, 160), ("B", 1797206400000, 1797606000000, 160), ("C", 1797609600000, 1 << 60, 110)):
            Q = [q for q in (cut(d, lo, hi) for d in R) if len(q["t"])]
            s = report(name, Q, beta, w["margin"], dl)
            if len(s) == 2: print(name, "PASSED" if s["M1"]["p"] < .01 and s["M1"]["mean"] > 0 and s["M2"]["lo95"] > 0 else "NOT SHOWN")
