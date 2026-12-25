#!/usr/bin/env python3
"""Do agents learn anything on laicai's gym? Ten seeds, twenty unseen days.

    learn.py train DAYS NETS     ten networks for each task, on the training days
    learn.py test DAYS NETS OUT  every agent on the test days, once
    learn.py table OUT           the comparisons, from OUT alone

The settings were chosen on the tuning days and are frozen here. OUT has a
line for each task and day with the mean score of every agent, in dollars.
"""

import concurrent.futures
import json
import os
import pathlib
import subprocess
import sys

import numpy as np

SEEDS = range(10)
CORES = 4
PPO = {"maker": {}, "execution": {}}
COMPARED = [("maker", "nothing"), ("maker", "lean"), ("execution", "nothing"), ("execution", "twap"), ("execution", "patient")]
DRAWS = 10_000


def train(days, nets):
    pathlib.Path(nets).mkdir(parents=True, exist_ok=True)
    env = {**os.environ, "XLA_FLAGS": "--xla_cpu_multi_thread_eigen=false intra_op_parallelism_threads=1", "OMP_NUM_THREADS": "1"}

    def one(job):
        task, seed = job
        flags = [word for name, value in PPO[task].items() for word in ("--" + name, str(value))]
        out = f"{nets}/{task}-{seed}.npz"
        with open(f"{nets}/{task}-{seed}.log", "w") as log:
            subprocess.run([sys.executable, "-m", "laicai_gym.ppo", days, task, "--seed", str(seed), "--out", out, *flags], check=True, env=env, stdout=log)
        print(out, flush=True)

    with concurrent.futures.ThreadPoolExecutor(CORES) as pool:
        list(pool.map(one, [(task, seed) for task in PPO for seed in SEEDS]))


def test(days, nets, out):
    from laicai_gym.benchmark import RULES, files, play
    from laicai_gym.ppo import load
    from laicai_gym.tasks import TASKS

    rules = {task: ["nothing"] + [rule for t, rule in COMPARED if t == task and rule != "nothing"] for task in PPO}
    with open(out, "x") as file:
        for task in PPO:
            agents = {name: RULES[name]() for name in rules[task]}
            agents |= {f"ppo-{seed}": load(f"{nets}/{task}-{seed}.npz", TASKS[task].heads) for seed in SEEDS}
            for day in files(days, "test"):
                scores = play(task, day, list(agents.values()))
                row = {"task": task, "day": day.stem, "games": scores.shape[1]}
                row["scores"] = {name: round(float(own.mean()), 4) for name, own in zip(agents, scores)}
                print(json.dumps(row), file=file, flush=True)


def table(out):
    rows = [json.loads(line) for line in open(out)]
    dice = np.random.default_rng(0)
    found = []
    for task in PPO:
        own = [row["scores"] for row in rows if row["task"] == task]
        ppo = np.array([[day[f"ppo-{seed}"] for seed in SEEDS] for day in own])
        rules = {name: np.array([day[name] for day in own]) for name in own[0] if not name.startswith("ppo")}
        print(f"\n{task}, {len(own)} days, dollars a game")
        for name, scores in rules.items():
            draws = scores[dice.integers(len(own), size=(DRAWS, len(own)))].mean(1)
            print(f"  {name:10} {scores.mean():8.2f}   95% {np.quantile(draws, 0.025):.2f} to {np.quantile(draws, 0.975):.2f}")
        seeds = ppo.mean(0)
        spread, distance = seeds.std(ddof=1), seeds.mean() - rules["nothing"].mean()
        print(f"  {'ppo':10} {ppo.mean():8.2f}   seeds {' '.join(f'{s:.2f}' for s in seeds)}")
        print(f"  spread between seeds {spread:.2f}, distance from doing nothing {distance:.2f}")
        for name in (rule for t, rule in COMPARED if t == task):
            gap = ppo - rules[name][:, None]
            days = dice.integers(len(own), size=(DRAWS, len(own)))
            nets = dice.integers(len(seeds), size=(DRAWS, len(seeds)))
            draws = gap[days[:, :, None], nets[:, None, :]].mean((1, 2))
            below, above = (draws <= 0).mean(), (draws >= 0).mean()
            found.append((min(1, 2 * min(below, above) + 1 / DRAWS), task, name, gap.mean(), draws))
        # Not among the five: whether anything at all beats doing nothing.
        for name, scores in rules.items():
            if name != "nothing":
                gap = scores - rules["nothing"]
                draws = gap[dice.integers(len(own), size=(DRAWS, len(own)))].mean(1)
                print(f"  {name} against nothing {gap.mean():.2f}, 95% {np.quantile(draws, 0.025):.2f} to {np.quantile(draws, 0.975):.2f}")
    print("\nPPO against each, 95% intervals of their own and p corrected for five by Holm")
    worst = 0.0
    for place, (chance, task, name, gap, draws) in enumerate(sorted(found, key=lambda f: f[0])):
        worst = max(worst, min(1, chance * (len(found) - place)))
        print(f"  {task:10} {name:8} {gap:8.2f}, {np.quantile(draws, 0.025):.2f} to {np.quantile(draws, 0.975):.2f}, p {worst:.4f}")


if __name__ == "__main__":
    {"train": train, "test": test, "table": table}[sys.argv[1]](*sys.argv[2:])
