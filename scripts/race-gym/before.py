#!/usr/bin/env python3
"""Is the training ground as fast as it was? The same work on two releases, taking turns.

    before.py race OUT NAME=CHECKOUT:BINARY NAME=CHECKOUT:BINARY
    before.py table OUT

Each side runs its own checkout's Python with its own release build: `laicai.py` of this directory, on eight
markets of DAY, 64 games for steps alone and 1,024 for training, as in the published race.
Ten rounds, who goes first drawn by lot. PY_LAICAI is the Python for both. Nothing
else may run.
"""

import json
import os
import pathlib
import random
import statistics
import sys

import race


def run(out, *sides):
    dice = random.Random(3)
    for mode, games in (("steps", 64), ("train", 1024)):
        runners = {}
        for side in sides:
            name, _, places = side.partition("=")
            checkout, _, binary = places.partition(":")
            os.environ["PYTHONPATH"], os.environ["LAICAI"] = str(pathlib.Path(checkout) / "extensions/gym"), binary
            runners[name] = race.Runner("laicai", mode, games)
        for number in range(race.ROUNDS):
            for name in dice.sample(list(runners), len(runners)):
                race.write(out, round=number, **{**runners[name].turn(), "side": name})
        for runner in runners.values():
            runner.stop()


def table(out):
    speeds, dice = {}, random.Random(4)
    for row in map(json.loads, open(out)):
        speeds.setdefault(row["mode"], {}).setdefault(row["side"], []).append(row["steps"] / row["seconds"])
    for mode, sides in speeds.items():
        (old, a), (new, b) = sides.items() if list(sides)[0] == "before" else list(sides.items())[::-1]
        for name, own in ((old, a), (new, b)):
            print(f"{mode:6} {name:8} {statistics.mean(own):10,.0f} steps a second, {min(own):,.0f} to {max(own):,.0f}")
        ratios = [y / x for x, y in zip(a, b)]
        means = sorted(statistics.mean(dice.choices(ratios, k=len(ratios))) for _ in range(10_000))
        print(f"{mode:6} {new} / {old}: {statistics.mean(ratios):.3f}, 95% {means[250]:.3f} to {means[9749]:.3f}")


if __name__ == "__main__":
    {"race": run, "table": table}[sys.argv[1]](*sys.argv[2:])
