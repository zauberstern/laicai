#!/usr/bin/env python3
"""The 25 rules of PROTOCOL.md, each as daily money on one unit of capital.

A rule returns (net, cost): what one unit of capital made that day after costs,
above what cash would have paid where cash is tied up, and what trading cost.
`late` waits one more day with everything that was decided from a price.
"""
import glob, os, numpy as np, pandas as pd, duckdb

BPS = 1e-4
MARKET = {}                                       # rule -> "BTC" or "SPY", the market its gain is measured beside
RULES = {}
def rule(name, market):
    def keep(f): RULES[name] = f; MARKET[name] = market; return f
    return keep

# ---------------------------------------------------------------- the records

class Data:
    def __init__(self, folder, end):
        self.folder, self.end = folder, pd.Timestamp(end); self.q = duckdb.connect(); self.memo = {}

    def once(self, name, f):
        if name not in self.memo: self.memo[name] = f()
        return self.memo[name]

    def coins(self):
        def read():
            d = pd.concat(pd.read_parquet(f) for f in sorted(glob.glob(f"{self.folder}/coins/daily_*.parquet")))
            d["date"] = pd.to_datetime(d.date); d = d[d.date <= self.end].sort_values(["symbol", "date"])
            life = (d.groupby("symbol").date.diff().dt.days > 10).groupby(d.symbol).cumsum()        # a name that came back is another coin
            d["coin"] = d.symbol + np.where(life > 0, "#" + life.astype(str), ""); days = pd.date_range(d.date.min(), d.date.max())
            wide = lambda c: d.pivot(index="date", columns="coin", values=c).reindex(days).astype(float)
            C = wide("close"); alive = C.ffill().notna() & C.bfill().notna(); C = C.ffill().where(alive)
            return dict(close=C, ret=C.pct_change(fill_method=None), funding=wide("funding_sum").fillna(0.), usd=wide("volume_usdt"), buy=wide("taker_buy_usdt"), age=alive.cumsum().where(alive))
        return self.once("coins", read)

    def prices(self, names):
        """Open, close and dividends of funds, split-adjusted by the source."""
        d = self.q.execute(f"select symbol, report_date::date as date, open::double as open, close::double as close from '{self.folder}/us/stock_prices.parquet' where symbol in ({','.join('?' * len(names))}) and report_date <= ?", [*names, str(self.end.date())]).df()
        v = self.q.execute(f"select symbol, report_date::date as date, amount::double as amount from '{self.folder}/us/stock_dividend_events.parquet' where symbol in ({','.join('?' * len(names))}) and report_date <= ?", [*names, str(self.end.date())]).df()
        days = pd.DatetimeIndex(sorted(d[d.symbol == "SPY"].date.unique())) if "SPY" in names else pd.DatetimeIndex(sorted(d.date.unique()))
        w = lambda t, c: t.pivot_table(index="date", columns="symbol", values=c, aggfunc="sum").reindex(index=days, columns=names)
        O, C, D = w(d, "open"), w(d, "close"), w(v, "amount").fillna(0.); return O, C, D

    def funds(self):
        names = ["SPY", "IWM", "DIA", "TLT", "GLD", "SLV", "USO", "DBC", "UUP", "SVXY", "VIXY", "VIXM"]
        def read():
            O, C, D = self.prices(names); p = C.shift(1)
            y = pd.read_parquet(f"{self.folder}/us/daily_treasury_yield.parquet"); y.index = pd.to_datetime(y.report_date); cash = y.bc_3month.astype(float).reindex(C.index, method="ffill").shift(1)
            gap = C.index.to_series().diff().dt.days.fillna(1).to_numpy()
            return dict(open=O, close=C, ret=(C + D) / p - 1, night=(O + D) / p - 1, oo=(O.shift(-1) + D.shift(-1)) / O - 1, cash=cash * gap / 365)
        return self.once("funds", read)

    def weak(self):
        """Where in the day's range the close was, 0 to 1."""
        return self.once("weak", lambda: self.q.execute(f"select symbol, report_date::date as date, ((close - low) / nullif(high - low, 0))::double as x from '{self.folder}/us/stock_prices.parquet' where symbol in ('SPY','IWM','DIA') and report_date <= '{self.end.date()}'").df().pivot(index="date", columns="symbol", values="x"))

    def file(self, name): return self.once(name, lambda: pd.read_parquet(f"{self.folder}/{name}"))

    def load(self):
        """Everything, so that rules can run in processes forked from this one."""
        self.coins(); self.funds(); self.weak(); self.stocks(); self.news(); return [self.file(f) for f in ("us/daily_treasury_yield.parquet", "px/BTCUSDT_indexPrice_1d.parquet", "px/ETHUSDT_indexPrice_1d.parquet", "px/BTCUSDT_1h.parquet")]

    def stocks(self):
        def read():
            f = self.folder; self.q.execute(f"""create or replace table s as
              select symbol, report_date::date as date, open::double as o, close::double as c, close::double * volume as usd from '{f}/us/stock_prices.parquet'
              where report_date between '2008-06-01' and '{self.end.date()}' and close > 0 and open > 0
                and symbol not in (select symbol from '{f}/us/stock_profile.parquet' where coalesce(sector, '') = '' or sector = 'NaN')
                and symbol not in ('SPY','QQQ','IWM','DIA') and symbol not like '%-W%' and symbol not like '%-U%' and symbol not like '%-P%'""")
            big = self.q.execute("select symbol from (select symbol, year(date) y, median(usd) m, rank() over (partition by year(date) order by median(usd) desc) k from s group by 1,2) group by 1 having min(k) <= 2500").df().symbol
            d = self.q.execute("select * from s where symbol in (select unnest(?))", [list(big)]).df(); days = self.funds()["close"].index; days = days[days >= "2008-06-01"]
            w = lambda c: d.pivot(index="date", columns="symbol", values=c).reindex(days).astype(np.float64)
            C, O, U = w("c"), w("o"), w("usd"); v = self.q.execute(f"select symbol, report_date::date as date, amount::double as amount from '{f}/us/stock_dividend_events.parquet'").df()
            v = v[v.symbol.isin(C.columns)]; D = v.pivot_table(index="date", columns="symbol", values="amount", aggfunc="sum").reindex(index=days, columns=C.columns).fillna(0.)
            P = C.ffill().shift(1); D = D.where((D < .5 * P) | (((C + D) / P - 1).abs() < .3), 0.)   # a payout of over half the price counts only if the price fell by it
            alive = C.ffill().notna() & C.bfill().notna(); C = C.ffill().where(alive); O = O.where(O.notna(), C.shift(1)).where(alive)
            R = (C + D) / C.shift(1) - 1; X = (O.shift(-1) + D.shift(-1)) / O - 1
            # a price four times yesterday's is another company under the same letters or a slip; a fall to a quarter counts, unless it is taken back within ten days
            odd = (R > 3) | ((R < -.75) & ((C.shift(-10).ffill() / C.shift(1) - 1).abs() < .5)); R = R.mask(odd | odd.shift(1, fill_value=False), 0.); X = X.mask(odd | odd.shift(-1, fill_value=False), 0.)
            m = U.rolling(60, min_periods=40).median(); age = alive.cumsum().where(alive)
            return dict(open=O, close=C, ret=R, oo=X, rank=m.where((C > 5) & (age > 60)).rank(axis=1, ascending=False), age=age)
        return self.once("stocks", read)

    def news(self):
        def read():
            d = pd.read_parquet(f"{self.folder}/us/stock_earning_calendar.parquet"); d["date"] = pd.to_datetime(d.report_date); return d[d.date <= self.end][["symbol", "date"]].drop_duplicates()
        return self.once("news", read)

