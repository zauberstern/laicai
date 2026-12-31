#!/usr/bin/env python3
"""How far slow orders move a real market, to say what to give `laicai gym --impact`.

    scripts/real/slow_orders.py fetch <dir>    November and December 2026, 1 GB of download
    scripts/real/slow_orders.py run <dir>      into docs/bench/slow-orders.json, about a minute

    needs the duckdb, numpy and pandas packages for Python

On Hyperliquid somebody with a lot to trade can have the venue do it in small
parts, one every thirty seconds, and says so in public. Hydromancer's record
(CC BY 4.0) links the parts, so the whole order is known, with who gave it left
unread. That is rare: elsewhere one sees the parts and guesses at the order.

Rules, written before any figure was seen:

- An order counts if it is in a perpetual contract, on one side only, took ten
  minutes or more, traded in at least ten of them, and came to at least a
  hundred-thousandth of what the market traded in the 24 hours before.
- Prices are the last of each minute. The move is from the minute before the
  first part to the minute of the last, and up for a buyer counts as positive.
  It is told in days' volatility: the root of the sum of squared five-minute
  moves over the 24 hours before.
- A market counts for an order if 1,200 of the 1,440 minutes before it had a
  trade. Moves beyond ten days' volatility are cut to ten.
- November gives the curve, move = factor * share ^ exponent, put through the
  means of twelve sizes, each weighed by how sure it is. December, which had no
  part in it, says how good the curve is. Intervals are over whole days drawn
  again 1,000 times.
- The same length of time before the order says what the price was doing
  anyway, and 1, 2 and 5 times the length after it what stays.
"""

import concurrent.futures
import datetime
import json
import pathlib
import sys
import urllib.request

ROOT = pathlib.Path(__file__).resolve().parents[2]
SOURCE = "https://huggingface.co/datasets/Hydromancer/hyperliquid-reservoir/resolve/07a48ec02af27c28c2927c880fed2dde40cf29c9"
FIRST, LAST = datetime.date(2026, 10, 31), datetime.date(2026, 12, 20)
LEAST, SIZES, DRAWS = 1e-5, 12, 1_000
AFTER = (1, 2, 5)


def fetch(to):
    to.mkdir(parents=True, exist_ok=True)
    days = [FIRST + datetime.timedelta(n) for n in range((LAST - FIRST).days + 1)]
    names = [f"twap_fills/twap_fills_2026-{month}.parquet" for month in (11, 12)]
    names += [f"candles_1m/candles_1m_{day}.parquet" for day in days]

    def one(name):
        path = to / pathlib.Path(name).name
        if not path.exists():
            part = path.with_suffix(".part")
            urllib.request.urlretrieve(f"{SOURCE}/{name}", part)
            part.rename(path)

    with concurrent.futures.ThreadPoolExecutor(8) as pool:
        list(pool.map(one, names))


