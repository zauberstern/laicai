#!/usr/bin/env python3
"""Whether the groups and go-betweens of `laicai groups` find laundering.

    scripts/race/groups.py <laicai> HI-Small_Trans.csv      AMLworld (CDLA-Sharing-1.0), 476 MB

An account launders if it is at either end of one payment with the label.
What is asked is how much more often those in a group do than all do
(`lift`), beside just as many accounts taken by the number of others they
deal with. Nothing of the data belongs in the repository.
"""

import collections
import csv
import json
import pathlib
import subprocess
import sys
import tempfile

rows, bad, deals = [], set(), collections.defaultdict(set)
with open(sys.argv[2]) as file:
    lines = csv.reader(file)
    next(lines)
    for line in lines:
        payer, payee = f"{line[1]}-{line[2]}", f"{line[3]}-{line[4]}"
        if payer == payee:
            continue
        day = line[0]
        minute = (int(day[8:10]) * 24 + int(day[11:13])) * 60 + int(day[14:16])
        rows.append((minute, payer, payee, line[8].replace(" ", ""), max(1, round(float(line[7]) * 100))))
        deals[payer].add(payee)
        deals[payee].add(payer)
        if line[10] == "1":
            bad |= {payer, payee}
rows.sort(key=lambda row: row[0])
with tempfile.TemporaryDirectory() as where:
    path = pathlib.Path(where, "payments")
    with path.open("w") as out:
        out.write("time,from,to,currency,amount\n")
        out.writelines("%d,%s,%s,%s,%d\n" % row for row in rows)
    said = subprocess.run([sys.argv[1], "groups", "--payments", str(path)], capture_output=True, check=True, text=True).stdout
found = {"in a group": set(), "go-between": set()}
for row in map(json.loads, said.splitlines()):
    if "group" in row:
        found["in a group"].update(row["group"])
    if "go_between" in row:
        found["go-between"].add(row["go_between"])
usual = len(bad) / len(deals)
lift = lambda some: round(len(some & bad) / len(some) / usual, 2)
busiest = sorted(deals, key=lambda account: (-len(deals[account]), account))
print(json.dumps({"payments": len(rows), "accounts": len(deals), "launder": len(bad)}))
for what, some in found.items():
    print(json.dumps({"accounts": what, "how_many": len(some), "lift": lift(some), "lift_of_as_many_with_the_most_partners": lift(set(busiest[: len(some)]))}))
