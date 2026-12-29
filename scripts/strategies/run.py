#!/usr/bin/env python3
"""Run the rules of PROTOCOL.md and judge them.

    run.py DATA design OUT        up to 31 December 2022 (rules 23 and 24: 2023; 25: August 2026)
    run.py DATA held-out OUT      after that, once
"""
import json, os, sys, multiprocessing as mp, numpy as np, pandas as pd
from scipy.stats import norm
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import rules as Z

SPLIT, SPLIT_NEWS, LAST = "2023-01-01", "2024-01-01", "2026-12-24"
NEWS = ("23", "24"); ALL = "26 Fourteen of them in one book"

def flip(x, draws=200_000, seed=1):
    """The chance of a sum this high if every week's sign were a coin's."""
    x = x[x != 0]; g = np.random.default_rng(seed); hit = 0
    if len(x) < 5: return 1.
    for _ in range(draws // 10_000): hit += ((g.integers(0, 2, (10_000, len(x)), dtype=np.int8) * 2 - 1) @ x >= x.sum() - 1e-12).sum()
    return (1 + hit) / (draws + 1)

def judge(net, cost, late, market):
    x = net.dropna(); m = market.reindex(x.index).fillna(0.) if market is not None else pd.Series(0., x.index); m = m if m.std() > 0 else m
    y = 252 if (x.index.dayofweek >= 5).sum() == 0 else 365; b = np.cov(x, m)[0, 1] / m.var() if m.var() > 0 else 0.; a = x - b * m
    e = (a - a.mean()).to_numpy(); L = 10; s2 = e @ e + 2 * sum((1 - l / (L + 1)) * (e[l:] @ e[:-l]) for l in range(1, L + 1)); t = a.sum() / max(s2, 1e-18) ** .5
    week = a.groupby(a.index.to_period("W-SUN")).sum().to_numpy(); g = np.random.default_rng(2); w = week[g.integers(0, len(week), (10_000, len(week)))].sum(1) * y / len(x); wealth = (1 + x).cumprod()
    now = x[x.index >= x.index[-1] - pd.DateOffset(years=1)] if x.index[-1].year < 2026 else x[x.index >= "2026-01-01"]
    return dict(days=len(x), first=str(x.index[0].date()), last=str(x.index[-1].date()), year=float(x.mean() * y), vol=float(x.std() * y ** .5), sharpe=float(x.mean() / x.std() * y ** .5), beta=float(b), alpha=float(a.mean() * y), low=float(np.quantile(w, .025)), high=float(np.quantile(w, .975)),
                t=float(t), p=float(max(1 - norm.cdf(t), flip(week))), worst=float((wealth / wealth.cummax() - 1).min()), costs=float(cost.reindex(x.index).mean() * y), twice=float((x - cost.reindex(x.index).fillna(0.)).mean() * y), late=float(late.dropna().mean() * y) if late is not None else None, now=float(now.sum()),
                years={int(k): float(v) for k, v in x.groupby(x.index.year).sum().items()})

def one(n): return n, Z.RULES[n](D), Z.RULES[n](D, late=1)[0]

def main(folder, what, out):
    held = what == "held-out"; d = Z.Data(folder, LAST if held else "2023-12-31"); R, L, C = {}, {}, {}; os.makedirs(out, exist_ok=True)
    def span(n, s):
        a = SPLIT_NEWS if n[:2] in NEWS else SPLIT; s = s[s.index >= a] if held else s[s.index < a]
        return s[s.index >= ("2020-12-31" if Z.MARKET.get(n) == "BTC" else "2010-01-01")]
    d.load(); global D; D = d
    with mp.get_context("fork").Pool(min(3, os.cpu_count())) as pool:
        for n, (a, b), late in pool.imap(one, Z.RULES, chunksize=1): R[n], C[n], L[n] = a, b, late
    market = dict(BTC=d.coins()["ret"]["BTCUSDT"], SPY=d.funds()["ret"].SPY - d.funds()["cash"]); T = {}
    for n in R:
        live = R[n][R[n].ne(0).cumsum() > 0]; T[n] = judge(span(n, live), C[n], span(n, L[n]) if n[:2] not in ("10", "11", "12", "19", "24") else None, market[Z.MARKET[n]])
    book, paid = Z.together(R, C); slow = Z.together({n: L[n] for n in R}, C)[0]; X = pd.DataFrame({**{n: span(n, s) for n, s in R.items()}, ALL: span(ALL, book)}); T[ALL] = judge(X[ALL].dropna(), paid, span(ALL, slow), market["SPY"])
    e = Z.r25(d, *(("2026-09-01", "2026-09-30") if held else ("2026-08-01", "2026-08-31"))); day = e.groupby("day")[["usd", "shares"]].sum(); ev = e.groupby("event")[["usd", "shares"]].sum().to_numpy(); g = np.random.default_rng(2); k = g.integers(0, len(ev), (10_000, len(ev))); q = ev[k, 0].sum(1) / ev[k, 1].sum(1)
    T["25 Sell the unlikely"] = dict(days=len(day), events=len(ev), shares=float(e.shares.sum()), cents=float(100 * e.usd.sum() / e.shares.sum()), low=float(100 * np.quantile(q, .025)), high=float(100 * np.quantile(q, .975)), p=float(max(flip(day.usd.to_numpy()), (1 + (q <= 0).sum()) / 10_001)), up=int((day.usd > 0).sum()))
    top = 0; order = sorted(T, key=lambda n: T[n]["p"])
    for i, n in enumerate(order):
        o = T[n]; top = max(top, min(1., o["p"] * (len(T) - i))); o["holm"] = top; good = [("luck", top < .05), ("alpha", o.get("alpha", o.get("cents")) > 0)]
        if "year" in o: good += [("net", o["year"] > 0), ("this year", o["now"] > 0), ("twice the cost", o["twice"] > 0), ("a day late", o["late"] is None or o["late"] > 0)]
        o["fails"] = [k for k, v in good if not v]; o["passes"] = not o["fails"]
    json.dump(dict(what=what, rules=dict(sorted(T.items()))), open(f"{out}/{what}.json", "w"), indent=1); X.to_csv(f"{out}/{what}-days.csv", float_format="%.7f")
    print(f"{'':42} {'year':>7} {'risk':>6} {'Sharpe':>6} {'beta':>6} {'alpha':>7} {'95% range':>16} {'p':>8} {'Holm':>7} {'last yr':>8} {'2x cost':>8} {'late':>7} {'worst':>7}")
    for n, o in sorted(T.items()):
        if "year" not in o: print(f"{n:42} {o['cents']:+.2f} cents a share [{o['low']:+.2f}, {o['high']:+.2f}], {o['events']} events, up {o['up']} of {o['days']} days, p {o['p']:.4f}, Holm {o['holm']:.4f}  {'PASSES' if o['passes'] else 'no: ' + ', '.join(o['fails'])}"); continue
        print(f"{n:42} {o['year']:+7.1%} {o['vol']:6.1%} {o['sharpe']:+6.2f} {o['beta']:+6.2f} {o['alpha']:+7.1%} [{o['low']:+6.1%}, {o['high']:+6.1%}] {o['p']:8.5f} {o['holm']:7.4f} {o['now']:+8.1%} {o['twice']:+8.1%} {'' if o['late'] is None else format(o['late'], '+7.1%'):>7} {o['worst']:7.1%}  {'PASSES' if o['passes'] else 'no: ' + ', '.join(o['fails'])}")

if __name__ == "__main__": main(*sys.argv[1:4])
