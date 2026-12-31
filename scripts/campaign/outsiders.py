"""Three answers of laicai's against a solver that is not ours.

`laicai net`, `laicai odds` and `laicai deleverage` each say that nothing
better can be done. Here the same question is put to HiGHS, the linear solver in
SciPy, as a table of numbers. It knows nothing of loops, levels or leverage.
"""

import itertools
import json
import random
import subprocess

import numpy as np
from scipy.optimize import linprog


def lines(command):
    ran = subprocess.run([str(c) for c in command], capture_output=True, text=True, stdin=subprocess.DEVNULL)
    assert ran.returncode == 0, ran.stderr
    return [json.loads(line) for line in ran.stdout.splitlines()]


def best(gain, **rest):
    found = linprog(-np.array(gain, float), method="highs", **rest)
    assert found.status == 0, found.message
    return -found.fun


def cancelled(parties, debts, purses, lent=None):
    """The most debt that can go if everybody's net stays, cash apart."""
    n = len(debts)
    # Debts, cash in by party, cash out by party.
    keep = np.zeros((parties, n + 2 * parties))
    for at, (a, b, _) in enumerate(debts):
        keep[a, at] += 1
        keep[b, at] -= 1
    for p in range(parties):
        keep[p, n + p] = -1
        keep[p, n + parties + p] = 1
    top = [(0, amount) for _, _, amount in debts] + [(0, lent if lent is not None else purses.get(p, 0)) for p in range(parties)]
    more = {}
    if lent is not None:
        more = {"A_ub": [[0] * n + [1] * parties + [0] * parties], "b_ub": [lent]}
    return best([1] * n + [0] * 2 * parties, A_eq=keep, b_eq=np.zeros(parties), bounds=top + [(0, None)] * parties, **more)


def money(text):
    return round(float(text) * 100)


def net(laicai, room, seed):
    draw = random.Random(seed)
    parties = draw.randint(3, 12)
    ends = [draw.sample(range(parties), 2) for _ in range(draw.randint(3, 40))]
    debts = [(a, b, draw.randint(1, draw.choice([5, 5_000, 900_000]))) for a, b in ends]
    named = [{"id": p + 1, "name": f"Party {p + 1}"} for p in range(parties)]
    (room / "circle").write_text(json.dumps({"laicai_circle": 1, "cell": 12, "currency": "EUR", "parties": named}))
    write = lambda n: f"{n // 100}.{n % 100:02}"
    rows = [{"debt": n + 1, "from": a + 1, "to": b + 1, "amount": write(amount), "since": "2026-10-02"} for n, (a, b, amount) in enumerate(debts)]
    (room / "debts").write_text("".join(json.dumps(r) + "\n" for r in rows))
    asks = [laicai, "net", "--circle", room / "circle", "--journal", room / "j", "--archive", room / "a", "--demo-keys", "--cash-helps"]
    purses = {p: draw.randint(1, 400_000) for p in draw.sample(range(parties), draw.randint(1, 3))}
    said = lines([*asks, "--debts", room / "debts", "--cash", ",".join(f"{p + 1}={write(n)}" for p, n in purses.items())])
    without = cancelled(parties, debts, {})
    close = lambda text, value: abs(money(text) - value) < 0.5
    assert close(said[-1]["cancelled_without_cash"], without), (said[-1], without)
    assert close(said[-1]["cancelled_with_it"], cancelled(parties, debts, purses)), said[-1]
    first = {row["party"] - 1: row["first_cent_cancels"] for row in said if "first_cent_cancels" in row}
    for p in range(parties):
        assert abs(cancelled(parties, debts, {p: 1}) - without - first.get(p, 0)) < 1e-3, (p, first)
    for row in said:
        if "it_adds" in row:
            others = {p: n for p, n in purses.items() if p != row["party"] - 1}
            assert close(row["cancelled_without_it"], cancelled(parties, debts, others)), row
    lent = draw.randint(1, 500_000)
    said = lines([*asks, "--lend", write(lent)])
    assert close(said[-1]["cancelled_with_it"], cancelled(parties, debts, {}, lent)), (said[-1], lent)
    assert sum(money(row["lend"]) for row in said if "lend" in row) == money(said[-1]["cash_used"]) <= lent


