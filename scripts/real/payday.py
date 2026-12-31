#!/usr/bin/env python3
"""A payment house on real days: how much money it saves, and how fast it is.

    scripts/real/payday.py fetch <dir>    21 days of payments, some 300 MB of download each
    scripts/real/payday.py run <dir>      every day through `laicai pay --plan`; carries on where it stopped
    scripts/real/payday.py speed <dir>    how fast the house is, in memory; wants a quiet machine
    scripts/real/payday.py report <dir>   the figures
    scripts/real/payday.py save <dir>     the same for every day, into docs/bench/payday.json

    needs the duckdb and pandas packages for Python

The payments are USDT and USDC on Ethereum (scripts/race/stablecoins.py),
in dollars and cents and in the sequence in which they happened. A house is
the accounts of a day that paid and were paid the most, and its payments
are those among them. **Nobody owed or waited for any of this.** The payers
had the money; what is measured is what the same payments would take in a
house where they can wait for one another. Addresses are numbered by size
within their day and no address leaves the script.

Rules, written before any of the twenty days was run:

- The twenty days were drawn by a seeded generator from the 22 months from
  January 2024 to October 2025. 1 and 2 June 2025 were looked at while the
  house was built and count for nothing.
- Houses of 10, 100 and 400 parties.
- Money that is made or destroyed (from or to nobody) is left out, and so
  are payments of less than a cent.
- A figure is the middle one of the twenty days, with the least and most.
"""

import collections
import concurrent.futures
import datetime
import json
import pathlib
import random
import statistics
import subprocess
import sys
import time

HERE = pathlib.Path(__file__).resolve().parent
ROOT = HERE.parent.parent
LAICAI = ROOT / "target/release/laicai"
LOOKED_AT = [datetime.date(2025, 6, d) for d in (1, 2)]
SIZES = (10, 100, 400)


def drawn():
    first, last = datetime.date(2024, 1, 1), datetime.date(2025, 10, 31)
    days = [first + datetime.timedelta(n) for n in range((last - first).days + 1)]
    days = [day for day in days if day not in (*LOOKED_AT, datetime.date(2025, 6, 3))]
    return [str(day) for day in random.Random(20261229).sample(days, 20)]


def extract(parquet, where):
    """Writes a house file and its orders for each size."""
    import duckdb

    db = duckdb.connect()
    # Of the time only the block is kept, and there is one every twelve
    # seconds or so: the second is the block's place in the day.
    db.execute(
        f"""create table pay as
            select distinct block * 100000 + log as seq, block, usdc, debit, credit, (value // 10000)::bigint as cents
            from read_parquet('{parquet}')
            where value < 9007199254740992 and value >= 10000 and debit <> credit
              and hex(debit) <> repeat('0', 40) and hex(credit) <> repeat('0', 40)"""
    )
    db.execute(
        """create table party as
           select usdc, who, row_number() over (order by sum(cents) desc, usdc, who) as id
           from (select usdc, debit as who, cents from pay union all select usdc, credit, cents from pay)
           group by usdc, who"""
    )
    first, last = db.execute("select min(block), max(block) from pay").fetchone()
    for size in SIZES:
        rows = db.execute(
            f"""select 86399 * (block - {first}) // {max(1, last - first)}, d.id, c.id, cents
                from pay join party d on d.usdc = pay.usdc and d.who = pay.debit
                         join party c on c.usdc = pay.usdc and c.who = pay.credit
                where d.id <= {size} and c.id <= {size} order by seq"""
        ).fetchall()
        date = where.name
        house = {
            "laicai_house": 1, "cell": 1, "opened": date, "assets": ["USD"],
            "parties": [{"id": n, "name": f"Account {n}"} for n in range(1, size + 1)],
        }
        (where / f"{size}.house.json").write_text(json.dumps(house))
        with open(where / f"{size}.orders.jsonl", "w") as out:
            minute = None
            for key, (second, payer, payee, cents) in enumerate(rows, 1):
                if minute != second // 60:
                    minute = second // 60
                    out.write(json.dumps({"time": f"{date} {minute // 60:02}:{minute % 60:02}"}) + "\n")
                sum_ = f"{cents // 100}.{cents % 100:02}"
                out.write(json.dumps({"pay": {"party": payer, "key": key, "to": payee, "asset": "USD", "amount": sum_}}) + "\n")
        print(date, size, len(rows), flush=True)


