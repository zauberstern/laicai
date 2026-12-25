#!/usr/bin/env python3
"""Whether laicai's figures are right, and what they are worth on real bitcoin payments.

    scripts/race/shapes_check.py counts sc --after 600000      100,000 payments of a dataset shapes.py prepared
    scripts/race/shapes_check.py counts hi --launderers        only those between accounts that ever launder
    scripts/race/shapes_check.py elliptic <directory>          the three elliptic_txs_*.csv files

`counts` works every figure out again from the rules, plainly and with nothing
shared, and compares all of them; and has Snap ML count the loops, a payment
at a time. The windows are a day and six hours, twenty minutes for the
stablecoins, and four days between launderers, who have too few payments
for less. Snap ML loses loops while a window would begin before time 0, as the
first twenty minutes of the stablecoins do, so those begin later.

`elliptic` trains on the transactions of steps 1 to 29, stops at the best of
30 to 34 and tests on the rest: on the 94 columns a transaction has of its own,
and beside them on the largest of each side's figures over the payments in
and out of it. Its payments have no order within a step but the file's.

    needs what shapes.py needs, and says nothing of it that shapes.py does not.
"""

import argparse
import csv
import pathlib
import subprocess
from collections import defaultdict

import numpy as np

from shapes import DAY, HOUR, LAICAI, WORK, best_f1, data, f1, matrix, snap, snap_params, write_csv

LONGEST = 8


def figures(payments, within, spread_within):
    """laicai's figures of a file of payments, in a file beside it."""
    out = payments.with_suffix(".figures")
    with open(out, "w") as into:
        subprocess.run([LAICAI, "shapes", "--payments", payments, "--within", str(within), "--spread-within",
                        str(spread_within), "--longest-loop", str(LONGEST), "--figures"], stdout=into, check=True)
    return out


class Plain:
    """The rules, told again. A payment is (time, the other account, currency, amount)."""

    def __init__(self, within, spread_within):
        self.within, self.spread_within = within, spread_within
        self.paid, self.received = defaultdict(list), defaultdict(list)

    def loops(self, payer, payee, now):
        """How many by length: ways of ever later payments from the payee to the payer, by the first to each."""
        counts, oldest = [0] * (LONGEST + 1), now - self.within

        def follow(account, since, way):
            first = {}
            for time, to, *_ in self.paid[account]:
                if since <= time < now and to not in first:
                    first[to] = time
            for to, time in first.items():
                if to == payer:
                    counts[len(way) + 1] += 1
                elif to not in way and len(way) + 1 < LONGEST:
                    follow(to, time + 1, [*way, to])

        if any(oldest <= time < now for time, *_ in self.received[payer]):
            follow(payee, oldest, [payee])
        return counts[2:]

    def spreads(self, payer, payee, now):
        """For each source that paid the payer, by how many accounts its money reached the payee, if several."""
        oldest = now - self.spread_within
        last = {by: time for time, by, *_ in self.received[payee] if time >= oldest}
        last[payer] = now
        widths = []
        for source in {by for time, by, *_ in self.received[payer] if oldest <= time < now and by != payee}:
            first = {}
            for time, to, *_ in self.paid[source]:
                if time >= oldest:
                    first.setdefault(to, time)
            width = sum(to in last and time < last[to] for to, time in first.items())
            if width > 1:
                widths.append(width)
        return widths

    def gathering(self, payer, now, currency, amount):
        """How many paid the latest payments in, each of at most half of this one, that cover it; or none."""
        covered, payers = 0, set()
        for time, by, of, received in reversed(self.received[payer]):
            if time < now - self.within or covered >= amount:
                break
            if time < now and of == currency and 2 * received <= amount:
                covered += received
                payers.add(by)
        return len(payers) if covered >= amount and len(payers) >= 3 else 0

    @staticmethod
    def side(payments, now, currency):
        if not payments:
            return [0, 0, 0, 0, None, None]
        amounts = [amount for _, _, of, amount in payments if of == currency]
        return [len(payments), len({other for _, other, *_ in payments}), sum(amounts), max(amounts, default=0),
                now - payments[0][0], now - payments[-1][0]]

    def answer(self, now, payer, payee, currency, amount):
        sides = [side[account] for account in (payer, payee) for side in (self.paid, self.received)]
        for side in sides:
            while side and side[0][0] < now - self.within:
                side.pop(0)
        about = [figure for side in sides for figure in self.side(side, now, currency)]
        last = max((time for time, to, *_ in self.paid[payer] if to == payee), default=None)
        loops, widths, gathered = [0] * (LONGEST - 1), [], 0
        if payer != payee:
            loops = self.loops(payer, payee, now)
            widths = self.spreads(payer, payee, now)
            gathered = self.gathering(payer, now, currency, amount)
            self.paid[payer].append((now, payee, currency, amount))
            self.received[payee].append((now, payer, currency, amount))
        return [*loops, len(widths), max(widths, default=0), sum(widths), gathered,
                None if last is None else now - last, *about]


