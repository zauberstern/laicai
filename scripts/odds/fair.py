#!/usr/bin/env python3
"""What buyers at each price got, on the sums cut.py wrote.

    fair.py DIR design            tables on fills from 3 April to 30 September
    fair.py DIR judge             the rules in frozen.json, on October and November

A rule: side ("take" or "rest"), lo and hi (cents of the share the taker
bought, both included), category and when (lists, or absent for all).
"""
import sys, os, glob, json, numpy as np, pandas as pd

HERE = os.path.dirname(os.path.abspath(__file__)); DESIGN_END, HELD_END = 20727, 20788      # days since 1970: 1 October and 1 December 2026

def load(D, lo, hi):
    parts = []
    for f in sorted(glob.glob(f"{D}/2026_*.parquet")):
        g = pd.read_parquet(f)
        if not len(g): continue
        g = g[(g.day >= lo) & (g.day < hi) & (g.when != "after") & (g.cents >= 1) & (g.cents <= 99) & ((g.resolved < 0) | (g.resolved >= g.day))]
        g = g.assign(market=pd.util.hash_pandas_object(g.market, index=False).to_numpy(), day=g.day.astype(np.int32)).drop(columns=["neg", "resolved", "all_shares"])     # a market's name as a number, to fit in memory
        parts.append(g.astype({"fills": np.int32, "shares": np.float32, "made": np.float32, "fee": np.float32}))
    g = pd.concat(parts, ignore_index=True); return g.astype({"category": "category", "when": "category"})

def pick(g, u):
    x = g[(g.cents >= u["lo"]) & (g.cents <= u["hi"])]
    if u.get("category"): x = x[x.category.isin(u["category"])]
    if u.get("when"): x = x[x.when.isin(u["when"])]
    usd = (x.made - x.fee) if u["side"] == "take" else -x.made
    return x.assign(usd=usd)

def judge(x, draws=10000, seed=1):
    g = np.random.default_rng(seed); n = x.shares.sum(); out = dict(fills=int(x.fills.sum()), markets=x.market.nunique(), shares=n, cents=100 * x.usd.sum() / n if n else np.nan)
    d = x.groupby("day")[["usd", "shares"]].sum(); s = d.usd.to_numpy(); F = g.integers(0, 2, (draws, len(s))) * 2 - 1; out["p"] = (1 + ((F @ s) >= s.sum() - 1e-9 * (1 + np.abs(s).sum())).sum()) / (draws + 1)
    m = x.groupby("market")[["usd", "shares"]].sum().to_numpy(); k = g.integers(0, len(m), (2000, len(m))); b = 100 * m[k, 0].sum(1) / m[k, 1].sum(1); out["lo"], out["hi"] = np.quantile(b, .005), np.quantile(b, .995)
    w = x.groupby(x.day // 7).usd.sum(); out["weeks"] = f"{(w > 0).sum()}/{len(w)}"; out["top market"] = x.groupby("market").usd.sum().abs().max() / max(abs(x.usd.sum()), 1e-9)
    return out

def line(name, o): return f"{name:<44} fills {o['fills']:9d} markets {o['markets']:7d}  {o['cents']:6.2f} c/share [{o['lo']:6.2f}, {o['hi']:6.2f}] over markets  p {o['p']:.4f} over days  weeks up {o['weeks']}"

if __name__ == "__main__":
    D, what = sys.argv[1:3]
    if what == "try":                                                   # candidate rules, on the design days only
        g = load(D, 0, DESIGN_END)
        for n, u in json.load(open(sys.argv[3])).items(): o = judge(pick(g, u)); print(line(n, o), f" largest market {o['top market']:.2f}", flush=True)
    elif what == "design":
        g = load(D, 0, DESIGN_END); print("fills", int(g.fills.sum()), "markets", g.market.nunique(), "days", g.day.nunique())
        g["price"] = pd.cut(g.cents, [0, 2, 5, 10, 20, 35, 50, 65, 80, 90, 95, 98, 99])
        def table(by):
            t = g.groupby(by, observed=True)[["fills", "shares", "made", "fee"]].sum(); t["takers before fee"] = 100 * t.made / t.shares; t["fee"] = 100 * t.fee / t.shares; t["takers after"] = t["takers before fee"] - t.fee
            return t[["fills", "shares", "takers before fee", "fee", "takers after"]].round(2).to_string()
        c = g.groupby("cents")[["fills", "shares", "made", "fee"]].sum(); c = c.assign(before=(100 * c.made / c.shares).round(3), fee=(100 * c.fee / c.shares).round(3), shares=c.shares.round())
        c[["fills", "shares", "before", "fee"]].to_csv(f"{HERE}/../../docs/bench/odds-prices.csv")
        print("\nCents a share for the taker, by the price of what was bought\n", table("price")); print("\nBy category\n", table("category")); print("\nBy time to the close\n", table("when"))
        print("\nBy time to the close and price\n", table(["when", "price"])); top = g.groupby("category").shares.sum().nlargest(6).index
        print("\nBy category and price, the six largest\n", table([g.category.astype(str).where(g.category.isin(top), "other"), "price"]))
        print("\nBy month and price, favourites and longshots\n", table([(g.day // 30.44).astype(int), pd.cut(g.cents, [0, 5, 20, 80, 95, 99])]))
    else:
        rules = json.load(open(f"{HERE}/frozen.json")); assert 0 < len(rules) <= 5
        for label, lo, hi in (("design, as fitted", 0, DESIGN_END), ("HELD OUT, October and November", DESIGN_END, HELD_END), ("December, decides nothing", HELD_END, 99999)):
            g = load(D, lo, hi); print(f"\n{label}: fills {int(g.fills.sum())}, markets {g.market.nunique()}"); R = {n: judge(pick(g, u)) for n, u in rules.items()}
            ps = sorted((o["p"], n) for n, o in R.items()); top = 0
            for i, (p, n) in enumerate(ps): top = max(top, min(1, p * (len(ps) - i))); R[n]["holm"] = top
            for n, o in R.items():
                up, of = map(int, o["weeks"].split("/")); ok = o["cents"] > 0 and o["holm"] < .01 and o["lo"] > 0 and up >= of - 2
                print(line(n, o), f" Holm {o['holm']:.4f}  largest market's share of the sum {o['top market']:.2f}  ->", "PASSES" if ok else "no")