def fetch(root):
    for day in [*map(str, LOOKED_AT), *drawn()]:
        where = root / day
        if (where / f"{SIZES[-1]}.orders.jsonl").exists():
            continue
        parquet = where / "days" / f"{day}.parquet"
        if not parquet.exists():
            subprocess.run([sys.executable, HERE.parent / "race" / "stablecoins.py", where, "--from", day, "--days", "1"], check=True)
        extract(parquet, where)


def planned(root, day, size):
    """The plan of one day, once for each level of money."""
    done = root / day / f"{size}.plan.jsonl"
    if not done.exists():
        house, orders = root / day / f"{size}.house.json", root / day / f"{size}.orders.jsonl"
        start = time.perf_counter()
        said = subprocess.run([LAICAI, "pay", "--house", house, "--plan", orders], check=True, capture_output=True, text=True).stdout
        done.write_text(said)
        print(day, size, f"{time.perf_counter() - start:.1f} s", flush=True)
    return [json.loads(line) for line in done.read_text().splitlines()]


def run(root):
    # Nothing here is timed, so the days may run side by side.
    with concurrent.futures.ThreadPoolExecutor(4) as pool:
        for done in [pool.submit(planned, root, day, size) for day in drawn() for size in SIZES]:
            done.result()


def payments(root, day, size):
    """Payer, payee and cents, in their sequence."""
    lines = map(json.loads, open(root / day / f"{size}.orders.jsonl"))
    pays = [line["pay"] for line in lines if "pay" in line]
    return [(pay["party"], pay["to"], int(pay["amount"].replace(".", ""))) for pay in pays]


