#!/usr/bin/env python3
"""The test PROTOCOL.md describes, on the days top.py wrote.

    judge.py DIR            writes DIR/moves.csv and prints the verdict

One row per move of the signal and one per copy of it shifted by a minute.
"""
import sys, glob, os, numpy as np, pandas as pd
from concurrent.futures import ProcessPoolExecutor
from numba import njit

DELAYS = (0, 10, 60, 90, 110, 140, 160, 260, 347, 500, 1000)
NEX, HUNDRED, HUNDRED_ON = 1797206400000, 1797606000000, 1797609600000   # 14 Dec 00:00; 18 Dec 15:00 and 16:00 UTC

@njit(cache=True)
def jumps(t, m, bp, window, rest):
    out = []; j = 0; last = -10**15
    for i in range(len(t)):
        while t[j] < t[i] - window: j += 1
        # the price as it was `window` ago: the last one not after it
        k = j if (j == 0 or t[j] == t[i] - window) else j - 1
        r = m[i] / m[k] - 1
        if abs(r) >= bp * 1e-4 and t[i] - last >= rest and t[i] - t[k] < window + 5000:
            out.append((i, r)); last = t[i]
    return out

def fee(p): return 0.07 * p * (1 - p)

def day(f):
    z = np.load(f); d = os.path.basename(f)[:10]
    k = np.argsort(z["br"], kind="stable"); t, mid = z["br"][k], ((z["bb"] + z["ba"]) / 2)[k]
    k = np.argsort(z["r"], kind="stable"); e, r, b, a, bs, as_ = (z[n][k] for n in ("e", "r", "b", "a", "bs", "as_"))   # as it arrived
    o = np.argsort(e, kind="stable"); E = e[o]; M2 = b[o].astype(int) + a[o]   # by the venue's clock, for how rounds ended
    # the venue's clock in the machine's: the fastest message of each ten minutes
    lag = pd.Series(r - e).groupby(r // 600000).transform(lambda x: np.percentile(x, 0.1)).to_numpy()
    base = float(np.median(lag))
    # when each quote stood at the venue, on the machine's clock: never after it was heard, never in the next round
    was = np.minimum(np.minimum(np.ceil(e + base), r), (e // 300000 + 1) * 300000 - 1).astype(np.int64)
    o = np.argsort(was, kind="stable"); V = was[o]; EB, EA, ES, ET, EM = b[o], a[o], bs[o], as_[o], e[o] // 300000
    def at(T, x):
        k = np.searchsorted(T, x, "right") - 1
        return k if k >= 0 else None
    ends = {}
    rows = []
    for i, rel in jumps(t, mid, 5.0, 1000, 5000):
        for kind, shift in (("real", 0), ("later", 60000), ("earlier", -60000)):
            x = int(t[i]) + shift; sg = 1 if rel > 0 else -1; mk = x // 300000; left = (mk + 1) * 300 - x / 1000
            k = at(r, x)
            if k is None or e[k] // 300000 != mk: continue
            q = dict(day=d, kind=kind, t=x, sg=sg, rel=abs(rel) * 1e4, left=left, age=x - r[k], bid=b[k] / 1000, ask=a[k] / 1000, shown=max(as_[k] if sg > 0 else bs[k], 0))
            seen = q["ask"] if sg > 0 else round(1 - q["bid"], 3)
            q["seen"] = seen; q["spread"] = q["ask"] - q["bid"]
            for dl in DELAYS:
                j = at(V, x + dl)
                if j is None or EM[j] != mk: q[f"p{dl}"] = np.nan; q[f"n{dl}"] = 0; continue
                p = EA[j] / 1000 if sg > 0 else 1 - EB[j] / 1000; n = ET[j] if sg > 0 else ES[j]
                q[f"p{dl}"] = p; q[f"n{dl}"] = max(n, 0)
            for h in (5000, 30000):
                j = at(V, x + h)
                ok = j is not None and EM[j] == mk
                q[f"m{h}"] = (EB[j] + EA[j]) / 2000 if ok else np.nan
                q[f"x{h}"] = (EB[j] / 1000 if sg > 0 else 1 - EA[j] / 1000) if ok else np.nan
            if mk not in ends:
                j = np.searchsorted(E, (mk + 1) * 300000) - 1
                m = M2[j] / 2000 if E[j] // 300000 == mk and E[j] > (mk + 1) * 300000 - 20000 else np.nan
                ends[mk] = 1.0 if m > .9 else 0.0 if m < .1 else np.nan
            q["up"] = ends[mk]
            # the quote's own answer: the first tick its favoured side's price moves
            j0 = at(V, x); lo, hi = j0 + 1, np.searchsorted(V, x + 2000)
            w = np.flatnonzero((EB[lo:hi].astype(int) - int(EB[j0])) * sg >= 10) if hi > lo else []
            q["answer"] = V[lo + w[0]] - x if len(w) else np.nan
            rows.append(q)
    return rows, dict(day=d, venue_ms=base, binance_ms=float(np.percentile(z["btr"] - z["bte"], 1)))

def period(t): return np.where(t < NEX, "A", np.where(t < HUNDRED, "B", np.where(t >= HUNDRED_ON, "C", "")))

def by_day(v, days, draws=10000, seed=1):
    """Mean per order with days as the unit: point, bounds, sign-flip p."""
    u, k = np.unique(days, return_inverse=True); s = np.bincount(k, v); n = np.bincount(k); g = np.random.default_rng(seed)
    W = g.multinomial(len(u), np.ones(len(u)) / len(u), draws); boot = (W @ s) / np.maximum(W @ n, 1)
    m = s.sum() / n.sum(); c = s                       # flip the sign of whole days
    F = g.integers(0, 2, (draws, len(u))) * 2 - 1; p = (1 + ((F @ c) >= c.sum() - 1e-9 * (1 + np.abs(c).sum())).sum()) / (draws + 1)
    return dict(days=len(u), n=len(v), mean=m, lo=np.quantile(boot, .025), hi=np.quantile(boot, .975), lo95=np.quantile(boot, .05), p=p, up=int((s > 0).sum()))

def money(d, delay, out="m30000", most=100, limit=True):
    """Cents an order and dollars an order, zero when nothing was there."""
    p, seen = d[f"p{delay}"].to_numpy(), d.seen.to_numpy(); n = np.minimum(np.minimum(d[f"n{delay}"].to_numpy(), d.shown.to_numpy()), most)
    paid = d.up if out == "up" else d[out]; paid = np.where(d.sg > 0, paid, 1 - paid)
    hit = np.isfinite(p) & (p < 1) & (p > 0) & (n > 0) & ((p <= seen + 1e-9) | (not limit))
    g = np.where(hit, paid - p - fee(np.where(hit, p, .5)), 0.0); ok = np.isfinite(g)
    return g[ok] * 100, np.where(hit, g * n, 0)[ok], ok, hit

def able(d): return d[(d.left >= 60) & (d.seen >= .1) & (d.seen <= .9) & (d.age <= 5000) & (d.shown > 0)]

if __name__ == "__main__":
    D = sys.argv[1]; F = sorted(glob.glob(f"{D}/2026-*.npz"))
    if not os.path.exists(f"{D}/moves.csv"):
        with ProcessPoolExecutor(int(os.environ.get("WORKERS", 4))) as ex: R = list(ex.map(day, F))
        pd.DataFrame([q for r, _ in R for q in r]).to_csv(f"{D}/moves.csv", index=False); pd.DataFrame([c for _, c in R]).to_csv(f"{D}/clocks.csv", index=False)
    d = pd.read_csv(f"{D}/moves.csv"); d["period"] = period(d.t.to_numpy()); print(pd.read_csv(f"{D}/clocks.csv").describe().loc[["min", "50%", "max"]].to_string())
    print("\nThe lag, ms after the move reached the machine")
    for (p, k), g in d[(d.period != "") & (d.age < 2000)].groupby(["period", "kind"]):
        print(p, k, len(g), "answered in 2 s %.2f" % g.answer.notna().mean(), "median %.0f, quarters %.0f %.0f" % tuple(g.answer.quantile([.5, .25, .75])))
    res = []; P = [p for p in "ABC" if (d.period == p).any()]
    for out in ("m30000", "up", "m5000"):
        for p in P:
            for kind in ("real", "later"):
                g = able(d[(d.period == p) & (d.kind == kind)]); print(f"\n{out} {p} {kind}")
                for dl in DELAYS:
                    c, usd, ok, hit = money(g, dl, out); s = by_day(c, g.day[ok])
                    print("  %4d ms  n %5d days %2d  filled %.2f  cents an order %6.2f [%5.2f, %5.2f]  one-sided 95%% %5.2f  p %.4f  days up %d  dollars an order %.2f" % (dl, s["n"], s["days"], hit[ok].mean(), s["mean"], s["lo"], s["hi"], s["lo95"], s["p"], s["up"], usd.mean()))
                    if dl == (110 if p == "C" else 160): res.append((out, p, kind, s))
    r = {(a, b, c): s for a, b, c, s in res}; ps = sorted((r["m30000", p, "real"]["p"], p) for p in P); holm = {}; top = 0
    for i, (v, p) in enumerate(ps): top = max(top, min(1, v * (len(P) - i))); holm[p] = top
    print("\nVerdict")
    for p in P:
        a, b, c = r["m30000", p, "real"], r["up", p, "real"], r["m30000", p, "later"]
        one, two, three = holm[p] < .01 and a["mean"] > 0, b["lo95"] > 0, c["lo95"] <= 0
        print(p, "M1 %.2f, p after Holm %.4f: %s;  M2 %.2f, bound %.2f: %s;  control clean: %s  ->" % (a["mean"], holm[p], one, b["mean"], b["lo95"], two, three), "CAPTURED" if one and two and three else "NOT SHOWN" if one else "NO")
