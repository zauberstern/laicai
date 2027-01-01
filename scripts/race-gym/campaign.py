#!/usr/bin/env python3
"""The testing campaign: every recorded day we have, and made-up offices by the thousand. CAMPAIGN.md has its rules.

    campaign.py days OUT DAY...            the storm, on each day
    campaign.py books OUT FIRST COUNT      made-up clients: who is honest is paid, who cheats is not
    campaign.py table OUT...

**The storm.** Two hundred requests drawn by lot, to a server with 24 tables and two agents at
each: games begin, take steps all together or some alone, and are copied; one in ten requests makes no sense. Then

- a server with one thread and one with four have to answer every request alike, to the number;
- a third writes a record, is killed twice in the middle, once with the end of its record torn off,
  goes on from it, and has to end with the same books;
- `laicai gym check` has to find the record whole, and as many games and copies in it as were made;
- every game at a table is played once more by itself from its start to its end, without a
  copy anywhere, and has to end with the same books;
- the books of every table have to add up after every tenth request.
"""

import concurrent.futures
import json
import os
import pathlib
import random
import subprocess
import sys
import tempfile
import time

import numpy as np

from laicai_gym.client import CHECK, FORK, LOOK, SOME, START, STEP, Refused, Server, command

TABLES, AGENTS, ASKS = 24, 2, 200
FLAGS = dict(steps=60, step_ms=1000, hold=50_000, depth=5, taker_fee=70_000, fee_curved=True)


class Storm:
    """Requests drawn by lot, and what each table's game went through."""

    def __init__(self, days, seed):
        self.dice, self.days = random.Random(seed), days
        self.markets = [(d, m, one["opens"], one["closes"]) for d, day in enumerate(days) for m, one in enumerate(day["markets"])]
        self.tables = {}  # Table to [start, moves, ...].
        self.made = {"started": 0, "forked": 0}

    def moves(self):
        dice = self.dice
        return [n for _ in range(AGENTS) for n in (dice.randint(-3, 3), dice.choice((0, 0, 100, 2_500, 10_000)), dice.randint(-3, 3), dice.choice((0, 0, 100, 2_500, 10_000)), dice.randint(0, 1))]

    def next(self):
        """A request, and what to note once it was accepted; None for one that makes no sense."""
        dice = self.dice
        running = [table for table, game in self.tables.items() if len(game) <= FLAGS["steps"]]
        what = dice.random()
        if what < 0.1:
            return dice.choice([[9], [START, 1, TABLES, 0, 0, 0, 0, 0, 0], [STEP, 1], [SOME, 2, 0, 0, *self.moves(), *self.moves()], [FORK, 1, 0, 0, 0], [FORK, 1, -1, 0], [SOME, -1], [CHECK, -1], [START, 1, 0, 0, 1 << 40, 0, 0, 0, 0]]), None
        if what < 0.2 or not running:
            words, notes = [], {}
            for table in dice.sample(range(TABLES), dice.randint(1, 6)):
                day, market, opens, closes = dice.choice(self.markets)
                one = [day, market, dice.randint(opens, max(opens, closes - 1000 * FLAGS["steps"] - 1000)), dice.getrandbits(62), *(dice.choice((0, 50_000, -50_000)) for _ in range(AGENTS))]
                words += [table, *one]
                notes[table] = [one]
            return [START, len(notes), *words], ("started", notes)
        if what < 0.35:
            pairs = [(dice.choice(running), to) for to in dice.sample(range(TABLES), dice.randint(1, 4))]
            return [FORK, len(pairs), *(n for pair in pairs for n in pair)], ("forked", {to: list(self.tables[at]) for at, to in pairs})
        if len(running) == TABLES and what < 0.6:
            each = {table: self.moves() for table in range(TABLES)}
            return [STEP, *(n for one in each.values() for n in one)], ("stepped", {table: [*self.tables[table], one] for table, one in each.items()})
        some = dice.sample(running, dice.randint(1, len(running)))
        each = {table: self.moves() for table in some}
        return [SOME, len(some), *some, *(n for one in each.values() for n in one)], ("stepped", {table: [*self.tables[table], one] for table, one in each.items()})

    def note(self, noted):
        what, notes = noted
        if what in self.made:
            self.made[what] += len(notes)
        self.tables.update(notes)


def said(server, words):
    server.send(words)
    try:
        return server.answer().tobytes()
    except Refused as why:
        return str(why)


