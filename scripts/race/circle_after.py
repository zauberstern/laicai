#!/usr/bin/env python3
"""What the clearing extras come to on real debts, through the program.

    scripts/race-netting/obligations.py bis <banks>
    scripts/race/circle_after.py <laicai> <banks>/bis.graph [--seed 1]

The debts are what banks of one country owe those of another (Bank for
International Settlements), so nobody could clear them and no country is a
party that can fail. They are the largest record of who owes whom that
anybody may have. It gives no dates: every debt gets a day of 2026 drawn
by the seed.
"""

import argparse
import collections
import datetime
import json
import pathlib
import random
import statistics
import struct
import subprocess
import tempfile
import time

parser = argparse.ArgumentParser()
parser.add_argument("laicai")
parser.add_argument("graph", type=pathlib.Path)
parser.add_argument("--seed", type=int, default=1)
args = parser.parse_args()
data = args.graph.read_bytes()
nodes, arcs = struct.unpack_from("<II", data)
debts = [struct.unpack_from("<IIQ", data, 8 + 16 * n) for n in range(arcs)]
draw = random.Random(args.seed)
since = [datetime.date(2026, 1, 1) + datetime.timedelta(draw.randrange(360)) for _ in debts]
owes = collections.Counter()
for one, _, amount in debts:
    owes[one] += amount
money = lambda minor: f"{minor // 100}.{minor % 100:02d}"
cents = lambda text: int(text.replace(".", ""))
seeds = ["--demo-keys"]


def run(where, *more):
    ask = [args.laicai, "net", *seeds, "--circle", f"{where}/circle", "--journal", f"{where}/journal", "--archive", f"{where}/archive", *more]
    start = time.monotonic()
    out = subprocess.run(ask, capture_output=True, text=True)
    assert out.returncode == 0, out.stderr
    return [json.loads(line) for line in out.stdout.splitlines()], round(time.monotonic() - start, 3)


def room(root, name):
    where = pathlib.Path(root, name)
    where.mkdir()
    parties = [{"id": n + 1, "name": f"country {n + 1}"} for n in range(nodes)]
    (where / "circle").write_text(json.dumps({"laicai_circle": 1, "cell": 1, "currency": "USD", "parties": parties}))
    rows = [{"debt": n + 1, "from": a + 1, "to": b + 1, "amount": money(amount), "since": str(since[n])} for n, (a, b, amount) in enumerate(debts)]
    (where / "debts").write_text("\n".join(map(json.dumps, rows)) + "\n")
    run(where, "--debts", f"{where}/debts")
    return where


token = lambda *more: subprocess.run([args.laicai, "token", *seeds, "--cell", "1", *more], capture_output=True, text=True, check=True).stdout.strip()
agent, ben = token("--agent", "clerk", "--tools", "propose_booking"), token("--reviewer", "ben")
last = max(since)
with tempfile.TemporaryDirectory() as root:
    old = {}
    for name, more in (("plain", []), ("oldest", ["--oldest-first"])):
        where = room(root, name)
        lines, took = run(where, "--propose", *more, "--token", agent)
        parts = [run(where, "--look", "1", "--party", str(n + 1))[0] for n in range(nodes) if owes[n]]
        parts = [found[0] for found in parts if found]
        weighed = total = 0
        for part in parts:
            for line in (part.get("draft") or part["statement"])["owes"]:
                off = cents(line["cancelled"])
                total += off
                weighed += off * (last - since[line["debt"] - 1]).days
        old[name] = total
        print(json.dumps({"clearing": name, "cancelled": lines[-1]["cancelled"], "days_old_in_the_middle_of_the_money": round(weighed / total, 1), "seconds": took}))
    assert old["plain"] == old["oldest"]
    where = pathlib.Path(root, "plain")
    settled, took = run(where, "--settle")
    print(json.dumps({"settle": settled[-1], "seconds": took}))
    first = [n for n, _ in owes.most_common(20)]
    lost = lambda n: cents(run(where, "--if-fails", str(n + 1))[0][-1]["lost_in_all"])
    before = [lost(n) for n in first]
    run(where, "--approve", "1", "--date", "2026-12-30", "--token", ben)
    after = [lost(n) for n in first]
    shares = [a / b for a, b in zip(after, before)]
    print(json.dumps({"if_one_of_the_twenty_largest_fails": {
        "lost_after_a_clearing_for_each_1_before": {"least": round(min(shares), 3), "median": round(statistics.median(shares), 3), "most": round(max(shares), 3)},
        "larger_after_for": sum(s > 1 for s in shares),
    }}))
    settled, _ = run(where, "--settle")
    print(json.dumps({"settle_after_the_clearing": settled[-1]}))
