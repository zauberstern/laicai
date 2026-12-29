#!/usr/bin/env python3
"""Resting orders in a recorded day, filled as PROTOCOL.md says.

    rest.py DIR DAY [DAY ...]      prints a line for each rule in RULES

A rule: join (0 at the best price, 1 a tick inside where there is room),
lean (ticks to step back on the side that adds to what is held), k and W
(withdraw when Binance moved k basis points in W ms against the order),
calm (ms to stay away after that), cap (shares held at most), stop (s before
the end of a round to be out), lo and hi (middle prices quoted between), ahead (how much of what is
shown at its price an order joins behind; 1 is the protocol's, less is kinder than the truth can be shown to be), cheap (if set, only
sell the share that costs at most this: offer it, or bid for the other).
"""
import sys, os, json, numpy as np, pandas as pd
from concurrent.futures import ProcessPoolExecutor
from numba import njit

SIZE, LATE, ROUND, TICK = 20.0, 20, 300000, 10
BIG = 1e18

@njit(cache=True)
def play(T, K, X0, X1, X2, X3, join, lean, k, W, calm, cap, stop, lo, hi, ahead_of, cheap, size, late, out):
    """K: 0 the venue's quote (bid, ask, sizes), 1 a quote heard (bid, ask), 2 a trade (side hit, price, size), 3 Binance heard (mid)."""
    vb = va = -1; vbs = vas = 0.0; kb = ka = -1
    px = np.full(2, -1); q = np.zeros(2); rem = np.zeros(2); live = np.zeros(2, np.int64); dead = np.full(2, 1 << 62); placed = np.zeros(2, np.bool_); need = np.zeros(2, np.bool_); free = np.zeros(2, np.int64)
    danger = np.zeros(2, np.int64); inv = 0.0; rnd = -1; n = 0
    bt = np.empty(4096, np.int64); bm = np.empty(4096); bh = 0; bl = 0          # Binance, the last few seconds
    for i in range(len(T)):
        t = T[i]; kind = K[i]
        if t // ROUND != rnd: rnd = t // ROUND; inv = 0.0
        for s in range(2):                                                  # orders come alive and die on time
            if px[s] >= 0 and t >= dead[s]: px[s] = -1
            if px[s] >= 0 and not placed[s] and t >= live[s]:
                placed[s] = True; best = vb if s == 0 else va; shown = vbs if s == 0 else vas
                ahead = (px[s] < best) if s == 0 else (px[s] > best)
                if best < 0 or ahead: need[s] = True; q[s] = BIG
                elif px[s] == best: q[s] = shown * ahead_of if shown >= 0 else BIG
                else: q[s] = 0.0
        if kind == 0:
            vb = int(X0[i]); va = int(X1[i]); vbs = X2[i]; vas = X3[i]
            for s in range(2):
                if px[s] >= 0 and placed[s] and need[s]:
                    best = vb if s == 0 else va; shown = vbs if s == 0 else vas
                    if px[s] == best: q[s] = shown * ahead_of if shown >= 0 else BIG; need[s] = False
                    elif (s == 0 and best < px[s]) or (s == 1 and best > px[s]): q[s] = 0.0; need[s] = False
            continue
        if kind == 2:
            s = int(X0[i]); p = int(X1[i]); z = X2[i]
            if px[s] >= 0 and placed[s] and t < dead[s]:
                f = 0.0
                if (s == 0 and p < px[s]) or (s == 1 and p > px[s]): f = min(rem[s], z)
                elif p == px[s] and not need[s]:
                    q[s] -= z
                    if q[s] < 0: f = min(rem[s], -q[s]); q[s] = 0.0
                if f > 0:
                    out[n, 0] = t; out[n, 1] = s; out[n, 2] = px[s]; out[n, 3] = f; n += 1
                    inv += f if s == 0 else -f; rem[s] -= f
                    if rem[s] <= 1e-9: px[s] = -1; free[s] = t
            continue
        if kind == 1: kb = int(X0[i]); ka = int(X1[i])
        else:
            m = X0[i]; bt[bh & 4095] = t; bm[bh & 4095] = m; bh += 1
            while bh - bl > 1 and bt[(bl + 1) & 4095] <= t - W: bl += 1
            if bh - bl > 4000: bl = bh - 4000
            was = bm[bl & 4095]
            if t - bt[bl & 4095] < W + 5000:
                if m <= was * (1 - k * 1e-4): danger[0] = t + calm           # falling: bids are stale
                if m >= was * (1 + k * 1e-4): danger[1] = t + calm
        if kb < 0 or ka < 0: continue
        left = (rnd + 1) * ROUND - t; mid = (kb + ka) / 2
        quiet = left >= stop * 1000 and lo <= mid <= hi and ka > kb
        for s in range(2):
            want = -1
            sells_cheap = cheap <= 0 or (s == 0 and kb >= 1000 - cheap) or (s == 1 and ka <= cheap)
            if quiet and sells_cheap and t >= danger[s] and ((s == 0 and inv < cap) or (s == 1 and inv > -cap)):
                room = join == 1 and ka - kb >= 2 * TICK
                back = lean * TICK if ((s == 0 and inv > 0) or (s == 1 and inv < 0)) else 0
                want = (kb + (TICK if room else 0) - back) if s == 0 else (ka - (TICK if room else 0) + back)
                if want <= 0 or want >= 1000: want = -1
            if px[s] >= 0:
                if px[s] != want and dead[s] == 1 << 62: dead[s] = t + late; free[s] = t + late
            elif want >= 0 and t >= free[s]:
                px[s] = want; rem[s] = size; live[s] = t + late; dead[s] = 1 << 62; placed[s] = False; need[s] = False; q[s] = BIG
    return n