# ------------------------------------------------------------ money from weights

KEPT = None                                       # tape.py puts a list here, to have what was wanted
def hold(want, R, fee, extra=None):
    """Weights wanted at a close (a row of NaN: leave alone), earning from the next. Between
    changes the units stay and the weights drift with the prices. Costs are on what is traded."""
    if KEPT is not None: KEPT.append(want)
    W = want.to_numpy(float); r = R.reindex(index=want.index, columns=want.columns).fillna(0.).to_numpy(float); x = np.zeros_like(r) if extra is None else extra.reindex(index=want.index, columns=want.columns).fillna(0.).to_numpy(float)
    dead = R.reindex(index=want.index, columns=want.columns).isna().to_numpy()
    w = np.zeros(W.shape[1]); net = np.zeros(len(W)); cost = np.zeros(len(W)); f = np.broadcast_to(np.asarray(fee, float), (W.shape[1],))
    for t in range(len(W)):
        g = w * (r[t] + x[t]); made = g.sum(); w = w * (1 + r[t]) / max(1 + made, .05)
        gone = dead[t] & (w != 0); c = (np.abs(w[gone]) * f[gone]).sum(); w[gone] = 0.               # it stopped trading: closed at the last price
        if not np.isnan(W[t]).all():
            goal = np.nan_to_num(W[t]); goal = np.where(dead[t], 0., goal); c += (np.abs(goal - w) * f).sum(); w = goal
        net[t] = made - c; cost[t] = c
    return pd.Series(net, want.index), pd.Series(cost, want.index)

