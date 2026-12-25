#!/usr/bin/env python3
"""The race of the training ground: laicai's gym against JaxMARL-HFT, ABIDES
and tradefloor. README.md says how to set it up and what a unit is.

    race.py scout OUT    finds each side's fastest number of environments
    race.py run OUT      ten rounds, the sides taking turns in every round
    race.py table OUT    ratios with their intervals, from OUT alone

OUT is a file of one line a turn. Where things are comes from the
environment: DAY, LOBSTER, JAXMARL, ABIDES, and a Python for each of the
sides in PY_LAICAI, PY_JAXMARL, PY_ABIDES and PY_TRADEFLOOR.
"""

import json
import os
import pathlib
import random
import statistics
import subprocess
import sys

HERE = pathlib.Path(__file__).parent
CORES = 4
ROUNDS = 10
GAMES = {"laicai": (16, 64, 256, 1024), "JaxMARL-HFT": (4, 16, 64, 256)}


def command(side, mode, envs):
    at = lambda name: os.environ[name]
    if side == "laicai":
        return [at("PY_LAICAI"), "laicai.py", at("DAY"), mode, envs, CORES]
    if side == "JaxMARL-HFT":
        return [at("PY_JAXMARL"), "jaxmarl.py", at("JAXMARL"), at("LOBSTER"), mode, envs, CORES]
    if side == "ABIDES":
        return [at("PY_ABIDES"), "others.py", "abides", at("ABIDES"), 40, CORES]
    return [at("PY_TRADEFLOOR"), "others.py", "tradefloor", CORES]


class Runner:
    def __init__(self, side, mode, envs=CORES):
        words = [str(word) for word in command(side, mode, envs)]
        self.process = subprocess.Popen(words, cwd=HERE, stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, text=True)
        self.about = {"side": side, "mode": mode, "envs": envs}
        self.hear("ready")

    def hear(self, word):
        for line in self.process.stdout:
            if line.startswith("{") and word in (said := json.loads(line)):
                return said
        raise RuntimeError(f"{self.about} ended with {self.process.wait()}")

    def turn(self):
        self.process.stdin.write("go\n")
        self.process.stdin.flush()
        return {**self.about, **self.hear("steps")}

    def stop(self):
        self.process.stdin.close()
        self.process.wait()


def write(out, **row):
    print(json.dumps(row), flush=True)
    with open(out, "a") as file:
        file.write(json.dumps(row) + "\n")


def scout(out):
    for mode in ("steps", "train"):
        for side, sizes in GAMES.items():
            for envs in sizes:
                runner = Runner(side, mode, envs)
                for _ in range(2):
                    write(out, what="scout", **runner.turn())
                runner.stop()


def rows(out, what):
    return [row for row in map(json.loads, open(out)) if row["what"] == what]


def fastest(out, side, mode):
    speeds = {}
    for row in rows(out, "scout"):
        if (row["side"], row["mode"]) == (side, mode):
            speeds.setdefault(row["envs"], []).append(row["steps"] / row["seconds"])
    return max(speeds, key=lambda envs: statistics.mean(speeds[envs]))


def run(out):
    dice = random.Random(1)
    for mode, others in (("steps", ["ABIDES", "tradefloor"]), ("train", [])):
        runners = [Runner(side, mode, fastest(out, side, mode)) for side in GAMES] + [Runner(side, mode) for side in others]
        for number in range(ROUNDS):
            for runner in dice.sample(runners, len(runners)):
                write(out, what="race", round=number, **runner.turn())
        for runner in runners:
            runner.stop()


def table(out):
    speeds = {}
    for row in rows(out, "race"):
        speeds.setdefault((row["mode"], row["side"]), {})[row["round"]] = row["steps"] / row["seconds"]
    for (mode, side), own in speeds.items():
        print(f"{mode:6} {side:12} {statistics.mean(own.values()):12,.1f} steps a second, {min(own.values()):,.1f} to {max(own.values()):,.1f}")
    dice = random.Random(2)
    for mode in ("steps", "train"):
        found = []
        for (other_mode, side), own in speeds.items():
            if other_mode == mode and side != "laicai":
                ratios = [speeds[mode, "laicai"][r] / own[r] for r in sorted(own)]
                means = sorted(statistics.mean(dice.choices(ratios, k=len(ratios))) for _ in range(10_000))
                # How often a resample puts the slower side ahead, for both tails.
                rare = min(sum(m <= 1 for m in means), sum(m >= 1 for m in means))
                found.append((min(1, (1 + 2 * rare) / 10_001), side, statistics.mean(ratios), means))
        worst = 0.0
        for place, (chance, side, mean, means) in enumerate(sorted(found, key=lambda f: f[0])):
            worst = max(worst, min(1, chance * (len(found) - place)))
            low, high = (means[int(q * 9_999)] for q in (0.025 / len(found), 1 - 0.025 / len(found)))
            print(f"{mode:6} laicai / {side:12} {mean:10.2f}, {low:.2f} to {high:.2f} (95% for all {len(found)} together), Holm p {worst:.4f}")


if __name__ == "__main__":
    {"scout": scout, "run": run, "table": table}[sys.argv[1]](sys.argv[2])