def money(pays, size, level):
    """What each party brings. Up to 100 a level is a percentage of the
    least it needs, and from there to 200 it goes on to what it takes for
    nothing to wait."""
    now, most = [0] * (size + 1), [0] * (size + 1)
    for payer, payee, cents in pays:
        now[payer] += cents
        now[payee] -= cents
        most[payer] = max(most[payer], now[payer])
    least = [max(0, n) for n in now]
    return [a * min(level, 100) // 100 + (b - a) * max(0, level - 100) // 100 for a, b in zip(least, most)]


def alone(pays, size, level):
    """What share of the value never settles if payments wait in line but
    are made one by one, never together."""
    balances, stuck = money(pays, size, level), sum(cents for *_, cents in pays)
    whole, lines = stuck, [collections.deque() for _ in range(size + 1)]
    for pay in pays:
        lines[pay[0]].append(pay)
        look = [pay[0]]
        while look:
            line = lines[look.pop()]
            while line and line[0][2] <= balances[line[0][0]]:
                payer, payee, cents = line.popleft()
                balances[payer] -= cents
                balances[payee] += cents
                stuck -= cents
                look.append(payee)
    return 100 * stuck / whole


def script(path, pays, size, level):
    """The payments for the example that times them."""
    with open(path, "w") as out:
        for party, balance in enumerate(money(pays, size, level)[1:], 1):
            out.write(f"open {party} {balance}\n")
        for n, (payer, payee, cents) in enumerate(pays):
            out.write(f"pay {n} {payer} {payee} {cents}\n")


def speed(root):
    """Everything in memory but the last, one program at a time."""
    build = ["cargo", "build", "--release", "--quiet", "-p", "laicai-gate", "--example", "releases"]
    subprocess.run(build, cwd=ROOT, check=True)
    example = ROOT / "target/release/examples/releases"
    said = lambda *args: subprocess.run([example, *args], check=True, capture_output=True, text=True).stdout.splitlines()
    rows = []
    for day in drawn():
        for size in SIZES:
            pays = payments(root, day, size)
            row = {"day": day, "size": size, "payments": len(pays)}
            # Half of the least: some of the day can settle and some cannot.
            half = root / day / f"{size}.half"
            script(half, pays, size, 50)
            first, *times = said(half, "once", "11")
            row["settles"] = int(first.split()[0])
            answered, proven = zip(*(map(int, line.split()) for line in times[1:]))
            row["answer"], row["proof"] = statistics.median(answered), statistics.median(proven)
            for level in (100, 150):
                whole = root / day / f"{size}.{level}"
                script(whole, pays, size, level)
                row[f"day at {level}"], row[f"slowest at {level}"] = map(int, said(whole, "day")[0].split())
            rows.append(row)
        print(row, flush=True)
    (root / "speed.json").write_text(json.dumps(rows))


def middle(values, form="{:,.0f}"):
    values = list(values)
    return f"{form.format(statistics.median(values))} ({form.format(min(values))} to {form.format(max(values))})"


def by_noon(level):
    """What share of a day's value had settled by noon, and what share could
    have, by any house with these payments and this money."""
    by = lambda hours: max((float(v) for h, v in hours.items() if h < "12"), default=0)
    return [100 * by(level[k]) / float(level["value"]) for k in ("settled_by_hour", "at_most_by_hour")]


def report(root):
    for size in SIZES:
        days = [planned(root, day, size) for day in drawn()]
        print(f"\n{size} parties, {middle(d[0]['settled'] for d in days)} payments")
        for at in range(len(days[0])):
            levels = [day[at] for day in days]
            money = [{k: float(v) for k, v in level["money"].items()} for level in levels]
            used = middle((100 * m["used"] / m["most"] for m in money), "{:.1f}%")
            waited = middle((level["waited_seconds"]["average"] / 60 for level in levels), "{:.0f}")
            at_once = middle((100 * level["at_once"] / level["settled"] for level in levels), "{:.1f}%")
            assert not any(level["waiting"] for level in levels)
            print(f"  {levels[0]['percent']:3}: used {used} of the most, waited {waited} minutes, at once {at_once}")
            did, could = zip(*map(by_noon, levels))
            of_that = middle((100 * a / b for a, b in zip(did, could) if b), "{:.1f}%")
            print(f"       by noon settled {middle(did, '{:.1f}%')}, could have {middle(could, '{:.1f}%')}, so {of_that} of what could")
        for percent in (0, 50):
            stuck = (alone(payments(root, day, size), size, 100 + percent) for day in drawn())
            print(f"  {percent:3}: made one by one, {middle(stuck, '{:.1f}%')} of the value never settles")
    if (root / "speed.json").exists():
        rows = json.loads((root / "speed.json").read_text())
        for size in SIZES:
            some = [row for row in rows if row["size"] == size]
            print(f"\n{size} parties: a day at once answered in {middle((r['answer'] / 1e6 for r in some), '{:.3f}')} ms, proven in {middle((r['proof'] / 1e6 for r in some), '{:.3f}')} ms")
            print(f"  that settles {middle((100 * r['settles'] / r['payments'] for r in some), '{:.1f}%')} of the payments")
            for level in (100, 150):
                a_second = middle(1e9 * r["payments"] / r[f"day at {level}"] for r in some)
                slowest = middle((r[f"slowest at {level}"] / 1e6 for r in some), "{:.2f}")
                print(f"  one after the other, money at {level}: {a_second} payments a second, the slowest {slowest} ms")


def save(root):
    """The figures of every day, for docs/bench. No account is in them."""
    keep = ("percent", "settled", "value", "at_once", "moved", "money", "brought", "waited_seconds")
    rows = [
        {
            "day": day, "size": size,
            "never_settles_one_by_one": {str(level): round(alone(payments(root, day, size), size, 100 + level), 2) for level in (0, 50)},
            "levels": [{k: level[k] for k in keep} | {"by_noon": dict(zip(("settled", "could"), (round(s, 2) for s in by_noon(level))))} for level in planned(root, day, size)],
        }
        for day in drawn() for size in SIZES
    ]
    speeds = json.loads((root / "speed.json").read_text())
    lines = lambda some: ",\n".join(json.dumps(row) for row in some)
    out = ROOT / "docs/bench/payday.json"
    out.write_text(f'{{"days": [\n{lines(rows)}\n], "speed": [\n{lines(speeds)}\n]}}\n')


if __name__ == "__main__":
    what, root = sys.argv[1], pathlib.Path(sys.argv[2]).resolve()
    root.mkdir(parents=True, exist_ok=True)
    {"fetch": fetch, "run": run, "speed": speed, "report": report, "save": save}[what](root)