def counts(name, after, launderers):
    z = data(name)
    within, spread_within = (1200, 1200) if name == "sc" else (DAY, 6 * HOUR)
    if launderers:
        ever = np.zeros(max(z["u"].max(), z["v"].max()) + 1, bool)
        ever[z["u"][z["y"] == 1]] = ever[z["v"][z["y"] == 1]] = True
        among = ever[z["u"]] & ever[z["v"]] & (z["u"] != z["v"])
        z = {key: column[among] for key, column in z.items()}
        within = spread_within = 4 * DAY
    z = {key: column[after : after + 100_000] for key, column in z.items()}
    n = len(z["t"])
    payments = WORK / f"{name}.check.csv"
    write_csv(payments, z, 0, n)
    with open(figures(payments, within, spread_within)) as said:
        rows = csv.reader(said)
        next(rows)
        said = [[int(figure) if figure else None for figure in row] for row in rows]
    plain = Plain(within, spread_within)
    short = different = 0
    shapes = np.zeros(3, int)
    loops = np.zeros((n, LONGEST - 1), int)
    for at, payment in enumerate(zip(*(z[key][:n].tolist() for key in ("t", "u", "v", "cur", "amt")))):
        want = plain.answer(*payment)
        _, *got, whole = said[at]
        loops[at] = got[: LONGEST - 1]
        shapes += [any(want[:7]), want[7] > 0, want[10] > 0]
        short += not whole
        different += bool(whole) and got != want
    print(f"{name}: {n} payments, {different} different, {short} cut short; "
          f"with loops {shapes[0]}, spreads {shapes[1]}, gatherings {shapes[2]}")
    params = snap_params(1, within, spread_within)
    params.update({"fan": False, "degree": False, "scatter-gather": False})
    made, table = snap(params), matrix(z, 0, n)
    made.fit(table[:1])
    theirs = [made.transform(np.ascontiguousarray(table[i : i + 1]))[0, 5 : 4 + LONGEST] for i in range(1, n)]
    all_told = np.array([row[-1] == 1 for row in said[1:]])
    print(f"{name}: Snap ML counts other loops for {((np.array(theirs) != loops[1:]).any(1) & all_told).sum()}")


def elliptic(source):
    import lightgbm as lgb
    import pandas as pd
    from sklearn.metrics import average_precision_score

    told, classes, edges = (pd.read_csv(source / f"elliptic_txs_{what}.csv", header=header)
                            for what, header in (("features", None), ("classes", 0), ("edgelist", 0)))
    place = {transaction: at for at, transaction in enumerate(told[0])}
    step, own = told[1].to_numpy(), told.iloc[:, 2:96].to_numpy(np.float32)
    known = dict(zip(classes.iloc[:, 0], classes.iloc[:, 1].astype(str)))
    y = np.array([{"1": 1, "2": 0}.get(known[transaction], -1) for transaction in told[0]])
    u, v = (edges.iloc[:, side].map(place).to_numpy() for side in (0, 1))
    order = np.argsort(step[u], kind="stable")
    u, v = u[order], v[order]
    # Every step is a million seconds after the one before, so that no window reaches over two.
    n, steps, within = len(u), step[u], 10**6 - 1
    t = steps * 10**6 + np.arange(n) - np.searchsorted(steps, steps)
    z = {"t": t, "u": u, "v": v, "cur": np.zeros(n, int), "amt": np.ones(n, int)}
    WORK.mkdir(parents=True, exist_ok=True)
    write_csv(WORK / "elliptic.csv", z, 0, n)
    laicai = pd.read_csv(figures(WORK / "elliptic.csv", within, within)).iloc[:, 1:].to_numpy(np.float64)
    made = snap(snap_params(2, within, within, statistics=True))
    theirs = np.concatenate([made.transform(matrix(z, i, min(n, i + 2048)))[:, 5:] for i in range(0, n, 2048)])
    print(f"{n} payments, {int(laicai[:, :7].sum())} loops, {int((laicai[:, 7] > 0).sum())} with spreads")

    def of_transactions(table):
        table = np.nan_to_num(table, nan=-1, posinf=3e38, neginf=-3e38)
        sides = np.full((2, len(y), table.shape[1]), -1.0)
        for side, ends in zip(sides, (u, v)):
            np.maximum.at(side, ends, table)
        return np.hstack(list(sides)).astype(np.float32)

    laicai, theirs = of_transactions(laicai), of_transactions(theirs)
    train, choose, test = (y >= 0) & (step <= 29), (y >= 0) & (step > 29) & (step <= 34), (y >= 0) & (step > 34)
    arms = {"own": [own], "own and laicai": [own, laicai], "own and Snap ML": [own, theirs],
            "laicai alone": [laicai], "Snap ML alone": [theirs]}
    for arm, tables in arms.items():
        x, scores = np.hstack(tables), []
        for seed in range(5):
            params = {"objective": "binary", "metric": "average_precision", "verbosity": -1, "num_threads": 2,
                      "seed": seed, "learning_rate": 0.05, "num_leaves": 31, "feature_fraction": 0.7,
                      "bagging_fraction": 0.8, "bagging_freq": 1}
            learn = lgb.Dataset(x[train], y[train])
            model = lgb.train(params, learn, 1000, valid_sets=[lgb.Dataset(x[choose], y[choose], reference=learn)],
                              callbacks=[lgb.early_stopping(50, verbose=False)])
            _, bar = best_f1(model.predict(x[choose]), y[choose])
            says = model.predict(x[test])
            scores.append((f1(says >= bar, y[test]), average_precision_score(y[test], says)))
        print("{:16} F1 {:.3f}, average precision {:.3f}".format(arm, *np.mean(scores, 0)), flush=True)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("what", choices=["counts", "elliptic"])
    parser.add_argument("of", help="a dataset, or the directory of Elliptic's files")
    parser.add_argument("--after", type=int, default=0)
    parser.add_argument("--launderers", action="store_true")
    asked = parser.parse_args()
    if asked.what == "counts":
        counts(asked.of, asked.after, asked.launderers)
    else:
        elliptic(pathlib.Path(asked.of))
