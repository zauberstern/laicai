#!/usr/bin/env python3
"""Would dropping the weaker half early have saved the search for faster code any time? PROTOCOL.md, way 6.

    looks.py [BUILD RACE LONG]    seconds that a patch takes to build and compare, that 40 groups of a race take, and a long race

Replays the three rounds of docs/bench/faster-looks.jsonl: what `scripts/faster.py look` said of every patch.
"""

import json
import pathlib
import sys

import numpy as np

DRAWS = 10_000
GROUPS = 40  # What every patch was given.
STEPS = (10, 20, 40)  # What all get, then the better half, then the better half of those.


def rounds():
    file = pathlib.Path(__file__).resolve().parents[2] / "docs/bench/faster-looks.jsonl"
    rows = [json.loads(line) for line in open(file)]
    for number in sorted({row["round"] for row in rows}):
        own = [row["looked"] for row in rows if row["round"] == number and "looked" in row]
        yield number, np.array([one["faster"] for one in own]), np.array([one["error"] for one in own])


def replay(gain, error, dice, halving):
    """The gain of the patch that each replay sends to the long race, as far behind the best, and groups raced a patch."""
    left = np.ones((DRAWS, len(gain)), bool)
    sums, weight, raced = np.zeros((DRAWS, len(gain))), np.zeros((DRAWS, len(gain))), 0
    for step in STEPS if halving else (GROUPS,):
        said = gain + error * (GROUPS / step) ** 0.5 * dice.standard_normal(left.shape)
        sums, weight = sums + left * step * said, weight + left * step
        raced += left.sum(1).mean() * step / len(gain)
        means = np.where(left, sums / np.maximum(weight, 1), -np.inf)
        if halving:
            keep = -(-left.sum(1).max() // 2)
            left = means >= np.sort(means, 1)[:, -keep][:, None]
    return gain.max() - gain[means.argmax(1)], raced


def main(build=15.0, race=25.0, long=300.0):
    dice, took = np.random.default_rng(0), {False: 0.0, True: 0.0}
    for number, said, error in rounds():
        # The best of many looks better than it is: drawn together by what the errors say.
        spread = max(said.var(ddof=1) - (error**2).mean(), 0)
        gain = said.mean() + spread / (spread + error**2) * (said - said.mean())
        print(f"round {number}, {len(said)} patches; the best is {gain.max():.1%} faster")
        for halving in (False, True):
            short, raced = replay(gain, error, dice, halving)
            took[halving] += len(said) * (build + race * raced / GROUPS) + long
            print(f"  {'halving' if halving else 'all alike':10} sends one within 1% of the best {np.mean(short <= 0.01):.1%} of the time, {short.mean():.2%} short of it on average, {raced:.0f} groups a patch")
    print(f"machine time: all alike {took[False] / 60:.0f} minutes, halving {took[True] / 60:.0f}, {took[True] / took[False]:.0%} of it")


if __name__ == "__main__":
    main(*map(float, sys.argv[1:]))
