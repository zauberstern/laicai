"""Does the market move when an agent buys a lot, and does it move the way
markets do? The test of the LOB-Impact Benchmark (arXiv 2610.27100), played
in `laicai gym`.

    python impact.py day.rows day.day out.jsonl

An agent buys, or sells, in a hundred equal steps, and then does nothing for
ten times as long. The same game with nobody in it is the recording, so what
the agent did to the middle price is known in every game and not only on
average. Three markets: the recording as it is, which cannot answer, and two
that react with `--impact`, one that forgets and one that does not.

What was traded, and between which prices, is read from the rows the day was
built from. The size that moves the price ten ticks follows from both, so that
the law's factor should come out as `--aim`.
"""

import argparse
import json
import math

import numpy as np
from laicai_gym.client import Server

CHILDREN, AFTER = 100, 10
ROW = np.dtype([("at", "<u8")] + [(n, "<u4") for n in ("market", "price", "quantity", "says")])


def play(day, flags, step_ms, starts, child):
    """The middle price after every step, in game by step: bought, sold and
    left alone, for each start."""
    steps = CHILDREN * (1 + AFTER)
    sides = (1, -1, 0)
    games = len(starts) * len(sides)
    paths = np.zeros((games, steps + 1))
    moves = np.zeros((games, 1, 5), "<i8")
    traded = np.zeros(games)
    # One step more, so that what is closed at the end is not looked at.
    with Server([day], games=games, steps=steps + 1, step_ms=step_ms, hold=2**31, **flags) as server:
        begin = [(n, 0, 0, at, 1, [0]) for n, at in enumerate(np.repeat(starts, len(sides)))]
        seen = server.start(begin)
        middle, position = server.at["middle"], server.at["position"]
        paths[:, 0] = seen[:, 0, middle] / 2
        for step in range(steps):
            moves[:] = 0
            if step < CHILDREN:
                # Far enough across to trade with whoever is there.
                moves[0::3, 0, :2] = 400, child
                moves[1::3, 0, 2:4] = 400, child
                moves[:, 0, 4] = 1
            seen = server.step(moves)
            paths[:, step + 1] = seen[:, 0, middle] / 2
            if step == CHILDREN - 1:
                traded = np.abs(seen[:, 0, position])
        for game in range(games):
            server.check(game)
    return paths.reshape(len(starts), 3, -1), traded.reshape(len(starts), 3)


def law(impact, share):
    """The exponent and the factor of I = Y * sigma * share ** delta, by the
    paper's estimator: means of eighteen bins of size, and a line through
    the logarithms of the positive ones."""
    bins = np.array_split(np.arange(1, CHILDREN + 1), 18)
    size = np.array([share[b - 1].mean() for b in bins])
    mean = np.array([impact[:, b].mean() for b in bins])
    good = mean > 0
    if good.sum() < 3:
        return None, None
    delta, log = np.polyfit(np.log(size[good]), np.log(mean[good]), 1)
    middle = math.sqrt(size[0] * size[-1])
    return float(delta), float(math.exp(log) * middle ** (delta - 0.5))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("rows")
    parser.add_argument("day")
    parser.add_argument("out")
    parser.add_argument("--tick", type=float, default=25)
    parser.add_argument("--part", type=float, default=0.1, help="of what is traded")
    parser.add_argument("--aim", type=float, default=0.75)
    parser.add_argument("--games", type=int, default=60)
    parser.add_argument("--steps", type=int, nargs="+", default=[1000, 3000], metavar="MS")
    asked = parser.parse_args()
    head = np.fromfile(asked.rows, "<u8", count=3, offset=20)
    rows = np.fromfile(asked.rows, ROW, offset=44)
    trades = rows[rows["says"] >= 3]
    volume, whole = int(trades["quantity"].sum()), int(head[2] - head[1])
    # One trade in ten thousand at each end may be a mistake.
    low, high = np.quantile(trades["price"], [0.0001, 0.9999])
    # Parkinson's estimate of the volatility, from high and low.
    sigma = (high - low) / math.sqrt(4 * math.log(2))
    ten = max(1, round(volume * (10 * asked.tick / (asked.aim * sigma)) ** 2))
    with open(asked.out, "a") as out:
        for step_ms in asked.steps:
            child = round(volume / whole * step_ms * asked.part)
            if child == 0:
                parser.error("too little is traded here for a hundred steps")
            last = whole - step_ms * (CHILDREN * (1 + AFTER) + 2)
            starts = np.linspace(60_000, last, asked.games).astype(int).tolist()
            markets = {
                "recording": {},
                "reacts": {"impact": ten},
                "reacts and forgets": {"impact": ten, "impact_fades": 100 * step_ms},
            }
            for name, flags in markets.items():
                paths, traded = play(asked.day, flags, step_ms, starts, child)
                moved = (paths[:, 0] - paths[:, 1]) / 2 / sigma
                alone = paths[:, 2]
                share = child * np.arange(1, CHILDREN + 1) / volume
                dice = np.random.default_rng(1)
                again = [law(moved[dice.integers(0, len(moved), len(moved))], share) for _ in range(1000)]
                again = np.array([a for a in again if a[0] is not None])
                delta, factor = law(moved, share)
                # Below this the paper takes it for no law at all.
                found = factor is not None and factor >= 0.05
                path = moved.mean(axis=0)
                peak = path[CHILDREN]
                said = {
                    "market": name, "step_ms": step_ms, "games": len(starts), "child": child,
                    "for_ten": ten, "filled": float(traded[:, :2].mean() / (child * CHILDREN)),
                    "law": found, "delta": delta, "factor": factor,
                    "between": np.quantile(again, [0.025, 0.975], axis=0).T.tolist() if len(again) else None,
                    "peak_in_ticks": float(peak * sigma / asked.tick),
                    "left": {n: float(path[CHILDREN * (1 + n)] / peak) if peak else None for n in (1, 2, 5, 10)},
                    "alone_moved_in_ticks": float(np.abs(alone[:, CHILDREN] - alone[:, 0]).mean() / asked.tick),
                }
                print(json.dumps(said), file=out, flush=True)
                print(json.dumps(said))


if __name__ == "__main__":
    main()
