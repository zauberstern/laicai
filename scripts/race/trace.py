#!/usr/bin/env python3
"""`laicai trace` on a day of real payments, by two builds of laicai.

    scripts/race/stablecoins.py <dir> --from 2025-06-03 --days 1
    scripts/race/trace.py <dir> <laicai before> <laicai after> [--questions 24] [--seed 1]

A question is how much of what one account received can have come from
another. Half of them are between two of the fifty accounts with the most
payments, which is as hard as they come, and half between any two that
both paid and were paid. The two builds take turns, the first turn
changing hands, and their answers have to be the same to the byte. What is
timed is the whole program, the reading of the file with it. An account is
a number and its address is written nowhere.
"""

import argparse
import collections
import json
import pathlib
import random
import statistics
import struct
import subprocess
import time

parser = argparse.ArgumentParser()
parser.add_argument("dir", type=pathlib.Path)
parser.add_argument("before")
parser.add_argument("after")
parser.add_argument("--questions", type=int, default=24)
parser.add_argument("--seed", type=int, default=1)
args = parser.parse_args()

moves = list(struct.iter_unpack("<IIQ", (args.dir / "stablecoins.moves").read_bytes()))
paid, was = collections.Counter(m[0] for m in moves), collections.Counter(m[1] for m in moves)
day = args.dir / "day.csv"
with day.open("w") as out:
    out.write("time,from,to,currency,amount\n")
    for at, (payer, payee, amount) in enumerate(moves):
        # In cents, and no less than one.
        out.write(f"{at},{payer},{payee},USD,{max(1, amount // 10_000)}\n")

both = sorted(a for a in paid if was[a])
busy = [a for a, _ in (paid + was).most_common(50)]
draw = random.Random(args.seed)
questions = [("busy" if n % 2 == 0 else "any", draw.sample(busy if n % 2 == 0 else both, 2)) for n in range(args.questions)]
print(json.dumps({"payments": len(moves), "accounts": len(set(paid) | set(was)), "seed": args.seed}))
ratios = collections.defaultdict(list)
for n, (kind, (one, other)) in enumerate(questions):
    took, said = {}, {}
    for side in ("before", "after") if n // 2 % 2 == 0 else ("after", "before"):
        ask = [getattr(args, side), "trace", "--from", str(one), "--to", str(other), "--payments", str(day)]
        start = time.monotonic()
        said[side] = subprocess.run(ask, capture_output=True, check=True).stdout
        took[side] = round(time.monotonic() - start, 3)
    assert said["before"] == said["after"], (one, other)
    most = json.loads(said["after"].splitlines()[0]).get("most") if said["after"] else None
    print(json.dumps({"question": n, "kind": kind, **took, "some_can_have": bool(most)}), flush=True)
    ratios[kind].append((took["before"], took["after"]))
for kind, pairs in ratios.items():
    each = sorted(before / after for before, after in pairs)
    print(json.dumps({
        "kind": kind,
        "times_as_fast": {"least": round(each[0], 1), "median": round(statistics.median(each), 1), "most": round(each[-1], 1)},
        "slowest_before": max(b for b, _ in pairs), "slowest_after": max(a for _, a in pairs),
    }))
