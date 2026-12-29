#!/usr/bin/env python3
"""Rule 08 on Sundays with funding in laicai, vectorbt, bt and backtrader, and how long each took.

    rival_times.py DATA LAICAI WORKDIR OUT        after weekdays.py; prints

vectorbt, bt and backtrader have no perpetual funding ready-made. Each can be
taught it in a few lines, and is, below: in vectorbt by a compiled order
function, in bt by coupons, in backtrader by adding cash. Each has the quickest
setup we found. laicai is a whole process that reads its tape as text; the
others are timed from arrays in memory to the account's curve. Writing tapes,
building arrays and vectorbt's compilation are not counted.
"""
import random, statistics as st, subprocess, sys, time, numpy as np, pandas as pd, vectorbt as vbt, bt, backtrader as B, winner as w
from numba import njit
from vectorbt.portfolio import nb
from vectorbt.portfolio.enums import SizeType, Direction
w.begin(sys.argv); EXE, WORK = sys.argv[2:4]; days = w.DAYS[6]; i = pd.to_datetime([str(z[0]) for z in days]); names = sorted({j for *_, x in days if x for j in x}); FEE = .001
part = lambda k: pd.DataFrame([[int(p[j].split(",")[k]) / 1e9 if j in p else np.nan for j in names] for _, p, _ in days], i, names); mat = lambda W: pd.DataFrame([[np.nan] * len(names) if x is None else [x.get(j, 0) / 1e6 for j in names] for x in W], i, names)
P = part(4).ffill(); F = part(5).fillna(0); W = mat([z[2] for z in days]).where(P.notna()); Pv, Fv, Wv = P.to_numpy(), F.to_numpy(), W.to_numpy()

def laicai(path):
    t = time.perf_counter(); r = subprocess.run([EXE, "replay", "--tape", path, "--purse", "10000", "--json"], capture_output=True, check=True); return time.perf_counter() - t, r.stdout

@njit
def group(c): return (np.empty(c.group_len),)
@njit
def segment(c, value, P, F, W, paid):
    if c.i > 0:
        s = 0.
        for k in range(c.from_col, c.to_col):
            if c.last_position[k] != 0: s -= c.last_position[k] * P[c.i - 1, k] * F[c.i, k]
        c.last_cash[c.group] += s; paid[c.i] = s
    for k in range(c.from_col, c.to_col): c.last_val_price[k] = P[c.i, k]
    nb.sort_call_seq_nb(c, np.where(np.isnan(W[c.i]), 0., W[c.i]), SizeType.TargetPercent, Direction.Both, value); return ()
@njit
def order(c, P, W): return nb.order_nb(size=W[c.i, c.col], price=P[c.i, c.col], size_type=SizeType.TargetPercent, fees=.001)
def vectorbt():
    paid = np.zeros(len(P)); t = time.perf_counter(); p = vbt.Portfolio.from_order_func(P, order, Pv, Wv, pre_group_func_nb=group, pre_segment_func_nb=segment, pre_segment_args=(Pv, Fv, Wv, paid), init_cash=1e4, cash_sharing=True, group_by=True, freq="1D", update_value=False, fill_pos_record=False, call_pre_segment=True)
    v = p.value() + paid.cumsum(); return time.perf_counter() - t, float(v.iloc[-1])

def bt_():
    n = [str(k) for k in names]; t = time.perf_counter(); p = P.set_axis(n, axis=1); c = (-F * P.shift().fillna(0)).shift(-1).fillna(0).set_axis(n, axis=1); x = W.dropna(how="all").fillna(0.).set_axis(n, axis=1)
    s = bt.Strategy("s", [bt.algos.RunOnDate(*x.index), bt.algos.WeighTarget(x), bt.algos.Rebalance()], [bt.CouponPayingSecurity(k) for k in n]); v = bt.run(bt.Backtest(s, p, initial_capital=1e4, commissions=lambda q, p: abs(q) * p * FEE, integer_positions=False, progress_bar=False, additional_data={"coupons": c})).prices.iloc[:, 0]; return time.perf_counter() - t, float(v.iloc[-1]) * 100

