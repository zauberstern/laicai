#!/usr/bin/env python3
"""When should a party of a payment house bring money? The rules are in PROTOCOL.md, way 8.

    money.py fetch DAYS              the twelve days of `EXTRA`, beside those of `payday.py fetch`
    money.py learn DAYS OUT          the best fixed wait and fixed share, and the learned rule
    money.py judge DAYS LEARNED OUT  the twenty published days, once
    money.py table OUT

DAYS is what `scripts/real/payday.py fetch` makes, with the twelve days of `EXTRA` in it too. Every
day is played by `laicai pay`, order by order, with a journal: nothing here settles anything.
"""

import concurrent.futures
import json
import os
import pathlib
import subprocess
import sys
import tempfile

import numpy as np

sys.path.insert(0, str(pathlib.Path(__file__).resolve().parents[1] / "real"))

# Drawn as `payday.drawn` draws its twenty, from the days that are neither those nor were looked at.
EXTRA = ["2024-10-10", "2024-10-12", "2024-01-12", "2025-04-16", "2024-10-03", "2024-03-04", "2025-09-07", "2024-11-17",
         "2024-07-22", "2024-05-18", "2024-05-11", "2024-01-16"]
TRAIN, TUNE = EXTRA[:8], EXTRA[8:]
SIZE = 100
EVERY = 10  # Minutes between two chances to bring money.
DAWDLE = 8 * 3600  # Seconds that a dollar may wait for the price of bringing one.
DRAWS = 10_000
FEATURES = ("one", "waited", "missing", "coming", "ahead", "late", "traffic")