def legs(score, ok, share=.2, least=5):
    """One unit long in the highest scores and one short in the lowest, equal parts."""
    s = score.where(ok); n = s.notna().sum(axis=1); k = np.maximum((n * share).round(), least); k = k.where(n >= 4 * least, 0)
    top = s.rank(axis=1, ascending=False, method="first").le(k, axis=0); low = s.rank(axis=1, method="first").le(k, axis=0); d = k.replace(0, np.nan)
    return top.div(d, axis=0).fillna(0.) - low.div(d, axis=0).fillna(0.)

def only(w, days): return w.where(pd.Series(days, w.index), np.nan)
def weekly(i): return i.dayofweek == 6                                                               # Sunday's close, midnight UTC
def last_of_week(i): w = i.isocalendar().week.to_numpy(); return np.append(w[1:] != w[:-1], False)
def last_of_month(i): return np.append(i.month[1:] != i.month[:-1], False)

# --------------------------------------------------------------- coins, Binance

COIN = 10 * BPS                                   # a side: 5 the taker's fee, 5 the spread and the push
def coin_book(d, score, top, days, late, share=.2, fee=COIN, whole=False):
    c = d.coins(); ok = (c["usd"].rolling(30, min_periods=20).median().where(c["age"] >= 60).rank(axis=1, ascending=False) <= top)
    w = only(legs(score, ok, share), days(c["close"].index)); return hold(w.shift(late), c["ret"], fee, -c["funding"])

@rule("01 Collect funding across coins", "BTC")
def r01(d, late=0): c = d.coins(); return coin_book(d, -c["funding"].rolling(7).sum(), 50, weekly, late)
@rule("02 Coins that rose for four weeks", "BTC")
def r02(d, late=0): c = d.coins(); return coin_book(d, c["close"].pct_change(28, fill_method=None), 50, weekly, late)
@rule("03 Coins that fell yesterday", "BTC")
def r03(d, late=0): c = d.coins(); return coin_book(d, -c["ret"], 50, lambda i: np.ones(len(i), bool), late)
@rule("04 Trend in the 20 largest coins", "BTC")
def r04(d, late=0):
    c = d.coins(); C = c["close"]; ok = c["usd"].rolling(30, min_periods=20).median().where(c["age"] >= 90).rank(axis=1, ascending=False) <= 20
    up = sum((C > C.rolling(n).mean()).astype(float) for n in (10, 20, 40, 80)) / 4; vol = c["ret"].rolling(60, min_periods=40).std() * 365 ** .5
    w = (up * .25 / vol / 20 * 2).where(ok).fillna(0.); w = w.div(w.sum(axis=1).clip(lower=1.), axis=0); return hold(w.shift(late), c["ret"], COIN, -c["funding"])
@rule("05 Quiet coins against wild ones", "BTC")
def r05(d, late=0): c = d.coins(); return coin_book(d, -c["ret"].rolling(60, min_periods=40).std(), 50, weekly, late)
@rule("06 Short what was just listed", "BTC")
def r06(d, late=0):
    c = d.coins(); first = c["age"].bfill().iloc[0] > 0; young = (c["age"] >= 7) & (c["age"] < 90) & ~(c["close"].notna().iloc[0]); n = young.sum(axis=1)
    w = -young.astype(float).div(np.maximum(n, 20), axis=0); w["BTCUSDT"] = -w.sum(axis=1); fee = np.where(w.columns == "BTCUSDT", COIN, 15 * BPS)
    return hold(only(w, weekly(w.index)).shift(late), c["ret"], fee, -c["funding"])
