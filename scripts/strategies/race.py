#!/usr/bin/env python3
"""The same strategy in four programs: what each says it ended with, and how long it took.

    race.py DATA LAICAI WORKDIR [ROUNDS]

Rule 02 rebalanced on Sundays and on Wednesdays. Without funding, which
two of the others have no place for. Everybody gets the same closes, the
same wanted weights and ten basis points a side, and only the coins the rule
ever held. The others are timed from arrays in memory to the account's
curve; laicai is timed as a whole process, with reading its tape.
"""
import json, os, statistics, subprocess, sys, time, numpy as np, pandas as pd
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import rules as Z
START, END, FEE, PURSE = "2022-12-31", "2026-12-24", .001, 1e6

def wanted(folder, weekday):
    Z.weekly = lambda i: i.dayofweek == weekday; Z.KEPT = []; d = Z.Data(folder, END); Z.r02(d); W = Z.KEPT[0][START:]; C = d.coins()["close"][START:]
    use = W.columns[(W.fillna(0) != 0).any()]; W, C = W[use], C[use]; return W, C

def tape(W, C, out):
    with open(out, "w") as f:
        f.write("laicai replay tape 1\n")
        for t, c, w in zip(C.index, C.to_numpy(), W.to_numpy()):
            f.write(f"day,{t:%Y%m%d}\n" + "".join(f"p,{j},{n},{n},{n},0\n" for j, n in ((j, round(v * 1e9)) for j, v in enumerate(c) if v == v)))
            if (w == w).any(): f.write("flat\n" + "".join(f"w,{j},{round(v * 1e6)}\n" for j, v in enumerate(w) if v == v and v != 0 and c[j] == c[j]))

def laicai(exe, path):
    t = time.perf_counter(); r = subprocess.run([exe, "replay", "--tape", path, "--json"], capture_output=True, text=True, check=True); s = time.perf_counter() - t
    d = [json.loads(l) for l in r.stdout.splitlines()]; return s, d[-1]["ended"] / 1e6, min(x["after"] for x in d[:-1]) / 1e6, d[-1]["ruined"], [x["after"] / 1e6 for x in d[:-1]]

def vectorbt(W, C):
    import vectorbt as vbt
    t = time.perf_counter(); P = C.ffill(); w = W.where(P.notna()); p = vbt.Portfolio.from_orders(P, size=w, size_type="targetpercent", fees=FEE, init_cash=PURSE, cash_sharing=True, group_by=True, call_seq="auto", freq="1D"); v = p.value(); return time.perf_counter() - t, float(v.iloc[-1]), float(v.min()), None, v.tolist()

def bt_(W, C):
    import bt
    t = time.perf_counter(); P = C.ffill(); w = W.dropna(how="all").fillna(0.); s = bt.Strategy("s", [bt.algos.RunOnDate(*w.index), bt.algos.WeighTarget(w), bt.algos.Rebalance()])
    r = bt.run(bt.Backtest(s, P, initial_capital=PURSE, commissions=lambda q, p: abs(q) * p * FEE, integer_positions=False, progress_bar=False)); v = r.prices.iloc[:, 0] / 100 * PURSE; return time.perf_counter() - t, float(v.iloc[-1]), float(v.min()), None, v.reindex(W.index).tolist()

def backtrader(W, C):
    import backtrader as B
    t = time.perf_counter(); P = C.ffill().bfill(); seen = []; T = {k.date(): v for k, v in zip(W.index, W.to_numpy()) if (v == v).any()}
    class S(B.Strategy):
        def next(self):
            seen.append(self.broker.getvalue()); w = T.get(self.datas[0].datetime.date(0))
            if w is not None:
                for d, x in zip(self.datas, np.nan_to_num(w)):
                    if x or self.getposition(d).size: self.order_target_size(d, x * seen[-1] / d.close[0])
    c = B.Cerebro(stdstats=False); c.broker.set_cash(PURSE); c.broker.setcommission(commission=FEE, leverage=100.); c.broker.set_coc(True)
    for n in P: c.adddata(B.feeds.PandasData(dataname=pd.DataFrame(dict(open=P[n], high=P[n], low=P[n], close=P[n], volume=0, openinterest=0))), name=n)
    c.addstrategy(S); c.run(); return time.perf_counter() - t, float(c.broker.getvalue()), float(min(seen)), None, seen

if __name__ == "__main__":
    folder, exe, work = sys.argv[1:4]; rounds = int(sys.argv[4]) if len(sys.argv) > 4 else 5
    for day, name in ((6, "Sunday"), (2, "Wednesday")):
        W, C = wanted(folder, day); path = f"{work}/race-{day}.tape"; tape(W, C, path); print(f"\n{name}: {C.shape[1]} coins, {len(C)} days", flush=True); got = {}
        for r in range(rounds):
            for n, f in dict(laicai=lambda: laicai(exe, path), vectorbt=lambda: vectorbt(W, C), bt=lambda: bt_(W, C), backtrader=lambda: backtrader(W, C)).items():
                if n == "backtrader" and r >= 1: continue
                try: got.setdefault(n, []).append(f())
                except Exception as e: got.setdefault(n, []).append((float("nan"), None, None, f"{type(e).__name__}: {str(e)[:90]}", []))
        for n, g in got.items():
            s = [x[0] for x in g[1:] or g]; print(json.dumps(dict(day=name, program=n, seconds=round(statistics.median(s), 4), fastest=round(min(s), 4), slowest=round(max(s), 4), rounds=len(s), ended=g[-1][1], least=g[-1][2], said=g[-1][3])), flush=True)
        all = pd.DataFrame({n: g[-1][4] for n, g in got.items()}, W.index).round(0); all.to_csv(f"{work}/race-{name}.csv"); all["2025-07":].resample("W").last().to_csv(f"{work}/race-{name.lower()}-weeks.csv")
