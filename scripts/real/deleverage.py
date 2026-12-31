#!/usr/bin/env python3
"""Who a venue cut when accounts could not pay, and whom `laicai deleverage` would have.

    scripts/real/deleverage.py fetch <dir>    three events, some 2 GB of download
    scripts/real/deleverage.py run <dir>      each through the binary, into docs/bench/deleverage.json

    needs the duckdb and pandas packages for Python

The record is Hydromancer's of Hyperliquid (CC BY 4.0): every cut there was
(`adl`), every fill, and what everybody held and was worth on some days.

Rules, written before any event was run:

- An event is all cuts of one contract at one moment. Those of 500,000 dollars
  or more count, if the record has everybody's holdings at most two days
  before. There are three.
- What an account held is known: from the last fill before the event, from the
  cut itself, or from the snapshot if it did not trade in between.
- What it was worth is not. It is what the snapshot says, plus what this one
  contract made or lost since. Money moved in or out and gains on other
  contracts are missed. Whoever comes to less than a dollar is left out, and so
  is what the venue cut of theirs; how much that is, is said.
- Both sides are asked to cut the same number of units. Afterwards the price
  goes to the worst it reached against those accounts in the next 24 hours, and
  what they could then not pay is added up. Nobody is assumed to trade.

What the venue knew and we do not: margins set aside for one contract, and what
an account was worth that minute. So this compares two rules on one estimate
of the books. It is no audit of the venue. No address leaves the script.
"""

import json
import pathlib
import subprocess
import sys
import urllib.request

ROOT = pathlib.Path(__file__).resolve().parents[2]
LAICAI = ROOT / "target/release/laicai"
SOURCE = "https://huggingface.co/datasets/Hydromancer/hyperliquid-reservoir/resolve/07a48ec02af27c28c2927c880fed2dde40cf29c9"
# Contract, venue, moment (UTC), snapshot, days of fills, days of prices.
EVENTS = [
    ("XPL", "hyperliquid", "2026-04-02 21:10:58.538", "2026-04-01", ["2026-04-01", "2026-04-02"], ["2026-04-02", "2026-04-03"]),
    ("xyz:CL", "xyz", "2026-03-01 23:02:10.515", "2026-03-01", ["2026-03-01"], ["2026-03-01", "2026-03-02"]),
    ("xyz:EWY", "xyz", "2026-12-15 01:05:26.849", "2026-12-14", ["2026-12-14", "2026-12-15"], ["2026-12-15", "2026-12-16"]),
]


def files():
    yield "adl/adl_all.parquet"
    for _, dex, _, snapshot, fills, prices in EVENTS:
        yield f"snapshots/positions_{snapshot}.parquet"
        yield f"snapshots/account_values_{snapshot}.parquet"
        for day in fills:
            yield f"fills_perp/{dex}/fills_perp_{dex}_{day}.parquet"
        for day in prices:
            yield f"candles_1m/candles_1m_{day}.parquet"


def fetch(to):
    to.mkdir(parents=True, exist_ok=True)
    for name in sorted(set(files())):
        path = to / pathlib.Path(name).name
        if not path.exists():
            part = path.with_suffix(".part")
            urllib.request.urlretrieve(f"{SOURCE}/{name}", part)
            part.rename(path)
            print(path.name, path.stat().st_size, flush=True)


