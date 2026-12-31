#!/usr/bin/env python3
"""Does a network that remembers trade better than one that is shown more of the past? PROTOCOL.md, way 9.

    memory.py train DAYS NETS       ten seeds of each kind, fitted to the training days
    memory.py score DAYS NETS OUT   all of them on the tuning days, a number for each market
    memory.py table OUT

`today` is the published PPO, `past` the same with more prices and sizes of the past beside what it
is shown, and `memory` the same with a gated unit of 64.
"""

import json
import pathlib
import sys

import numpy as np

import groups

KINDS = ("today", "past", "memory")
SEEDS = range(10)
BACK = (1, 2, 5, 10, 20, 40)
MEMORY = 64


class Longer:
    """Puts the middle price and the balance of the best sizes of so many
    steps ago beside the features. A game's first step stands for what was before it."""

    more = 2 * len(BACK)

    def __init__(self):
        self.held, self.left = [], None

    def __call__(self, features, begins):
        if begins:
            self.held = []
        self.held.append(features[:, [0, 2]])
        del self.held[: -BACK[-1] - 1]
        now = self.held[-1]
        ago = [self.held[max(-1 - back, -len(self.held))] for back in BACK]
        return np.concatenate([features, *[np.stack([np.clip((now[:, 0] - one[:, 0]) * 20, -5, 5), one[:, 1]], 1) for one in ago]], 1)


class Past:
    """The games, with the past beside what they show."""

    def __init__(self, env):
        self.env, self.longer = env, Longer()

    def __getattr__(self, name):
        return getattr(self.env, name)

    def reset(self):
        return self.longer(self.env.reset(), True)

    def step(self, choices):
        features, reward, over = self.env.step(choices)
        return self.longer(features, over), reward, over


class Shown:
    """An agent that was trained on `Past`."""

    def __init__(self, agent):
        self.agent, self.longer, self.left = agent, Longer(), -1

    def __call__(self, seen, at, features):
        left = int(seen[0, at["left"]])
        features = self.longer(features, left >= self.left)
        self.left = left
        return self.agent(seen, at, features)


def fitted(days, kind, seed, out):
    from laicai_gym import ppo
    from laicai_gym.envs import Games

    s = {**ppo.SETTINGS, **ppo.TUNED["execution"], "memory": MEMORY * (kind == "memory")}
    env = Games("execution", days, games=s["games"], seed=seed, threads=1)
    width = env.task.width
    if kind == "past":
        env, width = Past(env), width + Longer.more
    ends = []
    ppo.save(out, ppo.train(env, env.task.heads, width, seed=seed, report=ends.append, **s))
    env.close()
    return ends[-1]


def gained(day, nets):
    from laicai_gym import ppo
    from laicai_gym.benchmark import play
    from laicai_gym.tasks import TASKS, Twap
    from laicai_gym.teach import JUDGED

    task, scores = TASKS["execution"], []
    for net in [None, *nets]:
        agent = Twap() if net is None else ppo.load(net, task.heads)
        if net and pathlib.Path(net).name.startswith("past"):
            agent = Shown(agent)
        scores.append(play(task, day, [agent], JUDGED)[0].reshape(-1, 2 * len(JUDGED)).mean(1).tolist())
    return scores


def train(days, nets):
    from laicai_gym.benchmark import files

    pathlib.Path(nets).mkdir(parents=True, exist_ok=True)
    with groups.pool() as workers:
        jobs = [(kind, seed, workers.submit(fitted, files(days, "train"), kind, seed, f"{nets}/{kind}-{seed}.npz")) for seed in SEEDS for kind in KINDS if not pathlib.Path(f"{nets}/{kind}-{seed}.npz").exists()]
        for kind, seed, one in jobs:
            print(kind, seed, one.result(), flush=True)


def score(days, nets, out):
    from laicai_gym.benchmark import files

    names = [f"{kind}-{seed}" for kind in KINDS for seed in SEEDS]
    with groups.pool() as workers:
        parts = list(workers.map(gained, files(days, "tune"), [[f"{nets}/{name}.npz" for name in names]] * len(files(days, "tune"))))
    scores = np.concatenate(parts, 1)
    with open(out, "x") as file:
        json.dump({"scores": dict(zip(["twap", *names], scores.tolist()))}, file)


def table(out):
    said = json.load(open(out))["scores"]
    kinds = {kind: np.array([said[f"{kind}-{seed}"] for seed in SEEDS]) for kind in KINDS}
    twap, dice = np.array(said["twap"]), np.random.default_rng(0)
    print(f"{len(twap)} markets, dollars a game: twap {twap.mean():.2f}")
    for kind, own in kinds.items():
        print(f"  {kind:6} {own.mean():8.2f}   seeds {' '.join(f'{one:.2f}' for one in own.mean(1))}")
    for one, two in (("memory", "past"), ("memory", "today"), ("past", "today")):
        a, b, draws = kinds[one], kinds[two], []
        for which in dice.integers(len(twap), size=(groups.DRAWS, len(twap))):
            draws.append(a[dice.integers(len(a), size=len(a))][:, which].mean() - b[dice.integers(len(b), size=len(b))][:, which].mean())
        print(f"  {one} less {two}: {a.mean() - b.mean():+.2f}, 95% {np.quantile(draws, 0.025):+.2f} to {np.quantile(draws, 0.975):+.2f}")


if __name__ == "__main__":
    {"train": train, "score": score, "table": table}[sys.argv[1]](*sys.argv[2:])