class Feed(B.feeds.DataBase):
    params = (("prices", None), ("dates", None))
    def start(self): super().start(); self.k = 0
    def _load(self):
        if self.k >= len(self.p.prices): return False
        l = self.lines; l.datetime[0] = self.p.dates[self.k]; l.open[0] = l.high[0] = l.low[0] = l.close[0] = self.p.prices[self.k]; l.volume[0] = l.openinterest[0] = 0.; self.k += 1; return True
def backtrader():
    t = time.perf_counter(); V = P.bfill().to_numpy(); want = {k.date(): v for k, v in zip(W.index, np.nan_to_num(Wv)) if k in turn}; end = []
    class S(B.Strategy):
        def next(self):
            k = len(self) - 1; c = -sum(z.size * V[k - 1, n] * Fv[k, n] for n, d in enumerate(self.datas) if (z := self.broker.positions[d]).size) if k else 0.
            if c: self.broker.add_cash(c)
            v = self.broker.getvalue() + c; end.append(v); q = want.get(self.datas[0].datetime.date(0))
            if q is not None:
                for d, x in zip(self.datas, q):
                    if x or self.getposition(d).size: self.order_target_size(d, x * v / d.close[0])
    c = B.Cerebro(stdstats=False); c.broker.set_cash(1e4); c.broker.setcommission(commission=FEE, leverage=100.); c.broker.set_coc(True); dates = [B.date2num(z.to_pydatetime()) for z in P.index]
    for k, n in enumerate(names): c.adddata(Feed(prices=V[:, k].tolist(), dates=dates), name=str(n))
    c.addstrategy(S); c.run(); return time.perf_counter() - t, end[-1]
turn = set(W.index[W.notna().any(axis=1)])

if __name__ == "__main__":
    import json
    slim = f"{WORK}/slim.tape"; w.write(slim, days, [z[2] for z in days]); ended = json.loads(laicai(slim)[1].splitlines()[-1])["ended"] / 1e6; print(json.dumps({"vectorbt, compiling": round(vectorbt()[0], 2)}))
    T = {"laicai, coins held": lambda: (laicai(slim)[0], ended), "laicai, every coin": lambda: (laicai(w.BASE[6])[0], ended), "vectorbt": vectorbt, "bt": bt_, "backtrader": backtrader}; got = {k: [] for k in T}
    for r in range(9):
        for k, f in T.items():
            if k != "backtrader" or r < 4: got[k].append(f())
    for k, v in got.items(): s = [a for a, _ in v[1:]]; print(json.dumps(dict(program=k, seconds=round(st.median(s), 4), fastest=round(min(s), 4), slowest=round(max(s), 4), rounds=len(s), ended=round(v[-1][1], 2))), flush=True)
    # Many at once: 100 accounts that drew lots, without funding, which vectorbt's ready-made engines have no place for.
    r = random.Random(5); lots = []
    for _ in range(100):
        L = []
        for _, p, x in days: L.append(None if x is None else {j: (100000 if k < 10 else -100000) for k, j in enumerate(r.sample([j for j in names if j in p], 20))})
        lots.append(L)
    for k, L in enumerate(lots): w.write(f"{WORK}/s{k}.tape", days, L, 1, False)
    s = sum(laicai(f"{WORK}/s{k}.tape")[0] for k in range(100)); print(json.dumps({"100 accounts": "laicai", "seconds": round(s, 2)})); M = [mat(L).where(P.notna()) for L in lots]
    for eng in ("numba", "rust"):
        for k in (1, 10, 50):
            s = 0
            for a in range(0, 100, k):
                x = pd.concat(M[a:a + k], axis=1, keys=range(k)); p = pd.concat([P] * k, axis=1, keys=range(k)); g = np.repeat(np.arange(k), len(names)); t = time.perf_counter(); vbt.Portfolio.from_orders(p, size=x, size_type="targetpercent", fees=FEE, init_cash=1e4, cash_sharing=True, group_by=g, call_seq="auto", freq="1D", engine=eng).value(); s += time.perf_counter() - t
            print(json.dumps({"100 accounts": f"vectorbt, {eng}, {k} at a time", "seconds": round(s, 2)}), flush=True)
