"""Two older answers about money, worked out a second time.

`pay`: a day of payments between houses that wait for each other, with the
process killed on the way. The answers are booked here, set by set: nobody may
ever have less than nothing, and what somebody keeps back is for urgent
payments. A day that was killed has to end as the same day undisturbed.

`owners`: companies that own parts of each other, through any number of others.
Two that own each other are refused in an office, so there are no circles. Who owns a
quarter is a table of equations for NumPy, and who controls whom is found by
going round until nothing changes.
"""

import json
import random
import subprocess
import time

import numpy as np


def write(cents):
    return f"{cents // 100}.{cents % 100:02}"


def told(command):
    ran = subprocess.run([str(c) for c in command], capture_output=True, text=True, stdin=subprocess.DEVNULL)
    assert ran.returncode == 0, ran.stderr
    return [json.loads(line) for line in ran.stdout.splitlines()]


def pay(laicai, room, seed):
    draw = random.Random(seed)
    parties = range(1, draw.randint(2, 9) + 1)
    (room / "house").write_text(json.dumps({"laicai_house": 1, "cell": 7, "opened": "2026-12-23", "assets": ["EUR", "USD"],
                                            "parties": [{"id": p, "name": f"House {p}"} for p in parties]}))
    orders, asks = [{"time": "2026-12-23 08:00"}], {}
    for key in range(1, draw.randint(10, 160)):
        party, asset = draw.choice(parties), draw.choice(["EUR", "EUR", "EUR", "USD"])
        amount, dice = draw.randint(1, draw.choice([500, 90_000])), draw.random()
        if dice < 0.15:
            orders.append({"bring": {"party": party, "key": key, "asset": asset, "amount": write(amount)}})
        elif dice < 0.2:
            orders.append({"keep": {"party": party, "asset": asset, "amount": write(amount // 4)}})
        elif dice < 0.25:
            orders.append({"time": f"2026-12-23 {8 + key // 20:02}:{key % 20 * 3:02}"})
        else:
            asks[party, key] = to, asset, amount, level = draw.choice([p for p in parties if p != party]), asset, amount, draw.randint(0, 9)
            orders.append({"pay": {"party": party, "key": key, "to": to, "asset": asset, "amount": write(amount), "priority": level}})
    (room / "orders").write_text("".join(json.dumps(o) + "\n" for o in orders))
    run = lambda name: [str(a) for a in (laicai, "pay", "--house", room / "house", "--journal", room / name, "--orders", room / "orders")]

    # The day undisturbed, booked here from its answers.
    answers = told(run("whole"))
    assert len(answers) == len(orders)
    has, keeps, settled = {}, {}, set()
    for order, answer in zip(orders, answers):
        assert "refused" not in answer, (order, answer)
        if "bring" in order:
            into = order["bring"]
            at = into["party"], into["asset"]
            has[at] = has.get(at, 0) + round(float(into["amount"]) * 100)
        if "keep" in order:
            keeps[order["keep"]["party"], order["keep"]["asset"]] = round(float(order["keep"]["amount"]) * 100)
        done = [tuple(one) for one in answer.get("settled", [])]
        if answer.get("standing") == "settled":
            done.append(tuple(answer["payment"]))
        for one in done:
            assert one not in settled, f"{one} settled twice"
            settled.add(one)
        # Sets settle together, and an answer may hold several, so only the end of each answer is looked at.
        before = dict(has)
        for party, key in done:
            to, asset, amount, _ = asks[party, key]
            has[party, asset] = has.get((party, asset), 0) - amount
            has[to, asset] = has.get((to, asset), 0) + amount
        for at, left in has.items():
            assert left >= 0, (answer, at, left)
            spent = left < before.get(at, 0)
            if spent and left < keeps.get(at, 0):
                assert any((k[0], asks[k][1]) == at and asks[k][3] == 0 for k in done), ("what was kept back is gone", answer, at)
    show = lambda name: told([laicai, "pay", "--house", room / "house", "--journal", room / name, "--show"])[-1]
    end = show("whole")
    waiting = set(asks) - settled
    for row in end["parties"]:
        at = row["party"], row["asset"]
        assert row["has"] == write(has.get(at, 0)), (row, has.get(at, 0))
        assert len(row["waiting"]) == sum((k[0], asks[k][1]) == at for k in waiting), (row, waiting)
        # Whoever could pay all that waits would not be waiting.
        owed = sum(asks[k][2] for k in waiting if (k[0], asks[k][1]) == at)
        assert not row["waiting"] or has.get(at, 0) - keeps.get(at, 0) < owed, ("it waits, and there is money for it", row)

    # The same day, killed a few times on the way.
    for _ in range(draw.randint(1, 4)):
        running = subprocess.Popen(run("cut"), stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        time.sleep(draw.random() * 0.03)
        running.kill()
        running.wait()
    told(run("cut"))
    again = show("cut")
    # The book also remembers how far in the file each run came, and its digest with it.
    end.pop("state"), again.pop("state")
    assert again == end, ("a day that was killed ends otherwise", [(k, end[k], again.get(k)) for k in end if end[k] != again.get(k)])


def owners(laicai, room, seed):
    draw = random.Random(seed)
    n = draw.randint(2, 12)
    # Hundredths of a per cent that the row owns of the column, with something left of everybody.
    owns = np.zeros((n, n), int)
    for company in range(n):
        left = 9_900
        for owner in draw.sample(range(company), draw.randint(0, min(company, 4))):
            if left > 1:
                owns[owner, company] = share = draw.choice([draw.randint(1, left), min(left, 5_000), min(left, 5_001), min(left, 2_500)])
                left -= share
    clients = [{"cell": c + 1, "name": f"Company {c + 1}", "base": "EUR", "cash": {"EUR": "1.00"}, "holdings": [],
                "owns": [{"cell": int(d) + 1, "share": f"0.{owns[c, d]:04}"} for d in np.flatnonzero(owns[c])]} for c in range(n)]
    (room / "office").write_text(json.dumps({"laicai_office": 1, "as_of": "2025-01-02", "issuers": [], "instruments": [], "fx": [], "clients": clients}))
    said = {row["entity"]["cell"] - 1: row for row in told([laicai, "owners", "--office", room / "office"])}
    share = owns / 10_000
    through = np.linalg.solve(np.eye(n) - share, share)
    for company in range(n):
        row = said.get(company)
        if row is None:
            assert not owns[:, company].any(), company
            continue
        yes = {o["cell"] - 1: float(o["share"].rstrip("%")) / 100 for o in row["owns_a_quarter_or_more"]}
        for owner in range(n):
            if owner != company and abs(through[owner, company] - 0.25) > 1e-6:
                assert (owner in yes) == (through[owner, company] > 0.25), (owner, company, through[owner, company], row)
            if owner in yes:
                assert abs(yes[owner] - through[owner, company]) < 1e-6, (owner, company, through[owner, company], row)
    for owner in range(n):
        under = {owner}
        while more := {c for c in range(n) if c not in under and owns[sorted(under), c].sum() > 5_000}:
            under |= more
        ruled = {c for c, row in said.items() if owner in [o["cell"] - 1 for o in row["controlled_by"]]}
        assert ruled == under - {owner}, (owner, ruled, under)
