#!/usr/bin/env python3
"""Does an agent that starts as the schedule come to beat it? Ten seeds, twenty days.

    teach.py fit DAYS ASKED NETS   ten agents from the replays in ASKED, scored on the tuning days
    teach.py test DAYS NETS OUT    every agent on the test days and on 10 April, once
    teach.py table OUT [LEARN]     the comparisons; with LEARN, what `learn.py test` wrote, against its PPO too

ASKED is what `python -m laicai_gym.teach ask DAYS ASKED --seed 1` wrote. OUT has a line
for each day with the mean score of every agent, in dollars: `ahead-N` is seed N's agent
whether or not it passed the gate, and `kept-N` is what the gate let through, the
schedule itself where the agent did not pass. Between `fit` and `test` all ten go through
`python -m laicai_gym.teach gate OTHER_DAYS NETS/ahead-*.npz`; none of them plays otherwise.
The published run was gated on the tuning days, by the gate of before (decision 0048).
"""

import concurrent.futures
import json
import os
import pathlib
import subprocess
import sys

import numpy as np

SEEDS = range(10)
CORES = 2  # The scoring holds twelve games of every market of a day twice over: about 5 GB each.
RULES = ("nothing", "twap", "patient")
ALONE = "2026-04-10"  # No agent had been scored on it. One day decides nothing.
DRAWS = 10_000


def fit(days, asked, nets):
    pathlib.Path(nets).mkdir(parents=True, exist_ok=True)
    env = {**os.environ, "XLA_FLAGS": "--xla_cpu_multi_thread_eigen=false intra_op_parallelism_threads=1", "OMP_NUM_THREADS": "1"}

    def one(seed):
        out = f"{nets}/ahead-{seed}.npz"
        with open(f"{nets}/ahead-{seed}.log", "w") as log:
            subprocess.run([sys.executable, "-m", "laicai_gym.teach", "fit", days, asked, "--seed", str(seed), "--out", out], check=True, env=env, stdout=log)
        print(open(f"{nets}/ahead-{seed}.log").read().strip(), flush=True)

    with concurrent.futures.ThreadPoolExecutor(CORES) as pool:
        list(pool.map(one, SEEDS))


def test(days, nets, out):
    from laicai_gym.benchmark import RULES as KNOWN
    from laicai_gym.benchmark import files, play
    from laicai_gym.teach import Paced, load

    task = Paced()
    agents = {name: KNOWN[name]() for name in RULES}
    kept = {seed: load(f"{nets}/ahead-{seed}.npz", agents["twap"]) for seed in SEEDS}
    agents |= {f"ahead-{seed}": kept[seed].agent for seed in SEEDS}
    passed = [seed for seed in SEEDS if kept[seed].kept]
    with open(out, "x") as file:
        print(json.dumps({"passed": passed, "judged": {seed: [round(kept[seed].gain, 4), round(kept[seed].chance, 4)] for seed in SEEDS}}), file=file, flush=True)
        for day in files(days, "test") + [pathlib.Path(days) / f"{ALONE}.day"]:
            scores = play(task, day, list(agents.values()))
            row = {"day": day.stem, "games": scores.shape[1], "scores": {name: round(float(own.mean()), 4) for name, own in zip(agents, scores)}}
            for seed in SEEDS:
                row["scores"][f"kept-{seed}"] = row["scores"][f"ahead-{seed}" if seed in passed else "twap"]
            print(json.dumps(row), file=file, flush=True)


def table(out, learn=None):
    first, *rows = [json.loads(line) for line in open(out)]
    alone = [row for row in rows if row["day"] == ALONE]
    rows = [row for row in rows if row["day"] != ALONE]
    dice = np.random.default_rng(0)
    print(f"let through by the gate: {len(first['passed'])} of {len(SEEDS)} (seeds {first['passed']})")
    rules = {name: np.array([row["scores"][name] for row in rows]) for name in RULES}
    print(f"\n{len(rows)} days, dollars a game")
    for name, scores in rules.items():
        draws = scores[dice.integers(len(rows), size=(DRAWS, len(rows)))].mean(1)
        print(f"  {name:10} {scores.mean():8.2f}   95% {np.quantile(draws, 0.025):.2f} to {np.quantile(draws, 0.975):.2f}")
    for kind in ("kept", "ahead"):
        own = np.array([[row["scores"][f"{kind}-{seed}"] for seed in SEEDS] for row in rows])
        seeds = own.mean(0)
        print(f"  {kind:10} {own.mean():8.2f}   seeds {' '.join(f'{s:.2f}' for s in seeds)}   spread {seeds.std(ddof=1):.2f}")
        for name in ("twap", "nothing", "patient"):
            gap = own - rules[name][:, None]
            days = dice.integers(len(rows), size=(DRAWS, len(rows)))
            nets = dice.integers(len(SEEDS), size=(DRAWS, len(SEEDS)))
            draws = gap[days[:, :, None], nets[:, None, :]].mean((1, 2))
            chance = min(1, 2 * min((draws <= 0).mean(), (draws >= 0).mean()) + 1 / DRAWS)
            ahead = (gap.mean(1) > 0).sum()
            print(f"    against {name:8} {gap.mean():6.2f}, 95% {np.quantile(draws, 0.025):.2f} to {np.quantile(draws, 0.975):.2f}, p {chance:.4f}, ahead on {ahead} of {len(rows)} days")
    if learn:
        old = {row["day"]: row["scores"] for row in map(json.loads, open(learn)) if row["task"] == "execution"}
        ppo = np.array([[old[row["day"]][f"ppo-{seed}"] for seed in SEEDS] for row in rows])
        print(f"\n  the PPO of before {ppo.mean():6.2f}   spread {ppo.mean(0).std(ddof=1):.2f}, worst seed {ppo.mean(0).min():.2f}")
        for kind in ("kept", "ahead"):
            own = np.array([[row["scores"][f"{kind}-{seed}"] for seed in SEEDS] for row in rows])
            days = dice.integers(len(rows), size=(DRAWS, len(rows)))
            ours, theirs = (dice.integers(len(SEEDS), size=(DRAWS, len(SEEDS))) for _ in range(2))
            draws = own[days[:, :, None], ours[:, None, :]].mean((1, 2)) - ppo[days[:, :, None], theirs[:, None, :]].mean((1, 2))
            ahead = (own.mean(1) > ppo.mean(1)).sum()
            print(f"    {kind} against it {own.mean() - ppo.mean():6.2f}, 95% {np.quantile(draws, 0.025):.2f} to {np.quantile(draws, 0.975):.2f}, ahead on {ahead} of {len(rows)} days, worst seed {own.mean(0).min():.2f}")
    for row in alone:
        scores = row["scores"]
        kept = np.mean([scores[f"kept-{seed}"] for seed in SEEDS])
        ahead = np.mean([scores[f"ahead-{seed}"] for seed in SEEDS])
        print(f"\n{row['day']}, {row['games']} games: twap {scores['twap']:.2f}, kept {kept:.2f}, ahead {ahead:.2f}, nothing {scores['nothing']:.2f}, patient {scores['patient']:.2f}")


if __name__ == "__main__":
    {"fit": fit, "test": test, "table": table}[sys.argv[1]](*sys.argv[2:])