def orders(at):
    """Every order that counts, by what it was and what the price did."""
    import duckdb
    import numpy as np

    db = duckdb.connect()
    db.execute("set timezone = 'UTC'")
    whole = db.execute(
        f"""select coin, min(epoch(timestamp))::bigint // 60 began, max(epoch(timestamp))::bigint // 60 ended,
                   any_value(side) side, sum(size)::double size
            from read_parquet('{at}/twap_fills_*.parquet') where asset_class = 'perp'
            group by twap_id, coin
            having count(distinct side) = 1 and count(distinct epoch(timestamp)::bigint // 60) >= 10
               and max(epoch(timestamp)) - min(epoch(timestamp)) >= 600"""
    ).df()
    bars = db.execute(
        f"""select coin, epoch(minute)::bigint // 60 as minute, close::double as close, volume::double as volume
            from read_parquet('{at}/candles_1m_*.parquet')
            where coin in (select distinct coin from read_parquet('{at}/twap_fills_*.parquet') where asset_class = 'perp')
            order by coin, minute"""
    ).df()
    zero = int(datetime.datetime(FIRST.year, FIRST.month, FIRST.day, tzinfo=datetime.timezone.utc).timestamp()) // 60
    length = ((LAST - FIRST).days + 1) * 1440
    out, by_coin = [], dict(tuple(bars.groupby("coin")))
    for coin, some in whole.groupby("coin"):
        if coin not in by_coin:
            continue
        bar = by_coin[coin]
        minute = bar["minute"].to_numpy() - zero
        there = np.zeros(length)
        there[minute] = 1
        volume = np.zeros(length)
        volume[minute] = bar["volume"]
        # The last price known at every minute.
        latest = np.full(length, -1)
        latest[minute] = np.arange(len(minute))
        latest = np.maximum.accumulate(latest)
        price = np.where(latest >= 0, np.log(bar["close"].to_numpy())[latest], np.nan)
        fives = np.zeros(length)
        fives[5:] = np.nan_to_num(price[5:] - price[:-5]) ** 2 / 5  # every minute's five, overlapping
        sums = [np.concatenate([[0], np.cumsum(x)]) for x in (there, volume, fives)]
        for row in some.itertuples():
            a, b = row.began - zero, row.ended - zero
            long = b - a + 1
            if a < 1440 or b >= length:
                continue
            busy, traded, moved = (float(s[a] - s[a - 1440]) for s in sums)
            if busy < 1200 or traded <= 0 or moved <= 0 or row.size / traded < LEAST:
                continue
            sign = 1 if row.side == "buy" else -1
            to = lambda m: float(np.clip(sign * (price[m] - price[a - 1]) / moved**0.5, -10, 10)) if m < length else np.nan
            before = -to(a - 1 - long) if a - 1 - long >= 0 else np.nan
            out.append((coin, a // 1440, long, row.size / traded, to(b), before, *(to(b + n * long) for n in AFTER)))
    return np.array([o[1:] for o in out]), np.array([o[0] for o in out]), whole["side"].unique()


def curve(share, move, edges):
    """Factor and exponent through the means of each size."""
    import numpy as np

    where = np.clip(np.digitize(share, edges) - 1, 0, len(edges) - 2)
    points = []
    for n in range(len(edges) - 1):
        some = where == n
        if some.sum() > 30:
            points.append((np.exp(np.log(share[some]).mean()), move[some].mean(), move[some].std() / some.sum() ** 0.5, int(some.sum())))
    x, y, off, _ = map(np.array, zip(*points))
    best = None
    for exponent in np.arange(0, 1.5001, 0.01):
        shape = x**exponent / off
        factor = (shape * y / off).sum() / (shape * shape).sum()
        miss = (((y - factor * x**exponent) / off) ** 2).sum()
        if best is None or miss < best[0]:
            best = (miss, factor, exponent)
    half = x**0.5 / off
    return best[1], best[2], (half * y / off).sum() / (half * half).sum(), points


def run(at):
    import numpy as np

    rows, coins, sides = orders(at)
    assert set(sides) == {"buy", "sell"}, sides
    day, long, share, move = rows[:, 0], rows[:, 1], rows[:, 2], rows[:, 3]
    first = day <= 30  # day 0 is 31 October
    # Few orders are very large. Those above the 99.5th percentile share a size.
    edges = np.append(np.geomspace(LEAST, np.quantile(share[first], 0.995), SIZES), np.inf)
    factor, exponent, at_half, points = curve(share[first], move[first], edges)
    draw, drawn = np.random.default_rng(1), []
    november = np.unique(day[first])
    of_day = {d: np.flatnonzero(first & (day == d)) for d in november}
    for _ in range(DRAWS):
        some = np.concatenate([of_day[d] for d in draw.choice(november, len(november))])
        drawn.append(curve(share[some], move[some], edges)[:3])
    low, high = np.quantile(np.array(drawn), [0.025, 0.975], axis=0)
    later = ~first
    _, _, half_later, tested = curve(share[later], move[later], edges)
    ends = np.isfinite(rows[:, 4:]).all(axis=1)
    large = ends & (share > 1e-3)
    told = {
        "orders": {"november": int(first.sum()), "december": int(later.sum()), "contracts": len(set(coins))},
        "minutes, middle": float(np.median(long)),
        "curve": {"factor": factor, "exponent": exponent, "factor_low_high": [low[0], high[0]], "exponent_low_high": [low[1], high[1]],
                  "factor_if_a_square_root": at_half, "its_low_high": [low[2], high[2]], "december": half_later},
        "november": [dict(zip(("share", "move", "give_or_take", "orders"), p)) for p in points],
        "december": [dict(zip(("share", "move", "give_or_take", "orders"), p), said=factor * p[0] ** exponent) for p in tested],
        "larger than a thousandth": {
            "orders": int(large.sum()), "before": rows[large, 4].mean(), "at the end": move[large].mean(),
            **{f"after {n} times as long": rows[large, 5 + i].mean() for i, n in enumerate(AFTER)},
            "give or take": move[large].std() / large.sum() ** 0.5,
        },
    }
    plain = json.loads(json.dumps(told, default=float), parse_float=lambda x: float(f"{float(x):.4g}"))
    (ROOT / "docs/bench/slow-orders.json").write_text(json.dumps(plain, indent=1) + "\n")
    print(json.dumps(plain, indent=1))


if __name__ == "__main__":
    {"fetch": fetch, "run": run}[sys.argv[1]](pathlib.Path(sys.argv[2]).resolve())