def book(db, at, event):
    """Everybody on the side that was cut: held, cut, worth."""
    coin, dex, when, snapshot, fills, prices = event
    those = ", ".join(f"'{at}/fills_perp_{dex}_{day}.parquet'" for day in fills)
    db.execute("set timezone = 'UTC'")
    db.execute(
        f"""create or replace table adl as
            select address, any_value(side) side, max(abs(start_position))::double had, sum(size)::double cut, max(price)::double price
            from '{at}/adl_all.parquet' where coin = '{coin}' and timestamp = '{when}+00' group by address"""
    )
    side, price = db.sql("select any_value(side), max(price) from adl").fetchall()[0]
    assert db.sql("select count(distinct side) from adl").fetchall()[0][0] == 1
    # Shorts are closed by buying.
    sign = -1 if side == "buy" else 1
    db.execute(
        f"""create or replace table fill as
            select address, timestamp, start_position::double start,
                   (case when side = 'buy' then size else -size end)::double signed, price::double price, file_row_number
            from read_parquet([{those}], file_row_number = true)
            where coin = '{coin}' and timestamp < '{when}+00'"""
    )
    db.execute(
        f"""create or replace table then_held as
            select user address, size::double size, (notional / abs(size))::double price, account_value::double worth
            from '{at}/positions_{snapshot}.parquet' where market = '{coin}' and size <> 0"""
    )
    # The record keeps fills of one moment in their sequence.
    db.execute(
        """create or replace table last_held as
           select address, arg_max(start + signed, (timestamp, file_row_number)) size from fill group by address"""
    )
    db.execute(
        f"""create or replace table flow as
            select address, sum(signed * price) paid from fill group by address"""
    )
    db.execute(
        f"""create or replace table value as
            select user address, sum(account_value)::double worth
            from '{at}/account_values_{snapshot}.parquet' where dex = '{dex}' group by user"""
    )
    return sign, price, db.sql(
        f"""select coalesce(a.had, abs(coalesce(l.size, t.size))) held, coalesce(a.cut, 0) cut,
                   coalesce(v.worth, t.worth, 0) + coalesce(coalesce({sign} * a.had, l.size, t.size) * {price}, 0)
                     - coalesce(t.size * t.price, 0) - coalesce(f.paid, 0) worth
            from (select address from adl union select address from last_held union select address from then_held) x
            left join adl a using (address) left join last_held l using (address) left join then_held t using (address)
            left join flow f using (address) left join value v using (address)
            where a.address is not null or {sign} * coalesce(l.size, t.size) > 1e-9
            order by held desc, worth"""
    ).df()


def laicai(*args):
    ran = subprocess.run([LAICAI, "deleverage", *map(str, args)], capture_output=True, text=True)
    if ran.returncode:
        sys.exit(f"laicai: {ran.stderr}")
    return [json.loads(line) for line in ran.stdout.splitlines()]


def run(at):
    import duckdb

    db = duckdb.connect()
    out = []
    for event in EVENTS:
        coin, _, when, _, _, prices = event
        sign, price, all_of = book(db, at, event)
        known = all_of[all_of.worth >= 1]
        left_out = 1 - known.cut.sum() / all_of.cut.sum()
        those = ", ".join(f"'{at}/candles_1m_{day}.parquet'" for day in prices)
        extreme = "max(high)" if sign < 0 else "min(low)"
        worst = db.sql(
            f"""select {extreme}::double from read_parquet([{those}])
                where coin = '{coin}' and minute > '{when}+00' and minute <= '{when}+00'::timestamptz + interval 1 day"""
        ).fetchall()[0][0]
        against = max(sign * (price - worst), 0)
        positions, plan = at / "positions.jsonl", at / "plan.jsonl"
        with positions.open("w") as p, plan.open("w") as q:
            for n, (held, cut, worth) in enumerate(known[["held", "cut", "worth"]].itertuples(index=False)):
                p.write(json.dumps({"account": str(n), "units": f"{held:.6f}", "worth": f"{worth:.2f}"}) + "\n")
                if cut:
                    q.write(json.dumps({"account": str(n), "cut": f"{cut:.6f}"}) + "\n")
        micro = sum(round(c * 1e6) for c in known.cut)
        args = [positions, "--cut", f"{micro // 10**6}.{micro % 10**6:06}", "--price", f"{price:.10f}"]
        if against > 0:
            args += ["--against", f"{against:.10f}"]
        venue, by_leverage = laicai(*args, "--check", plan)
        rows = [venue, by_leverage]
        if against > 0:
            rows.append(laicai(*args, "--even")[-1])
        venue.pop("keeps_too_much", None), venue.pop("before", None)
        out.append(
            {
                "contract": coin, "at": when, "price": price, "worst_within_a_day": worst,
                "accounts": len(all_of), "without_worth": len(all_of) - len(known),
                "part_of_the_cut_left_out": round(float(left_out), 4), "dollars_cut": round(micro / 1e6 * price),
                "came_to": rows,
            }
        )
        print(json.dumps(out[-1], indent=1))
        positions.unlink(), plan.unlink()
    (ROOT / "docs/bench/deleverage.json").write_text(json.dumps(out, indent=1) + "\n")


if __name__ == "__main__":
    if len(sys.argv) != 3 or sys.argv[1] not in ("fetch", "run"):
        sys.exit(__doc__)
    {"fetch": fetch, "run": run}[sys.argv[1]](pathlib.Path(sys.argv[2]))
