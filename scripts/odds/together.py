#!/usr/bin/env python3
"""Do the prices of bets that belong together contradict each other?

    scripts/odds/together.py fetch <dir>    62 days, some 600 MB
    scripts/odds/together.py run <dir>      every minute through `laicai odds`, into docs/bench/together.json

    needs the duckdb and pandas packages for Python

The books are Hydromancer's of Hyperliquid's outcome markets (CC BY 4.0), the
best twenty prices of every market each minute. Which bets belong together, and
how each ended, is from Ironflow's registry (CC BY-NC 4.0), of which nothing is
kept but sums.

Rules, written before any price was looked at but those of one minute:

- 1 August to 1 October 2026, every day and every minute.
- What is said of the bets is what the venue's own words say, no more:
  buckets of a price that leave no gap: exactly one is won; the outcomes of one
  match, tournament or decision, of which "other" is not traded: at most one;
  the same price at the same second above two marks, by the same measure: if
  above the higher, then above the lower. YES and NO are one book there.
- Once without a fee and once with 0.2% on every order. The venue took at most
  0.16% on the one day looked at (6 September).
- A contradiction that stands for several minutes in a row counts once, with
  what it was worth in its first minute.
- The claim is that the orders gain whatever happens. So every one is held
  against how its bets did end, where that is known.

A minute's picture is no proof that anybody would have been in time.
"""

import concurrent.futures
import datetime
import json
import multiprocessing
import pathlib
import re
import statistics
import subprocess
import sys
import urllib.request

ROOT = pathlib.Path(__file__).resolve().parents[2]
LAICAI = ROOT / "target/release/laicai"
HF = "https://huggingface.co/datasets"
BOOKS = f"{HF}/Hydromancer/hyperliquid-reservoir/resolve/07a48ec02af27c28c2927c880fed2dde40cf29c9/orderbooks_outcome"
BETS = f"{HF}/ironflow/hyperliquid-outcomes/resolve/main/data/markets.parquet"
DAYS = [str(datetime.date(2026, 8, 1) + datetime.timedelta(n)) for n in range(62)]
FEES = (0, 2_000)


def fetch(to):
    to.mkdir(parents=True, exist_ok=True)

    def one(url, path):
        if not path.exists():
            part = path.with_suffix(".part")
            urllib.request.urlretrieve(url, part)
            part.rename(path)

    jobs = [(BETS, to / "bets.parquet")]
    jobs += [(f"{BOOKS}/orderbooks_outcome_{day}.parquet", to / f"{day}.parquet") for day in DAYS]
    with concurrent.futures.ThreadPoolExecutor(4) as pool:
        list(pool.map(lambda job: one(*job), jobs))


def said(at):
    """What the venue says of which coins, and how each ended."""
    import duckdb

    rows = duckdb.sql(
        f"""select coin, kind, question_id, description, question_description, settle_price
            from '{at}/bets.parquet' where side_index = 0 order by outcome_id"""
    ).fetchall()
    ended = {coin: price for coin, *_, price in rows if price in (0, 1)}
    says, kinds, questions, marks = [], [], {}, {}
    for coin, kind, question, words, asked, _ in rows:
        words = words or ""
        if question is not None and words != "other":
            questions.setdefault((question, kind, asked), []).append(coin)
        elif kind in ("binaryPrice", "priceBinary"):
            # The mark is the one thing in which they may differ.
            mark = re.search(r"(?:^|\|)(?:threshold|targetPrice):([0-9.]+)", words)
            if mark:
                same = words.replace(mark.group(0), "")
                marks.setdefault(same, []).append((float(mark.group(1)), coin))
    for (_, kind, asked), coins in questions.items():
        buckets = 0
        if kind == "priceBucket":
            buckets = len(re.search(r"priceThresholds:([0-9.,]+)", asked).group(1).split(",")) + 1
        whole = len(coins) == buckets
        if len(coins) > 1:
            says.append({"exactly_one" if whole else "at_most_one": coins})
            kinds.append("price buckets" if whole else "one question")
    for ladder in marks.values():
        ladder.sort()
        for (low, lower), (high, higher) in zip(ladder, ladder[1:]):
            if low < high:
                says.append({"if": higher, "then": lower})
                kinds.append("two marks")
    return says, kinds, ended


