#!/usr/bin/env python3
"""Three other programs given the same closes and wanted weights as laicai, for winner.py.

Each returns how long it took, what the account ended with, the least it was
worth, nothing, and its curve. They are used as they come, so funding is left
out; rival_times.py teaches it to them. Ten basis points a side for everybody.

    others.py DATA LAICAI WORKDIR OUT     rule 02, which ranked first, in vectorbt; after weekdays.py
"""
import time, numpy as np, pandas as pd
FEE, PURSE = .001, 1e4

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
    import sys, winner as w
    for d in range(7):
        days = w.read(f"{sys.argv[3]}/02-{d}.tape"); i = pd.to_datetime([str(z[0]) for z in days]); names = sorted({j for *_, x in days if x for j in x}); part = lambda f: pd.DataFrame([[f(z, j) for j in names] for z in days], i, names)
        _, end, least, _, _ = vectorbt(part(lambda z, j: np.nan if z[2] is None else z[2].get(j, 0) / 1e6), part(lambda z, j: int(z[1][j].split(",")[4]) / 1e9 if j in z[1] else np.nan)); print(f"{w.WEEK[d]:10} ended with {end / PURSE:6.2f} times what it began with, least {least / PURSE:+.2f}")
