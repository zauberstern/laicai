#!/usr/bin/env python3
"""What a rule for coins wanted, and what the coins did, as a tape for `laicai replay`.

    tape.py DATA RULE OUT [WEEKDAY]     e.g. tape.py data 08 08.tape; Sunday is 6

The held-out days, 1 January 2023 to 24 December 2026.
"""
import glob, os, sys, numpy as np, pandas as pd
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import rules as Z
START, END = "2022-12-31", "2026-12-24"

def main(folder, rule, out, weekday=6):
    Z.weekly = lambda i: i.dayofweek == int(weekday); Z.KEPT = []; d = Z.Data(folder, END); c = d.coins()
    next(f for n, f in Z.RULES.items() if n.startswith(rule))(d); W = Z.KEPT[0]
    x = pd.concat(pd.read_parquet(f) for f in glob.glob(f"{folder}/coins/daily_*.parquet")); x["date"] = pd.to_datetime(x.date)
    C, F = c["close"], c["funding"]; raw = lambda k: x.pivot(index="date", columns="symbol", values=k).reindex(C.index)
    names = [n.split("#")[0] for n in C]; H, L = (raw(k)[names].set_axis(C.columns, axis=1) for k in ("high", "low")); H, L = np.fmax(H, C), np.fmin(L, C)
    nano = lambda v: int(round(v * 1e9)); days = C.index[(C.index >= START) & (C.index <= END)]; first = True
    with open(out, "w") as f:
        f.write("laicai replay tape 1\n")
        for t in days:
            f.write(f"day,{t:%Y%m%d}\n"); row = C.loc[t]; live = np.flatnonzero(row.notna())
            for j in live: f.write(f"p,{j},{nano(H.at[t, C.columns[j]])},{nano(L.at[t, C.columns[j]])},{nano(row.iloc[j])},{nano(F.iat[C.index.get_loc(t), j])}\n")
            w = W.loc[t]
            if first: w = W.loc[:t].dropna(how="all").iloc[-1]                                   # begins with what was held
            if w.notna().any():
                f.write("flat\n"); f.writelines(f"w,{j},{int(round(w.iloc[j] * 1e6))}\n" for j in live if abs(w.iloc[j]) > 0)
            first = False

if __name__ == "__main__": main(*sys.argv[1:])