def day_of(root, day, size=SIZE):
    """The payments of a day by tick: [(payer, key, payee, cents)], and its house file."""
    where = pathlib.Path(root) / day
    ticks, minute = [[] for _ in range(24 * 60 // EVERY)], 0
    for line in map(json.loads, open(where / f"{size}.orders.jsonl")):
        if "time" in line:
            hours, minutes = line["time"].split()[1].split(":")
            minute = int(hours) * 60 + int(minutes)
        else:
            pay = line["pay"]
            ticks[minute // EVERY].append((minute, pay["party"], pay["key"], pay["to"], int(pay["amount"].replace(".", ""))))
    return where / f"{size}.house.json", ticks


def most(ticks, size=SIZE):
    """What it takes for nothing to wait, in cents."""
    now, high = np.zeros(size + 1, np.int64), np.zeros(size + 1, np.int64)
    for tick in ticks:
        for _, payer, _, payee, cents in tick:
            now[payer] += cents
            now[payee] -= cents
            high[payer] = max(high[payer], now[payer])
    return int(high.sum())


def play(house, ticks, rule, size=SIZE, binary=None):
    """A day in which `rule` says who brings what, and when. It is called with
    what every party can see and returns cents. Returns the money brought and the
    seconds that the average dollar waited."""
    date = json.loads(pathlib.Path(house).read_text())["opened"]
    with tempfile.TemporaryDirectory(dir="/dev/shm") as at:
        run = [binary or os.environ["LAICAI"], "pay", "--house", str(house), "--journal", at + "/journal"]
        with subprocess.Popen(run, stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True) as desk:
            waits, begun = {}, {}  # Payments that wait, and when each was asked for.
            owes, comes = np.zeros(size + 1, np.int64), np.zeros(size + 1, np.int64)
            holds, brought, moved = np.zeros(size + 1, np.int64), np.zeros(size + 1, np.int64), np.zeros((2, size + 1), np.int64)
            waited = whole = keys = 0

            def ask(lines):
                """Lines, each with the second it is said at; the answers are read after the last."""
                nonlocal waited
                if not lines:
                    return
                desk.stdin.write("\n".join(line for _, line in lines) + "\n")
                desk.stdin.flush()
                for now, _ in lines:
                    said = json.loads(desk.stdout.readline())
                    if "refused" in said or "error" in said:
                        raise RuntimeError(f"laicai pay refused: {said}")
                    done = [tuple(one) for one in said.get("settled", [])]
                    if said.get("standing") == "settled":
                        done.append(tuple(said["payment"]))
                    for one in dict.fromkeys(done):
                        payee, cents = waits.pop(one)
                        payer = one[0]
                        waited += (now - begun.pop(one)) * cents
                        owes[payer] -= cents
                        comes[payee] -= cents
                        holds[payer] -= cents
                        holds[payee] += cents
                        moved[0, payer] += cents
                        moved[1, payee] += cents

            clock = 0
            time = lambda minute: (minute * 60, json.dumps({"time": f"{date} {minute // 60:02}:{minute % 60:02}"}))
            for n, tick in enumerate(ticks):
                lines = []
                for at_, payer, key, payee, cents in tick:
                    if at_ * 60 > clock or not lines:
                        clock = at_ * 60
                        lines.append(time(at_))
                    waits[payer, key], begun[payer, key] = (payee, cents), clock
                    owes[payer] += cents
                    comes[payee] += cents
                    whole += cents
                    lines.append((clock, json.dumps({"pay": {"party": payer, "key": key, "to": payee, "asset": "USD", "amount": f"{cents // 100}.{cents % 100:02}"}})))
                clock = min((n + 1) * EVERY, 24 * 60 - 1) * 60
                ask([*lines, time(clock // 60)])
                missing = np.maximum(owes - holds, 0)
                if n + 1 == len(ticks):
                    asked = np.maximum(missing - comes, 0)  # With that, all of it settles together.
                else:
                    oldest = np.zeros(size + 1)
                    for one, since in begun.items():
                        oldest[one[0]] = max(oldest[one[0]], clock - since)
                    asked = np.minimum(np.maximum(rule(missing, oldest, comes, moved, (n + 1) / len(ticks)), 0), missing).astype(np.int64)
                lines = []
                for party in np.flatnonzero(asked):
                    keys += 1
                    cents = int(asked[party])
                    lines.append((clock, json.dumps({"bring": {"party": int(party), "key": keys, "asset": "USD", "amount": f"{cents // 100}.{cents % 100:02}"}})))
                    brought[party] += cents
                # Money counts from when it is there, also for what it sets free.
                holds += asked
                ask(lines)
            if waits:
                raise RuntimeError(f"{len(waits)} payments never settled")
            desk.stdin.close()
    return int(brought.sum()), waited / whole


def fixed(minutes, net):
    """Bring what is missing once a payment has waited so long; `net`, less all that is to come in."""
    return lambda missing, oldest, comes, moved, late: np.where(oldest >= minutes * 60, missing - net * comes, 0)


def learned(weights):
    """Bring what is missing, less a part of what is to come in, where a sum over what a party sees is above zero."""
    weights = np.asarray(weights)

    def rule(missing, oldest, comes, moved, late):
        lack = np.maximum(missing, 1)
        paid, got = moved
        sees = [np.ones(len(lack)), oldest / 3600, np.log10(lack) - 7, np.minimum(comes / lack, 3), (got - paid) / (got + paid + lack), np.full(len(lack), late), np.log10(got + paid + 1) / 10]
        less = 1 / (1 + np.exp(-weights[-1])) * np.minimum(comes, missing)
        return np.where(weights[: len(sees)] @ np.stack(sees) > 0, missing - less, 0)

    return rule


def cost(ticks, brought, waited):
    return brought / most(ticks) + waited / DAWDLE


WAITS = (0, 10, 20, 30, 60, 120, 240)
LEVELS = (0, 10, 25, 50, 75, 90, 100)
# Starts as "bring it at once, less what is to come in".
START = np.array([0.05, 0.5, 0, 0, 0, 0, 0, 5.0])


def shares(house, day, root, size=SIZE):
    """What the day costs if everybody brings the least and a fixed share of the rest, from `--plan`."""
    said = subprocess.run([os.environ["LAICAI"], "pay", "--house", str(house), "--plan", str(pathlib.Path(root) / day / f"{size}.orders.jsonl")], check=True, capture_output=True, text=True).stdout
    out = {}
    for row in map(json.loads, said.splitlines()):
        money = {name: float(sum_) for name, sum_ in row["money"].items()}
        out[row["percent"]] = (money["used"] / money["most"], row["waited_seconds"]["average"])
    return out


def _one(job):
    root, day, weights, size = job
    house, ticks = _one.days.get((day, size)) or _one.days.setdefault((day, size), day_of(root, day, size))
    if weights is None:
        rows = {f"wait {w}{' net' * net}": play(house, ticks, fixed(w, net), size) for w in WAITS for net in (0, 1)}
        rows = {name: (brought / most(ticks, size), waited) for name, (brought, waited) in rows.items()}
        return {**rows, **{f"share {level}": one for level, one in shares(house, day, root, size).items()}}
    brought, waited = play(house, ticks, learned(weights), size)
    return brought / most(ticks, size), waited


_one.days = {}


def costs(pair):
    return pair[0] + pair[1] / DAWDLE


def learn(root, out, rounds="20", many="24"):
    """Many rules near the best so far are tried on the days; the best quarter say where to look next."""
    with concurrent.futures.ProcessPoolExecutor(3) as pool, open(out, "w") as file:
        rules = dict(zip(EXTRA, pool.map(_one, [(root, day, None, SIZE) for day in EXTRA])))
        print(json.dumps({"rules": rules}), file=file, flush=True)
        mean = {name: np.mean([costs(rules[day][name]) for day in EXTRA]) for name in rules[EXTRA[0]]}
        kept = {kind: min((name for name in mean if name.startswith(kind)), key=mean.get) for kind in ("wait", "share")}
        found = []
        for seed in range(3):
            dice, middle, wide = np.random.default_rng(seed), START.copy(), np.full(len(START), 0.7)
            for turn in range(int(rounds)):
                tries = np.concatenate([middle[None], middle + wide * dice.standard_normal((int(many) - 1, len(START)))])
                jobs = [(root, day, one, SIZE) for one in tries for day in TRAIN]
                paid = np.array([costs(one) for one in pool.map(_one, jobs, chunksize=4)]).reshape(len(tries), -1).mean(1)
                best = tries[np.argsort(paid)[: len(tries) // 4]]
                print(json.dumps({"seed": seed, "turn": turn, "middle": paid[0], "best": paid.min()}), file=file, flush=True)
                middle, wide = best.mean(0), best.std(0) + 0.05
            tuned = float(np.mean([costs(one) for one in pool.map(_one, [(root, day, middle, SIZE) for day in TUNE])]))
            found.append((tuned, middle.tolist()))
            print(json.dumps({"seed": seed, "tuned": tuned, "weights": middle.tolist()}), file=file, flush=True)
        print(json.dumps({"kept": {**kept, "weights": min(found)[1]}, "on the tuning days": {"learned": min(found)[0], **{name: float(np.mean([costs(rules[day][name]) for day in TUNE])) for name in kept.values()}}}), file=file, flush=True)


def judge(root, learned_, out):
    import payday

    kept = [json.loads(line) for line in open(learned_)][-1]["kept"]
    with concurrent.futures.ProcessPoolExecutor(3) as pool, open(out, "x") as file:
        for size in (100, 10):
            days = payday.drawn()
            rules, own = (list(pool.map(_one, [(root, day, one, size) for day in days])) for one in (None, kept["weights"]))
            for day, those, mine in zip(days, rules, own):
                print(json.dumps({"day": day, "size": size, "kept": kept, "learned": mine, **{name: those[name] for name in those}}), file=file, flush=True)


def table(out):
    rows = [json.loads(line) for line in open(out)]
    for size in (100, 10):
        own = [row for row in rows if row["size"] == size]
        kept, dice, found = own[0]["kept"], np.random.default_rng(0), []
        print(f"{size} parties, {len(own)} days: money of what it takes for nothing to wait, minutes the average dollar waited, cost")
        for name in ("learned", kept["wait"], kept["share"]):
            pairs = np.array([row[name] for row in own])
            print(f"  {name:14} {pairs[:, 0].mean():.3f} {pairs[:, 1].mean() / 60:7.1f} {costs(pairs.T).mean():.4f}")
        for name in (kept["wait"], kept["share"]):
            gap = np.array([costs(row[name]) - costs(row["learned"]) for row in own])
            draws = gap[dice.integers(len(gap), size=(DRAWS, len(gap)))].mean(1)
            turned = np.abs((dice.integers(2, size=(DRAWS, len(gap))) * 2 - 1) @ gap) >= abs(gap.sum()) - 1e-12
            found.append(((turned.sum() + 1) / (DRAWS + 1), f"{name}: costs {gap.mean():+.4f} more than the learned rule, 95% {np.quantile(draws, 0.025):+.4f} to {np.quantile(draws, 0.975):+.4f}, more on {(gap > 0).sum()} of {len(gap)} days"))
        worst = 0
        for place, (chance, said) in enumerate(sorted(found)):
            worst = max(worst, min(1, chance * (2 - place)))
            print(f"  {said}, p {worst:.4f} after Holm")


def fetch(root):
    import payday

    for day in EXTRA:
        where = pathlib.Path(root) / day
        if not (where / f"{SIZE}.orders.jsonl").exists():
            where.mkdir(parents=True, exist_ok=True)
            subprocess.run([sys.executable, str(pathlib.Path(payday.HERE).parent / "race" / "stablecoins.py"), str(where), "--from", day, "--days", "1"], check=True)
            payday.extract(where / "days" / f"{day}.parquet", where)


if __name__ == "__main__":
    {"fetch": fetch, "learn": learn, "judge": judge, "table": table}[sys.argv[1]](*sys.argv[2:])
