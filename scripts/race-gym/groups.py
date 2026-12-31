#!/usr/bin/env python3
"""Do copies that play the same market teach PPO better? The rules are in PROTOCOL.md, way 1.

    groups.py choose DAYS OUT       two seeds of each setting, fitted to 6 to 9 March, scored on 10 and 11 March
    groups.py second DAYS OUT       the same for the second round of settings
    groups.py train DAYS NETS       ten seeds of today's PPO and ten of the chosen setting, fitted to all of the training days
    groups.py score DAYS NETS OUT   both on the tuning days, a number for each market
    groups.py table OUT             the comparison

DAYS holds the benchmark's days. The chosen setting is CHOSEN below, written there after `choose`.
"""

import concurrent.futures
import json
import multiprocessing
import os
import pathlib
import sys
import time

import numpy as np

for name in ("OMP_NUM_THREADS", "OPENBLAS_NUM_THREADS"):
    os.environ[name] = "1"
os.environ["XLA_FLAGS"] = "--xla_cpu_multi_thread_eigen=false intra_op_parallelism_threads=1"

CORES = 4
SEEDS = range(10)
# Seeds for choosing are none of those that are compared.
CHOOSING = (100, 101)
TODAY = {}
FIRST = {
    "today": TODAY,
    **{f"group {group}, luck {luck}": {"group": group, "luck": float(luck)} for group in (4, 8, 16) for luck in (0, 1)},
    # Not to be chosen: what the whole score does without groups.
    "no group, luck 1": {"luck": 1.0},
}
# The second round of choosing: a dollar at the end counts as much as one now.
SECOND = {f"no discount, group {group}, luck {luck}": {"discount": 1.0, "group": group, "luck": float(luck)} for group in (1, 8) for luck in (0, 1)}
SETTINGS = {**FIRST, **SECOND}
CHOSEN = "group 8, luck 0"
DRAWS = 10_000


def fitted(days, seed, out, more):
    """One network of PPO for the execution task, with today's settings but for `more`."""
    from laicai_gym import ppo
    from laicai_gym.envs import Games

    began = time.time()
    s = {**ppo.SETTINGS, **ppo.TUNED["execution"], **more}
    env = Games("execution", days, games=s["games"], seed=seed, group=s["group"], threads=1)
    ppo.save(out, ppo.train(env, env.task.heads, env.task.width, seed=seed, **s))
    env.close()
    return round(time.time() - began)


def gained(day, nets):
    """What each network scores at the judging's moments, dollars a game for each market: [net, market]."""
    from laicai_gym import ppo
    from laicai_gym.benchmark import play
    from laicai_gym.tasks import TASKS, Twap
    from laicai_gym.teach import JUDGED

    task = TASKS["execution"]
    each = 2 * len(JUDGED)
    agents = [Twap()] + [ppo.load(net, task.heads) for net in nets]
    return np.array([play(task, day, [agent], JUDGED)[0].reshape(-1, each).mean(1) for agent in agents]).tolist()


def pool():
    return concurrent.futures.ProcessPoolExecutor(CORES, multiprocessing.get_context("spawn"))


def scored(days, nets, workers):
    parts = list(workers.map(gained, days, [nets] * len(days)))
    return np.concatenate(parts, 1), [len(part[0]) for part in parts]


def choose(days, out, settings=FIRST):
    from laicai_gym.benchmark import files

    train = files(days, "train")
    out = pathlib.Path(out)
    out.mkdir(parents=True, exist_ok=True)
    jobs = [(name, seed, str(out / f"{name.replace(' ', '-').replace(',', '')}-{seed}.npz")) for name in settings for seed in CHOOSING]
    with pool() as workers:
        done = [workers.submit(fitted, train[:4], seed, net, SETTINGS[name]) for name, seed, net in jobs]
        for (name, seed, _), one in zip(jobs, done):
            print(f"{name}, seed {seed}: {one.result()} seconds", flush=True)
        scores, _ = scored(train[4:], [net for _, _, net in jobs], workers)
    print(f"twap {scores[0].mean():.2f}, over {scores.shape[1]} markets")
    for name in settings:
        own = [scores[1 + i].mean() for i, job in enumerate(jobs) if job[0] == name]
        print(f"{name:32} {np.mean(own):8.2f}   seeds {' '.join(f'{one:.2f}' for one in own)}")


def train(days, nets):
    from laicai_gym.benchmark import files

    if CHOSEN is None:
        sys.exit("choose first, and write what was chosen into CHOSEN")
    pathlib.Path(nets).mkdir(parents=True, exist_ok=True)
    jobs = [(kind, seed) for seed in SEEDS for kind in ("today", "group")]
    with pool() as workers:
        done = [workers.submit(fitted, files(days, "train"), seed, f"{nets}/{kind}-{seed}.npz", TODAY if kind == "today" else SETTINGS[CHOSEN]) for kind, seed in jobs]
        for job, one in zip(jobs, done):
            print(*job, one.result(), "seconds", flush=True)


def score(days, nets, out):
    from laicai_gym.benchmark import files

    names = [f"{kind}-{seed}" for kind in ("today", "group") for seed in SEEDS]
    with pool() as workers:
        scores, markets = scored(files(days, "tune"), [f"{nets}/{name}.npz" for name in names], workers)
    with open(out, "x") as file:
        json.dump({"markets": markets, "scores": dict(zip(["twap"] + names, scores.tolist()))}, file)


def table(out):
    said = json.load(open(out))
    twap = np.array(said["scores"]["twap"])
    today, group = (np.array([said["scores"][f"{kind}-{seed}"] for seed in SEEDS]) for kind in ("today", "group"))
    dice = np.random.default_rng(0)
    markets = dice.integers(len(twap), size=(DRAWS, len(twap)))
    one, two = (dice.integers(len(SEEDS), size=(DRAWS, len(SEEDS))) for _ in range(2))
    print(f"{len(twap)} markets, dollars a game: twap {twap.mean():.2f}")
    for name, own in (("today", today), ("group", group)):
        print(f"  {name:6} {own.mean():8.2f}   seeds {' '.join(f'{s:.2f}' for s in own.mean(1))}   spread {own.mean(1).std(ddof=1):.2f}")
    draws = np.array([group[b][:, m].mean() - today[a][:, m].mean() for m, a, b in zip(markets, one, two)])
    print(f"  group less today {group.mean() - today.mean():.2f}, 95% {np.quantile(draws, 0.025):.2f} to {np.quantile(draws, 0.975):.2f}")
    draws = np.array([(group[b][:, m] - twap[m]).mean() for m, b in zip(markets, two)])
    print(f"  group less twap  {group.mean() - twap.mean():.2f}, 95% {np.quantile(draws, 0.025):.2f} to {np.quantile(draws, 0.975):.2f}")


if __name__ == "__main__":
    {"choose": choose, "second": lambda days, out: choose(days, out, SECOND), "train": train, "score": score, "table": table}[sys.argv[1]](*sys.argv[2:])