@rule("07 Against coins that had one huge day", "BTC")
def r07(d, late=0): c = d.coins(); return coin_book(d, -c["ret"].rolling(28).max(), 100, weekly, late, fee=15 * BPS)
@rule("08 With whoever is taking", "BTC")
def r08(d, late=0): c = d.coins(); return coin_book(d, c["buy"].rolling(7).sum() / c["usd"].rolling(7).sum(), 50, weekly, late)
@rule("09 Hold the coin, short the contract", "BTC")
def r09(d, late=0):
    c = d.coins(); cash = d.funds()["cash"]; year = d.file("us/daily_treasury_yield.parquet"); y = pd.Series(year.bc_3month.astype(float).to_numpy(), pd.to_datetime(year.report_date))
    net = cost = 0
    for s in ("BTCUSDT", "ETHUSDT"):
        x = d.file(f"px/{s}_indexPrice_1d.parquet"); spot = pd.Series(x.close.astype(float).to_numpy(), pd.to_datetime(x.open_time)); i = c["close"].index; spot = spot.reindex(i)
        f = c["funding"][s]; rich = (f.rolling(30).mean() * 365 > y.reindex(i, method="ffill")).astype(float).where(f.rolling(30).count() == 30, 0.)
        on = rich.shift(1 + late).fillna(0.); lent = y.reindex(i, method="ffill").shift(1) / 365
        t = (rich.shift(late).fillna(0.) - on).abs() * 2 * COIN; g = on * (spot.pct_change(fill_method=None) - c["ret"][s].fillna(0.) + f - lent) - t; net = net + g / 2; cost = cost + t / 2
    known = net.first_valid_index(); return net[known:].dropna(), cost      # to the last day the index has
@rule("10 Bitcoin from 21:00 to 23:00", "BTC")
def r10(d, late=0):
    h = d.file("px/BTCUSDT_1h.parquet"); t = pd.to_datetime(h.open_time); o = pd.Series(h.open.astype(float).to_numpy(), t); o = o[o.index <= d.end + pd.Timedelta(hours=23)]; o = o[o.index >= "2020-11-01"]
    a, b = o[o.index.hour == 21], o[o.index.hour == 23]; a.index = a.index.normalize(); b.index = b.index.normalize(); fee = 2 * 6 * BPS; g = b / a - 1; return (g - fee).dropna(), (g * 0 + fee).dropna()

# ---------------------------------------------------- American funds and shares

FUND = 1 * BPS; SHARE = 5 * BPS
def fund(d, want, fee=FUND, late=0, tied=True, lend=0.):
    f = d.funds(); x = f["cash"]; R = f["ret"][want.columns]; n, c = hold(want.shift(late), R, fee)
    held = want.shift(late).ffill().fillna(0.).shift(1).fillna(0.); used = held.sum(axis=1) if tied else 0.   # what is lent or borrowed at the bill rate
    return n - used * x - held.clip(upper=0).abs().sum(axis=1) * lend / 252, c
def frame(i, **kw): return pd.DataFrame({k: np.asarray(v, float) for k, v in kw.items()}, index=i)
def from_end(i):                                  # trading days left in the month: 0 on the last
    m = i.year * 12 + i.month; left = pd.Series(1, i).groupby(m).transform(lambda s: np.arange(len(s))[::-1]).to_numpy().copy(); left[m == m[-1]] = 99 if not _ended(i) else left[m == m[-1]]; return left
def _ended(i): return i[-1].day >= 29 or (i[-1] + pd.offsets.BDay(1)).month != i[-1].month
def from_start(i): return pd.Series(1, i).groupby(i.year * 12 + i.month).cumsum().to_numpy()

@rule("11 Own shares only at night", "SPY")
def r11(d, late=0): f = d.funds(); c = f["night"].SPY * 0 + 2 * FUND; return (f["night"].SPY - f["cash"] - c).dropna(), c.dropna()
@rule("12 The turn of the month", "SPY")
def r12(d, late=0): i = d.funds()["close"].index; on = (from_end(i) <= 1) | (from_start(i) <= 2); return fund(d, frame(i, SPY=on))
@rule("13 Shares above their ten-month mean", "SPY")
def r13(d, late=0):
    C = d.funds()["close"].SPY; e = last_of_month(C.index); m = C[e]; on = (m > m.rolling(10).mean()).astype(float).where(m.rolling(10).count() == 10); return fund(d, on.reindex(C.index).to_frame("SPY"), late=late)