def book(at, day, coins):
    """One day as `laicai odds` reads it."""
    import duckdb

    db = duckdb.connect()
    db.execute("set threads = 1")
    db.execute("create table wanted (coin varchar)")
    db.executemany("insert into wanted values (?)", [[c] for c in sorted(coins)])
    rows = db.execute(
        f"""select strftime(date_trunc('minute', time), '%Y-%m-%d %H:%M') at_minute, coin, bids, asks
            from '{at}/{day}.parquet' join wanted using (coin) order by at_minute, coin"""
    )
    now, seen = None, set()
    side = lambda levels: [[l["px"], l["sz"]] for l in levels or [] if float(l["sz"]) > 0 and 0 < float(l["px"]) <= 1]
    while some := rows.fetchmany(10_000):
        for minute, coin, bids, asks in some:
            if minute != now:
                now, seen = minute, set()
                yield json.dumps({"at": minute})
            if coin not in seen:
                seen.add(coin)
                yield json.dumps({"bet": coin, "bids": side(bids), "asks": side(asks)})


def one_day(at, day):
    says, _, _ = said(at)
    coins = set()
    for one in says:
        coins.update([one["if"], one["then"]] if "if" in one else next(iter(one.values())))
    work = at / "work"
    work.mkdir(exist_ok=True)
    (work / f"{day}.says").write_text("".join(json.dumps(one) + "\n" for one in says))
    lines, seen = 0, {}
    with (work / f"{day}.book").open("w") as out:
        for line in book(at, day, coins):
            out.write(line + "\n")
            lines += 1
            if '"bet"' in line[:7]:
                coin = json.loads(line)["bet"]
                seen[coin] = seen.get(coin, 0) + 1
    found = {}
    for fee in FEES:
        ran = subprocess.run(
            [LAICAI, "odds", "--book", work / f"{day}.book", "--says", work / f"{day}.says", "--fee", str(fee)],
            capture_output=True, text=True,
        )
        if ran.returncode:
            sys.exit(f"{day}: {ran.stderr}")
        found[fee] = [json.loads(line) for line in ran.stdout.splitlines()]
    (work / f"{day}.book").unlink(), (work / f"{day}.says").unlink()
    return day, lines, seen, found


def run(at):
    says, kinds, ended = said(at)
    out = {"said": {k: kinds.count(k) for k in sorted(set(kinds))}, "books": 0, "minutes": 0, "fees": {}}
    # Not forked: DuckDB has threads by now, and they would not come along.
    fresh = multiprocessing.get_context("spawn")
    with concurrent.futures.ProcessPoolExecutor(4, mp_context=fresh) as pool:
        days = list(pool.map(one_day, [at] * len(DAYS), DAYS))
    out["books"] = sum(sum(seen.values()) for _, _, seen, _ in days)
    out["minutes"] = sum(found[FEES[0]][-1]["moments"] for *_, found in days)
    for fee in FEES:
        last, times = {}, []
        for _, _, _, found in days:
            for one in found[fee][:-1]:
                minute = int(datetime.datetime.fromisoformat(one["at"] + "+00:00").timestamp()) // 60
                key = (tuple(one["says"]), one["orders"][0]["do"], one["orders"][-1]["bet"])
                if key in last and last[key][0] == minute - 1:
                    last[key][0] = minute
                    last[key][1]["minutes"] += 1
                    continue
                kind = kinds[one["says"][0] - 1]
                paid = sum(float(o["money"]) for o in one["orders"] if o["do"] == "buy")
                bets = [o["bet"] for o in one["orders"]]
                came = None
                if all(b in ended for b in bets):
                    came = sum(
                        (1 if o["do"] == "buy" else -1) * (ended[o["bet"]] * float(o["units"]) - float(o["money"]))
                        for o in one["orders"]
                    )
                time = {"kind": kind, "gain": float(one["gain"]), "minutes": 1, "paid": paid, "came_to": came}
                last[key] = [minute, time]
                times.append(time)
        by_kind = {}
        for kind in sorted(set(kinds)):
            of = [t for t in times if t["kind"] == kind]
            known = [t for t in of if t["came_to"] is not None]
            by_kind[kind] = {
                "times": len(of),
                "minutes": sum(t["minutes"] for t in of),
                "one_minute_only": sum(t["minutes"] == 1 for t in of),
                "dollars_in_all": round(sum(t["gain"] for t in of), 2),
                "dollars_in_the_middle": round(statistics.median([t["gain"] for t in of]), 4) if of else None,
                "dollars_at_most": round(max((t["gain"] for t in of), default=0), 2),
                "ended_known": len(known),
                "ended_worse_than_promised": sum(t["came_to"] < t["gain"] - 1e-4 for t in known),
            }
        out["fees"][str(fee)] = by_kind
    print(json.dumps(out, indent=1))
    (ROOT / "docs/bench/together.json").write_text(json.dumps(out, indent=1) + "\n")


if __name__ == "__main__":
    if len(sys.argv) != 3 or sys.argv[1] not in ("fetch", "run"):
        sys.exit(__doc__)
    {"fetch": fetch, "run": run}[sys.argv[1]](pathlib.Path(sys.argv[2]))
