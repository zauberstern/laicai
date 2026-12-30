#!/usr/bin/env python3
"""`laicai pair` against taking the nearest line that is free, where the truth is known.

    scripts/race/pairing.py <laicai> [--months 40] [--seed 1]

Every month is invented: 300 lines of a book among forty payees, each on
the statement up to four days later in the bank's words. Those keep all of
the payee's name, or its beginning, or nothing of it, a third each. One line in twenty is on
one side only, and one payment in thirty went out together with the next
one of its day. In the `repeating` months every amount is one of eight, as
rents, salaries and fees are; in the `varied` ones amounts hardly repeat.

The others take the lines of the statement in turn. `nearest` gives each
the free line of its amount that is fewest days away; `nearest, then words`
prefers among those the one with the most words in common, and `words,
then nearest` the other way round. They have the same window of days.
Right is a pair that is one, a statement's line with all of its lines.
"""

import argparse
import datetime
import json
import pathlib
import random
import statistics
import subprocess
import tempfile

NAMES = """Alder Birch Cedar Dorn Elm Fichte Ginster Hazel Iris Juniper Kiefer Linde Myrte Nelke Olive
Pappel Quitte Rose Salbei Tanne Ulme Veilchen Weide Zeder Ahorn Buche Distel Efeu Farn Holunder""".split()
TRADES = "Dental Garten Dach Druck Metall Papier Recht Reise Schule Technik Verlag Wein".split()
DAYS = 5


def month(draw, repeating):
    payees = [" ".join(draw.sample(NAMES, 1) + draw.sample(TRADES, 1) + [str(n)]) for n in range(40)]
    amounts = [draw.randrange(1_000, 500_000) for _ in range(8)]
    begin = datetime.date(2026, 11, 1)
    book = []
    for _ in range(300):
        amount = draw.choice(amounts) if repeating else draw.randrange(1_000, 500_000)
        book.append((begin + datetime.timedelta(draw.randrange(28)), amount, draw.choice(payees)))
    book.sort()
    statement, truth, skip = [], [], False
    for at, (day, amount, payee) in enumerate(book):
        if skip:
            skip = False
            continue
        if draw.random() < 0.05:
            continue
        later = day + datetime.timedelta(draw.choice([0, 0, 1, 1, 2, 3, 4]))
        if draw.random() < 1 / 30 and at + 1 < len(book) and book[at + 1][0] == day:
            statement.append((later, amount + book[at + 1][1], "COLLECTIVE 2 ITEMS", [at, at + 1]))
            skip = True
            continue
        words = payee.upper().split()
        said = draw.choice([" ".join(words), words[0][:5], ""])
        statement.append((later, amount, ("SEPA " + said).strip(), [at]))
    for _ in range(15):
        amount = draw.choice(amounts) if repeating else draw.randrange(1_000, 500_000)
        statement.append((begin + datetime.timedelta(draw.randrange(30)), amount, "CARD " + str(draw.randrange(9999)), None))
    draw.shuffle(statement)
    statement.sort(key=lambda line: line[0])
    truth = {n: tuple(line[3]) for n, line in enumerate(statement) if line[3]}
    return book, [line[:3] for line in statement], truth


def nearest(book, statement, key):
    free, pairs = set(range(len(book))), {}
    for n, (day, amount, text) in enumerate(statement):
        can = [b for b in free if book[b][1] == amount and abs((book[b][0] - day).days) <= DAYS]
        if can:
            common = lambda b: -len(set(book[b][2].upper().split()) & set(text.split()))
            best = min(can, key=lambda b: (*key(abs((book[b][0] - day).days), common(b)), b))
            pairs[n] = (best,)
            free.remove(best)
    return pairs


def laicai(program, book, statement):
    with tempfile.TemporaryDirectory() as where:
        paths = []
        for name, lines in (("statement", statement), ("book", book)):
            path = pathlib.Path(where, name)
            rows = [f"{day},EUR,{amount // 100}.{amount % 100:02d},{text}" for day, amount, text in lines]
            path.write_text("\n".join(["date,currency,amount,text", *rows]) + "\n")
            paths += [f"--{name}", str(path)]
        out = subprocess.run([program, "pair", *paths, "--days", str(DAYS)], capture_output=True, check=True, text=True).stdout
    pairs, sure = {}, set()
    for row in map(json.loads, out.splitlines()):
        if row.get("statement") and row.get("book"):
            ours = tuple(b - 2 for b in row["book"])
            for n in row["statement"]:
                pairs[n - 2] = ours
                if row.get("sure"):
                    sure.add(n - 2)
    return pairs, sure


parser = argparse.ArgumentParser()
parser.add_argument("laicai")
parser.add_argument("--months", type=int, default=40)
parser.add_argument("--seed", type=int, default=1)
args = parser.parse_args()
draw = random.Random(args.seed)
for repeating in (True, False):
    right = {}
    calls_sure = sure_right = 0
    for _ in range(args.months):
        book, statement, truth = month(draw, repeating)
        pairs, sure = laicai(args.laicai, book, statement)
        sides = {
            "laicai": pairs,
            "nearest": nearest(book, statement, lambda days, common: (days,)),
            "nearest, then words": nearest(book, statement, lambda days, common: (days, common)),
            "words, then nearest": nearest(book, statement, lambda days, common: (common, days)),
        }
        for name, found in sides.items():
            hits = sum(found.get(n) == ours for n, ours in truth.items())
            wrong = sum(truth.get(n) != ours for n, ours in found.items())
            right.setdefault(name, []).append((hits / len(truth), wrong))
        calls_sure += len(sure)
        sure_right += sum(truth.get(n) == pairs[n] for n in sure)
    kind = "repeating" if repeating else "varied"
    for name, rows in right.items():
        wins = sum(l[0] > r[0] for l, r in zip(right["laicai"], rows))
        print(json.dumps({
            "amounts": kind, "by": name, "months": args.months,
            "paired_rightly": round(statistics.mean(r[0] for r in rows), 4),
            "wrong_pairs_a_month": round(statistics.mean(r[1] for r in rows), 2),
            **({"months_laicai_is_ahead": wins} if name != "laicai" else {"called_sure": calls_sure, "of_those_right": sure_right}),
        }))