@rule("14 Trend in eight funds", "SPY")
def r14(d, late=0):
    f = d.funds(); n = ["SPY", "IWM", "TLT", "GLD", "SLV", "USO", "DBC", "UUP"]; R = f["ret"][n].sub(f["cash"], axis=0); past = np.log1p(R).rolling(252).sum(); vol = R.rolling(60).std() * 252 ** .5
    return fund(d, only(np.sign(past) * .4 / vol / 8, last_of_month(R.index)), 2 * BPS, late)
@rule("15 Sell fear when the curve is calm", "SPY")
def r15(d, late=0):
    f = d.funds(); L = np.log1p(f["ret"][["VIXY", "VIXM"]]).rolling(10).sum(); on = (L.VIXY < L.VIXM).astype(float).where(L.VIXY.notna()); return fund(d, (on * .5).to_frame("SVXY"), 5 * BPS, late)
@rule("16 Short near fear, own far fear", "SPY")
def r16(d, late=0):
    R = d.funds()["ret"]; b = (R.VIXY.rolling(60).cov(R.VIXM) / R.VIXM.rolling(60).var()); w = frame(R.index, VIXY=-.5 * b.notna(), VIXM=.5 * b); return fund(d, only(w, last_of_week(R.index)), 5 * BPS, late, lend=.03)
@rule("17 Buy a weak close, sell a strong one", "SPY")
def r17(d, late=0):
    n = ["SPY", "IWM", "DIA"]; f = d.funds(); X = d.weak()
    X = X.reindex(f["close"].index)[n]; s = pd.DataFrame(np.where(X < .2, 1., np.where(X > .8, 0., np.nan)), X.index, n).ffill().fillna(0.) / 3; s = s.shift(1 + late).fillna(0.)      # decided at a close, traded at the next open
    c = s.diff().abs().sum(axis=1).fillna(0.) * FUND; return ((s * f["oo"][n]).sum(axis=1) - s.sum(axis=1) * f["cash"].shift(-1).fillna(0.) - c).dropna(), c
@rule("18 Ahead of the pension funds", "SPY")
def r18(d, late=0):
    f = d.funds(); i = f["close"].index; L = np.log1p(f["ret"][["SPY", "TLT"]]); m = i.year * 12 + i.month; g = (L.SPY - L.TLT).groupby(m).cumsum(); at = from_end(i) == 5 - late
    s = pd.Series(np.where(at, -np.sign(g), np.where(from_end(i) == 0, 0., np.nan)), i).ffill().fillna(0.); return fund(d, frame(i, SPY=s, TLT=-s))
@rule("19 Long bonds into the month's end", "SPY")
def r19(d, late=0): i = d.funds()["close"].index; e = from_end(i); return fund(d, frame(i, TLT=(e <= 5) & (e >= 1)))

def share_book(d, score, top, days, late, share, gate=None):
    s = d.stocks(); ok = s["rank"] <= top; w = legs(score, ok if gate is None else ok & gate, share); i = w.index; n, c = hold(only(w, days(i)).shift(late), s["ret"], SHARE); return n - .005 / 252 * (n != 0), c
@rule("20 Shares that rose for a year", "SPY")
def r20(d, late=0): C = d.stocks()["close"]; return share_book(d, C.shift(21) / C.shift(252) - 1, 500, last_of_month, late, .1)
@rule("21 Shares that fell for a week", "SPY")
def r21(d, late=0):
    s = d.stocks(); w = only(legs(-(s["close"] / s["close"].shift(5) - 1), s["rank"] <= 500, .1), last_of_week(s["close"].index)); n, c = hold(w.shift(late), s["oo"], SHARE)                 # decided at t, the row after it earns open t+1 to open t+2
    n, c = n.shift(1).dropna(), c.shift(1).dropna(); return n - .005 / 252 * (n != 0), c
@rule("22 Quiet shares against wild ones", "SPY")
def r22(d, late=0): return share_book(d, -d.stocks()["ret"].rolling(252, min_periods=200).std(), 500, last_of_month, late, .2)

def events(d):
    s = d.stocks(); i = s["close"].index; n = d.news(); n = n[n.symbol.isin(s["close"].columns) & (n.date >= i[0]) & (n.date <= i[-1])]; k = i.searchsorted(n.date); return s, i, k, s["close"].columns.get_indexer(n.symbol)
