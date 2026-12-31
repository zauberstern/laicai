#!/usr/bin/env python3
"""How often is a gate fooled, and how large an edge does it see? The rules are in PROTOCOL.md, way 3.

    gate.py play DAYS NETS OUT    ten fitted agents and TWAP on the gate's days, a number for each market
    gate.py known DAYS OUT        a rule that wastes money, and TWAP and the rule itself held against it
    gate.py table OUT             families made of those numbers, with the edges taken out and others planted

NETS holds ahead-0.npz to ahead-9.npz. What a family of ten gains on a day is what the ten did gain on a
recorded day, less what each gained on average: so days differ as recorded days do, agents win and lose
together as they did, and no agent has an edge but the one it is given.
"""

import concurrent.futures
import json
import os
import pathlib
import sys

for name in ("OMP_NUM_THREADS", "OPENBLAS_NUM_THREADS"):
    os.environ[name] = "1"

import numpy as np

from laicai_gym.gate import LEVEL, chances
from later import AFTER, GATE

SEEDS = range(10)
FAMILIES = 2_000
EDGES = (0.25, 0.5, 1, 2, 3, 4, 6)


def one(day, nets):
    from laicai_gym.benchmark import play
    from laicai_gym.tasks import Twap
    from laicai_gym.teach import Paced, load

    agents = [Twap()] + [load(f"{nets}/ahead-{seed}.npz", Twap()).agent for seed in SEEDS]
    scores = [play(Paced(), day, [agent], AFTER, threads=1)[0].reshape(-1, 4).mean(1) for agent in agents]
    return [(own - scores[0]).tolist() for own in scores[1:]], scores[0].tolist()


def play_all(days, nets, out):
    files = [pathlib.Path(days) / f"{day}.day" for day in GATE]
    with concurrent.futures.ProcessPoolExecutor(3) as pool, open(out, "x") as file:
        for path, (gains, twap) in zip(files, pool.map(one, files, [nets] * len(files))):
            print(json.dumps({"day": path.stem, "gains": gains, "twap": twap}), file=file, flush=True)


def wasted(day):
    from laicai_gym.benchmark import play
    from laicai_gym.tasks import Nothing, Twap
    from laicai_gym.teach import Paced

    # One after another: a day's games for one agent take about 2 GB.
    return [play(Paced(), day, [agent], AFTER, threads=1)[0].mean() for agent in (Nothing(), Twap(), Nothing())]


def known(days, out):
    """Doing nothing is known to cost more than the schedule (docs/benchmarks/gym.md)."""
    with concurrent.futures.ProcessPoolExecutor(3) as pool:
        scores = np.array(list(pool.map(wasted, [pathlib.Path(days) / f"{day}.day" for day in GATE]))).T
    better, same = chances(scores[1:] - scores[0])
    said = {"nothing": scores[0].mean(), "twap": scores[1].mean(), "chance of twap": better, "chance of the rule itself": same}
    pathlib.Path(out).write_text(json.dumps({name: round(float(one), 5) for name, one in said.items()}) + "\n")
    print(open(out).read())


def old(gains, dice, draws=400):
    """The gate there was: 95 of 100 resamplings of the markets are above nothing."""
    pool = gains.reshape(len(gains), -1)
    picks = dice.integers(pool.shape[1], size=(draws, pool.shape[1]))
    return np.quantile(pool[:, picks].mean(2), 0.05, axis=1) > 0


def table(out):
    rows = [json.loads(line) for line in open(out)]
    gains = np.array([row["gains"] for row in rows]).transpose(1, 0, 2)  # [agent, day, market]
    days = gains.mean(2)
    print(f"{gains.shape[1]} days of {gains.shape[2]} markets; twap {np.mean([row['twap'] for row in rows]):.2f} dollars a game")
    print("the ten agents, dollars a game more than twap: " + " ".join(f"{one:+.2f}" for one in days.mean(1)))
    print("  chances of the new gate: " + " ".join(f"{one:.3f}" for one in chances(days)))
    print("  the old gate lets through: " + " ".join(str(seed) for seed in SEEDS if old(gains, np.random.default_rng(0), 10_000)[seed]))
    print(f"a day's gain differs from the next day's by {days.std(1, ddof=1).mean():.2f}, and by {(gains.std(2, ddof=1) / gains.shape[2] ** 0.5).mean():.2f} if it were for the markets alone")
    level = gains - days.mean(1)[:, None, None]
    dice = np.random.default_rng(1)
    print(f"\n{FAMILIES} families of ten; how often anybody without an edge gets through, new gate and old")
    for count in (3, 5, 8, 12, 20):
        new = before = 0
        for _ in range(FAMILIES):
            family = level[:, dice.integers(level.shape[1], size=count)]
            new += (chances(family.mean(2)) <= LEVEL).any()
            before += old(family, dice, 200).any()
        print(f"  {count:2} days: {new / FAMILIES:.3f}   {before / FAMILIES:.3f}")
    print("\nhow often an agent with an edge gets through, among nine without, new gate")
    print("  days " + " ".join(f"{f'${edge}':>6}" for edge in EDGES))
    for count in (5, 8, 12, 20):
        seen = []
        for edge in EDGES:
            found = 0
            for n in range(FAMILIES // 4):
                family = level[:, dice.integers(level.shape[1], size=count)].mean(2)
                family[n % 10] += edge
                found += chances(family)[n % 10] <= LEVEL
            seen.append(found / (FAMILIES // 4))
        print(f"  {count:4} " + " ".join(f"{one:6.2f}" for one in seen))


if __name__ == "__main__":
    {"play": play_all, "known": known, "table": table}[sys.argv[1]](*sys.argv[2:])