def load(f):
    z = np.load(f); k = np.argsort(z["r"], kind="stable"); e, r, b, a, bs, as_ = (z[n][k] for n in ("e", "r", "b", "a", "bs", "as_"))
    part = r // 600000; base = float(np.median(pd.Series(r - e).groupby(part).quantile(.001).loc[part].to_numpy()))
    was = np.minimum(np.minimum(np.ceil(e + base), r), (e // ROUND + 1) * ROUND - 1).astype(np.int64)
    te = np.ceil(z["te"] + base).astype(np.int64); up, buy, tp = z["tup"], z["tbuy"], z["tp"].astype(float)
    side = np.where(up == buy, 1, 0).astype(float); price = np.where(up, tp, 1000 - tp)       # whoever buys UP or sells DOWN lifts UP's ask
    k = np.argsort(z["br"], kind="stable"); br, bm = z["br"][k], ((z["bb"] + z["ba"]) / 2)[k]; nq, nt, nb = len(r), len(te), len(br); zq, zt, zb = np.zeros(nq), np.zeros(nt), np.zeros(nb)
    T = np.r_[was, r, te, br]; K = np.r_[np.zeros(nq, np.int8), np.ones(nq, np.int8), np.full(nt, 2, np.int8), np.full(nb, 3, np.int8)]
    X = [np.r_[b, b, side, bm], np.r_[a, a, price, zb], np.r_[bs, zq, z["tz"], zb], np.r_[as_, zq, zt, zb]]
    rank = np.array([0, 2, 1, 3], np.int8)[K]; o = np.lexsort((rank, T))                      # at one moment: the book, a trade, then what we hear
    v = np.argsort(was, kind="stable"); V = was[v]; M = (b[v].astype(float) + a[v]) / 2000; rounds = np.unique(e // ROUND); E = np.sort(e); eo = np.argsort(e, kind="stable")
    j = np.searchsorted(E, (rounds + 1) * ROUND) - 1; last = ((b[eo].astype(float) + a[eo]) / 2000)[j]; sure = E[j] > (rounds + 1) * ROUND - 20000
    end = pd.Series(np.where(sure & (last > .9), 1.0, np.where(sure & (last < .1), 0.0, last)), rounds)
    return T[o], K[o], [x[o].astype(float) for x in X], V, M, end

def day(job):
    D, d, rules = job; T, K, X, V, M, end = load(f"{D}/{d}.npz"); rows = []
    for name, u in rules.items():
        out = np.empty((400000, 4)); n = play(T, K, *X, u["join"], u["lean"], u["k"], u["W"], u["calm"], u["cap"], u["stop"], u["lo"] * 1000, u["hi"] * 1000, u.get("ahead", 1.0), u.get("cheap", 0) * 1000, SIZE, LATE, out); f = out[:n]
        t, s, p, z = f[:, 0].astype(np.int64), f[:, 1], f[:, 2] / 1000, f[:, 3]; sign = np.where(s == 0, 1, -1)
        later = M[np.maximum(np.searchsorted(V, t + 30000, "right") - 1, 0)]; same = V[np.maximum(np.searchsorted(V, t + 30000, "right") - 1, 0)] // ROUND == t // ROUND
        worth = end.reindex(t // ROUND).to_numpy(); later = np.where(same, later, worth)
        rows.append(pd.DataFrame(dict(rule=name, day=d, hour=t // 3600000, round=t // ROUND, shares=z, end=sign * (worth - p) * z, mid=sign * (later - p) * z, rebate=.2 * .07 * p * (1 - p) * z)))
    return pd.concat(rows)

def blocks(x, draws=10000, seed=1):
    g = np.random.default_rng(seed); v = x.to_numpy(); m = v[g.integers(0, len(v), (draws, len(v)))].sum(1); return np.quantile(m, .005), np.quantile(m, .995)

def report(R, days):
    for name, g in R.groupby("rule", sort=False):
        line = [f"{name:<30} fills {len(g):6d} shares {g.shares.sum():9.0f} rebate {100 * g.rebate.sum() / max(g.shares.sum(), 1):4.2f} c"]
        for what in ("end", "mid"):
            by = g.groupby("day")[what].sum().reindex(days, fill_value=0); lo, hi = blocks(g.groupby("hour")[what].sum())
            line.append(f"{what}: ${by.sum():8.2f}  {100 * g[what].sum() / max(g.shares.sum(), 1):5.2f} c/share  days up {(by > 0).sum()}/{len(days)}  99% by hours [{lo:8.2f}, {hi:8.2f}]")
        print("  ".join(line), flush=True)

def run(D, days, rules):
    with ProcessPoolExecutor(int(os.environ.get("WORKERS", 3))) as ex: return pd.concat(list(ex.map(day, [(D, d, rules) for d in days])))

if __name__ == "__main__":
    D, days = sys.argv[1], sys.argv[2:]; rules = json.load(open(os.environ.get("RULES", os.path.join(os.path.dirname(os.path.abspath(__file__)), "exploring.json"))))
    R = run(D, days, rules); R.to_csv(os.environ.get("OUT", "/dev/null"), index=False); report(R, days)