@rule("23 Follow the surprise in earnings", "SPY")
def r23(d, late=0):
    s, i, k, j = events(d); spy = d.funds()["ret"].SPY.reindex(i).fillna(0.); A = s["ret"].sub(spy, axis=0).fillna(0.).to_numpy(); big = (s["rank"] <= 1000).to_numpy(); T = len(i); W = np.zeros(A.shape)
    ok = k + 1 < T; k, j = k[ok], j[ok]; r = A[k, j] + A[k + 1, j]; ok = big[k - 1, j]; k, j, r = k[ok], j[ok], r[ok]; o = np.argsort(k, kind="stable"); k, j, r = k[o], j[o], r[o]
    for t in range(T):
        past = r[(k + 1 < t) & (k + 1 >= t - 63)]; new = np.flatnonzero(k + 1 == t)
        if len(past) < 100 or not len(new): continue
        lo, hi = np.quantile(past, [.2, .8])
        for e in new:
            if r[e] >= hi or r[e] <= lo: W[t:t + 40, j[e]] = 1. if r[e] >= hi else -1.                # known at this close, held for 40 days from it
    long, short = W > 0, W < 0; w = pd.DataFrame(long / np.maximum(long.sum(1), 20)[:, None] - short / np.maximum(short.sum(1), 20)[:, None], i, s["close"].columns); n, c = hold(w.shift(late), s["ret"], SHARE); return n - .005 / 252 * short.any(1), c
@rule("24 Own what is about to report", "SPY")
def r24(d, late=0):
    s, i, k, j = events(d); big = (s["rank"] <= 1000).to_numpy(); W = np.zeros(big.shape, bool)
    for a, b in zip(k, j):
        if a >= 3 and big[a - 3, b]: W[a - 2:min(a + 1, len(i)), b] = True                           # bought two closes before the day, sold at the close after it
    w = pd.DataFrame(W / np.maximum(W.sum(1), 20)[:, None], i, s["close"].columns); n, c = hold(w, s["ret"], SHARE); spy = d.funds()["ret"].SPY.reindex(i).fillna(0.); h = w.sum(axis=1); t = h.diff().abs().fillna(0.) * FUND; return n - h.shift(1).fillna(0.) * spy - t, c + t

# ----------------------------------------------------------- outcome contracts

MARKET["25 Sell the unlikely"] = None
def r25(d, lo, hi):
    """Hyperliquid's outcome contracts: be the buyer of the likely side at 90 to 98 cents, in dollars by day and by event."""
    return d.q.execute(f"""select f.timestamp::date as day, coalesce(m.event, m.market) as event, sum(least(f.size, 100)) as shares,
        sum(least(f.size, 100) * (m.settle_price - f.price) - f.fee * case when f.fee_token like '+%' then f.price else 1 end * least(f.size, 100) / f.size) as usd
      from read_parquet('{d.folder}/hl/2026-0[89]-*.parquet') f join '{d.folder}/hl/markets.parquet' m using (market_id)
      where f.crossed and f.dir = 'Buy' and f.price between .90 and .98 and m.settle_price in (0, 1) and f.timestamp < m.settled_at and f.size > 0
        and f.timestamp::date between ? and ? group by 1, 2""", [lo, hi]).df()

# ------------------------------------------------------- one book of all of them

BOOK = "01 04 05 08 09 12 13 14 15 16 17 18 19 20".split()                                           # ahead on the design years; frozen in PROTOCOL.md
def together(R, C):
    """The rules in BOOK at the same risk: a tenth a year by each one's last 60 days, equal parts. Coins' weekends count on Monday. Returns what it made and what its members' trading cost it."""
    days = R["11 Own shares only at night"].index
    def wide(S):
        X = {}
        for n, s in S.items():
            if n[:2] in BOOK: s = s.dropna(); k = days.searchsorted(s.index); ok = k < len(days); X[n] = s[ok].groupby(days[k[ok]]).sum().reindex(days)
        return pd.DataFrame(X)
    X = wide(R)
    X = X.where(X.ne(0).cumsum() > 0); size = (.10 / (X.rolling(60, min_periods=60).std() * 252 ** .5)).clip(upper=5.).shift(1); Y = X * size; n = Y.notna().sum(axis=1); mean = lambda Z: Z.sum(axis=1).where(n >= 10).div(n).dropna()
    return mean(Y), mean((wide(C) * size).where(Y.notna()))