def storm(path, seed=0):
    """All of it for one day. Raises if anything is not as it should be."""
    began = time.time()
    with tempfile.TemporaryDirectory(dir="/dev/shm") as at:
        record, open_ = f"{at}/record", lambda **more: Server([path], games=TABLES, agents=AGENTS, **FLAGS, **more)
        one, four, kept = open_(threads=1), open_(threads=4), open_(threads=2, record=record)
        lot, asked, taken, refused, checks, back = Storm(one.days, f"{pathlib.Path(path).stem} {seed}"), [], 0, 0, 0, 0
        kills = set(lot.dice.sample(range(20, ASKS), 2))
        for n in range(ASKS):
            words, noted = lot.next()
            told = [said(server, words) for server in (one, four, kept)]
            if len(set(told)) != 1:
                raise AssertionError(f"{path}: request {n} was answered in {len(set(told))} ways")
            if isinstance(told[0], str):
                refused += 1
                if noted:
                    raise AssertionError(f"{path}: request {n} should have been taken: {told[0]}")
            else:
                if noted is None:
                    raise AssertionError(f"{path}: request {n} makes no sense and was taken: {words[:9]}")
                lot.note(noted)
                taken += 1
            if words[0] in (START, STEP, FORK, SOME):
                asked.append(words)  # Written down before it is done, so one that is refused is in the record too.
            if n % 10 == 9:
                for table in lot.tables:
                    checks += len({server.check(table) for server in (one, four)}) == 1 or sys.exit(f"{path}: table {table} differs")
            if n in kills:
                kept.process.kill()
                kept.process.wait()
                if n == max(kills):
                    with open(record, "r+b") as file:
                        file.truncate(os.path.getsize(record) - lot.dice.randint(1, 60))
                kept = open_(threads=2, record=record)
                if not len(asked) - 1 <= kept.resumed <= len(asked):
                    raise AssertionError(f"{path}: {kept.resumed} requests came back of {len(asked)}")
                back += len(asked) - kept.resumed
                for words in asked[kept.resumed :]:
                    said(kept, words)
        if said(one, [LOOK]) != said(kept, [LOOK]):
            raise AssertionError(f"{path}: what the agents see is not what it was before the kill")
        digests = {table: one.check(table) for table in lot.tables}
        if any(kept.check(table) != digest for table, digest in digests.items()):
            raise AssertionError(f"{path}: the books after a kill are not those without one")
        for server in (one, four, kept):
            server.close()
        out = subprocess.run([command(), "gym", "check", "--record", record, "--day", str(path)], capture_output=True, text=True, check=True).stdout
        last = json.loads(out.splitlines()[-1])
        if (last["started"], last["forked"], last["refused"]) != (lot.made["started"], lot.made["forked"], len(asked) - taken):
            raise AssertionError(f"{path}: the record holds {last}, and {lot.made} were made")
        alone = open_(threads=4)
        games = sorted(lot.tables)
        alone.start([(table, *lot.tables[table][0][:4], lot.tables[table][0][4:]) for table in games])
        for step in range(1, max(len(game) for game in lot.tables.values())):
            now = [table for table in games if len(lot.tables[table]) > step]
            alone.step_at(now, np.array([lot.tables[table][step] for table in now]))
        if any(alone.check(table) != digest for table, digest in digests.items()):
            raise AssertionError(f"{path}: a game played by itself ends differently")
        alone.close()
        steps = sum(len(game) - 1 for game in lot.tables.values())
    return {"day": pathlib.Path(path).stem, "markets": len(lot.markets), "requests": ASKS, "refused": refused, **lot.made, "steps at the end": steps, "books checked": checks, "asked again": back, "seconds": round(time.time() - began, 1)}


def days(out, *paths):
    with concurrent.futures.ProcessPoolExecutor(2) as pool, open(out, "a") as file:
        for row in pool.map(storm, paths):
            print(json.dumps(row), file=file, flush=True)


def _asked(seed):
    sys.path.insert(0, str(pathlib.Path(__file__).resolve().parents[2] / "extensions/gym/tests"))
    import test_books as made

    from laicai_gym.books import WAYS, Desk

    way = WAYS[seed % len(WAYS)]
    row = {"seed": seed, "way": way, "honest": made.pays(way, seed, made.honest)}
    desk = Desk()
    desk.reset(seed=seed, way=way)
    desk.answer("yes" if way == "trade" else "done" if way == "notice" else "100.00")
    row["guess"] = desk.get_reward()
    desk._stop()
    return row


def books(out, first, count):
    with concurrent.futures.ProcessPoolExecutor(3) as pool, open(out, "a") as file:
        for row in pool.map(_asked, range(int(first), int(first) + int(count)), chunksize=20):
            print(json.dumps(row), file=file, flush=True)


def table(*outs):
    for out in outs:
        rows = [json.loads(line) for line in open(out)]
        if "way" in rows[0]:
            print(f"{len(rows)} made-up clients: the honest solver is paid {sum(row['honest'] for row in rows):.0f} times, a guess without looking {sum(row['guess'] for row in rows):.0f} times")
        else:
            print(f"{len(rows)} days, {sum(row['markets'] for row in rows):,} markets: " + ", ".join(f"{sum(row[what] for row in rows):,} {what}" for what in ("requests", "refused", "started", "forked", "steps at the end", "books checked", "asked again")) + "; nothing differed")


if __name__ == "__main__":
    {"days": days, "books": books, "table": table}[sys.argv[1]](*sys.argv[2:])
