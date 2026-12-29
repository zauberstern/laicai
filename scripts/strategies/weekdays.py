#!/usr/bin/env python3
"""Rules 02 and 08 through `laicai replay`, rebalanced on each day of the week.

    weekdays.py DATA LAICAI WORKDIR OUT.csv      what 1 dollar had become at the end of each week
"""
import glob, json, os, subprocess, sys, pandas as pd
from concurrent.futures import ThreadPoolExecutor
HERE = os.path.dirname(os.path.abspath(__file__)); DAYS = "Monday Tuesday Wednesday Thursday Friday Saturday Sunday".split()

def one(a):
    folder, exe, work, rule, day = a; tape = f"{work}/{rule}-{day}.tape"
    if not os.path.exists(tape): subprocess.run([sys.executable, "-W", "ignore", f"{HERE}/tape.py", folder, rule, tape, str(day)], check=True)
    got = {}
    for name, more in (("as said", []), ("30 basis points a side", ["--fee", "3000"]), ("margin at the worst moment", ["--worst"])):
        l = [json.loads(x) for x in subprocess.run([exe, "replay", "--tape", tape, "--purse", "10000", "--json", *more], capture_output=True, text=True, check=True).stdout.splitlines()]; top = fall = 0
        for d in l[:-1]: top = max(top, d["before"], d["after"]); fall = max(fall, 1 - d["after"] / top)
        e = l[-1]; got[name] = f"{rule} {DAYS[day]:10} {name:27} ended with {e['ended'] / e['began']:6.2f} times what it began with, deepest fall {fall:4.0%}, {e['weeks_up']} of {e['weeks']} weeks up, luck {e['as_good'] / e['of_ways']:.4f}" + (f", RUINED {e['ruined']}" if e["ruined"] else "")
        if not more: curve = pd.Series([d["after"] / l[0]["before"] for d in l[:-1]], pd.to_datetime([str(d["day"]) for d in l[:-1]])).resample("W").last()
    return f"{rule} {DAYS[day]}", curve, got

if __name__ == "__main__":
    folder, exe, work, out = sys.argv[1:5]
    with ThreadPoolExecutor(3) as p: R = list(p.map(one, [(folder, exe, work, r, d) for r in ("02", "08") for d in range(7)]))
    coin = pd.concat(pd.read_parquet(f, filters=[("symbol", "==", "BTCUSDT")]) for f in sorted(glob.glob(f"{folder}/coins/daily_*.parquet"))); coin = coin.set_index(pd.to_datetime(coin.date))["close"]["2022-12-31":"2026-12-24"]
    pd.DataFrame({**{n: c for n, c, _ in R}, "Bitcoin, bought and kept": (coin / coin.iloc[0]).resample("W").last()}).to_csv(out, float_format="%.4f")
    ours = pd.read_csv(f"{HERE}/../../docs/bench/strategies/held-out-days.csv", index_col=0, parse_dates=True)
    for r in ("02", "08"):                                                                         # the ledger beside rules.py, day by day
        l = [json.loads(x) for x in subprocess.run([exe, "replay", "--tape", f"{work}/{r}-6.tape", "--json"], capture_output=True, text=True, check=True).stdout.splitlines()[:-1]]
        x = pd.Series([d["after"] / d["before"] - 1 for d in l], pd.to_datetime([str(d["day"]) for d in l])); y = ours[next(c for c in ours if c.startswith(r))]; e = (x - y).dropna().abs(); print(f"{r} Sunday: the ledger and rules.py are never more than {e.max():.3%} of the account apart, on {len(e)} days")
    print()
    for way in R[0][2]: print("\n".join(g[way] for _, _, g in R) + "\n")