def ends_left(names, says):
    """Every way the bets can end that the statements allow."""
    for won in itertools.product([0, 1], repeat=len(names)):
        end = dict(zip(names, won))
        count = lambda which: sum(end[n] for n in which)
        if all(
            count(s["exactly_one"]) == 1 if "exactly_one" in s
            else count(s["at_most_one"]) <= 1 if "at_most_one" in s
            else count(s["at_least_one"]) >= 1 if "at_least_one" in s
            else end[s["if"]] <= end[s["then"]]
            for s in says
        ):
            yield end


def odds(laicai, room, seed):
    draw = random.Random(seed)
    names = [f"bet {n}" for n in range(draw.randint(2, 6))]
    if draw.random() < 0.5:
        order = names[:]
        draw.shuffle(order)
        says = [{"if": a, "then": b} for a, b in itertools.combinations(order, 2) if draw.random() < 0.6]
        says = says or [{"if": names[0], "then": names[1]}]
    else:
        says = [{draw.choice(["exactly_one", "at_most_one", "at_least_one"]): names}]
    fee, book = draw.choice([0, 0, 2_000, 30_000]), {}
    for name in names:
        middle = draw.randint(1, 99) if "if" in says[0] else draw.randint(1, 160 // len(names))
        ladder = lambda start, step: [(start + step * n, draw.randint(1, 50)) for n in range(draw.randint(0, 3)) if 0 < start + step * n < 100]
        book[name] = {"bids": ladder(middle, -2), "asks": ladder(middle + 1, 3)}
    text = lambda side: [[f"{p / 100}", str(n)] for p, n in side]
    (room / "says").write_text("".join(json.dumps(s) + "\n" for s in says))
    (room / "book").write_text("".join(json.dumps({"bet": n, "bids": text(b["bids"]), "asks": text(b["asks"])}) + "\n" for n, b in book.items()))
    said = lines([laicai, "odds", "--says", room / "says", "--book", room / "book", "--fee", fee])
    found = [row for row in said if "orders" in row]

    def most(those, says=says):
        """The largest gain in the worst end that `says` leaves, with any orders on `those`."""
        moves, top = [], []
        for name in those:
            for p, n in book[name]["asks"]:
                moves.append((name, 1, -p / 100 * (1 + fee / 1e6)))
                top.append((0, n))
            for p, n in book[name]["bids"]:
                moves.append((name, -1, p / 100 * (1 - fee / 1e6)))
                top.append((0, n))
        worst = [[-(cash + units * end[name]) for name, units, cash in moves] + [1] for end in ends_left(names, says)]
        return best([0] * len(moves) + [1], A_ub=worst, b_ub=[0] * len(worst), bounds=top + [(None, None)])

    for row in found:
        those = [says[n - 1] for n in row["says"]]
        bring = lambda end: sum(
            float(o["units"]) * end[o["bet"]] - float(o["money"]) if o["do"] == "buy" else float(o["money"]) - float(o["units"]) * end[o["bet"]]
            for o in row["orders"]
        )
        least = min(bring(end) for end in ends_left(names, those))
        assert least > 0 and abs(least - float(row["gain"])) < 1e-4, (row, least)
        limit = most({o["bet"] for o in row["orders"]})
        assert float(row["gain"]) <= limit + 1e-4, (row, limit)
        if "if" not in says[0]:
            assert float(row["gain"]) >= most(names) - 1e-3, (row, most(names))
    # Every "if" that the prices contradict is there by itself, for all it is worth.
    for at, one in enumerate(says, 1):
        if "if" in one:
            shown = [float(row["gain"]) for row in found if row["says"] == [at]]
            assert abs(sum(shown) - most([one["if"], one["then"]], [one])) < 1e-3, (one, shown)
    if not found:
        assert most(names) < 1e-3, (says, book, fee, most(names))


def deleverage(laicai, room, seed):
    draw = random.Random(seed)
    price, against = draw.randint(1, 5_000), 0
    accounts = [(draw.randint(1, 10_000), draw.randint(100, 1_000_000)) for _ in range(draw.randint(1, 30))]
    cut = draw.randint(1, sum(u for u, _ in accounts))
    against = draw.randint(1, 2 * price)
    (room / "p").write_text("".join(json.dumps({"account": str(n), "units": str(u), "worth": f"{w // 100}.{w % 100:02}"}) + "\n" for n, (u, w) in enumerate(accounts)))
    write = lambda n: f"{n // 100}.{n % 100:02}"
    asks = [laicai, "deleverage", room / "p", "--cut", cut, "--price", write(price), "--against", write(against)]
    units, worth = (np.array(x, float) for x in zip(*accounts))
    everybody, n = np.ones(len(units)), len(units)
    # What each keeps, and then one number to be made as small as it goes.
    keep = {"A_eq": [[*everybody, 0]], "b_eq": [units.sum() - cut]}
    tops = [(0, u) for u in units]
    level = -best([0] * n + [-1], A_ub=np.column_stack([np.diag(price / worth), -everybody]), b_ub=np.zeros(n), bounds=[*tops, (0, None)], **keep)
    rows = lines(asks)
    end, rows = rows[-1], rows[:-1]

    def kept(rows):
        """What each keeps, if the rows are about everybody and add up."""
        assert [row["account"] for row in rows] == [str(n) for n in range(len(units))], rows
        left, off = (np.array([float(row[what]) for row in rows]) for what in ("left", "cut"))
        assert (left >= 0).all() and (off >= 0).all() and abs(left + off - units).max() < 1e-6, rows
        assert abs(off.sum() - cut) < 1e-4, rows
        return left

    left = kept(rows)
    assert abs((left * price / worth).max() - level) < 1e-3 + level * 1e-6, (end, level)
    assert abs(float(end["highest_leverage_after"]) - level) < 0.0101 + level * 1e-6, (end, level)
    # What nobody could pay: each keeps x, loses `against` on each unit.
    lose = np.column_stack([np.diag(against * everybody), -np.eye(n)])
    unpaid = -best([0] * n + [-1] * n, A_ub=lose, b_ub=worth, A_eq=[[*everybody, *([0] * n)]], b_eq=keep["b_eq"], bounds=tops + [(0, None)] * n)
    slack = 1 + n * against * 1e-6 + unpaid * 1e-6
    *evenly, even = lines([*asks, "--even"])
    evenly = kept(evenly)
    for how, what in ((end, left), (even, evenly)):
        told = money(how["unpaid_if_it_goes_against"].split()[0])
        assert abs(told - unpaid) <= slack, (how, unpaid)
        assert abs(np.maximum(what * against - worth, 0).sum() - unpaid) <= slack, (how, unpaid)
    # Of the ways that leave no more unpaid, the one whose largest cut is smallest.
    most = np.column_stack([-np.eye(n), np.zeros((n, n)), -units])
    room_for = np.array([[0] * n + [1] * n + [0]])
    least = -best(
        [0] * 2 * n + [-1],
        A_ub=np.vstack([most, np.column_stack([lose, np.zeros(n)]), room_for]),
        b_ub=[*-units, *worth, unpaid + 1e-6 * (1 + unpaid)],
        A_eq=[[*everybody, *([0] * (n + 1))]], b_eq=keep["b_eq"], bounds=tops + [(0, None)] * (n + 1),
    )
    assert abs(((units - evenly) / units).max() - least) < 1e-4, (even, least)
