#!/usr/bin/env python3
"""Does a maker who learned opposite a trader who learns lose less to the next one? PROTOCOL.md, way 7.

    rivals.py train DAYS NETS       five seeds: makers alone and hardened, and a fresh trader against each
    rivals.py score DAYS NETS OUT   every maker on the tuning days, by itself and opposite its own fresh trader
    rivals.py table OUT
"""

import json
import pathlib
import sys

import numpy as np

import groups
from laicai_gym.tasks import SHARE, TICK, Maker

SEEDS = range(5)
KINDS = ("alone", "hardened")
HALF = 1_000_000  # Steps. A maker has two halves, a trader one.
COLUMNS = ("spread", "bid", "ask")


class Trader(Maker):
    """The maker's opponent: at any second it takes 100 shares, buying or
    selling at the best price across, or does nothing. Same book, same
    limits, same fees, paid what it earns itself."""

    name = "trader"
    heads = (3,)

    def moves(self, seen, at, choices):
        choice, out = choices[:, 0], np.zeros((len(choices), 1, 5), np.int64)
        across = np.maximum(seen[:, at["ask0_price"]] - seen[:, at["bid0_price"]], TICK) // TICK
        out[:, 0, 0] = out[:, 0, 2] = across
        out[:, 0, 1], out[:, 0, 3] = (choice == 1) * 100 * SHARE, (choice == 2) * 100 * SHARE
        out[:, 0, 4] = choice > 0
        return out


def learned(task, days, seed, out, steps=HALF, start=None, others=()):
    """PPO for `task`, going on from `start` if there is one. What was made before is kept."""
    if pathlib.Path(out).exists():
        return {"mean_end": None}
    from laicai_gym import ppo
    from laicai_gym.envs import Games

    s = {**ppo.SETTINGS, **ppo.TUNED["maker"], "steps": steps}
    env = Games(task, days, games=s["games"], seed=seed, threads=1, others=others)
    ends = []
    begin = start and ppo.load(start, task.heads).params["choice"]
    ppo.save(out, ppo.train(env, task.heads, task.width, seed=seed, start=begin, report=ends.append, **s))
    env.close()
    return ends[-1]


def seat(task, path, share):
    from laicai_gym import ppo

    return (task, ppo.load(path, task.heads), share)


def one(days, seed, nets):
    """All of a seed, one after the other."""
    maker, trader, name, said = Maker(), Trader(), lambda what: f"{nets}/{what}-{seed}.npz", {}
    said["first"] = learned(maker, days, seed, name("first"))
    said["alone"] = learned(maker, days, 1000 + seed, name("alone"), start=name("first"))
    said["sparring"] = learned(trader, days, 2000 + seed, name("sparring"), others=[seat(maker, name("first"), 1)])
    said["hardened"] = learned(maker, days, 1000 + seed, name("hardened"), start=name("first"), others=[seat(trader, name("sparring"), 0.5)])
    for kind in KINDS:
        said[f"against {kind}"] = learned(trader, days, 3000 + seed, name(f"against-{kind}"), others=[seat(maker, name(kind), 1)])
    return {what: one["mean_end"] for what, one in said.items()}


def train(days, nets):
    from laicai_gym.benchmark import files

    pathlib.Path(nets).mkdir(parents=True, exist_ok=True)
    with groups.pool() as workers:
        done = [workers.submit(one, files(days, "train"), seed, nets) for seed in SEEDS]
        for seed, each in zip(SEEDS, done):
            print(json.dumps({"seed": seed, **each.result()}), flush=True)


class Watched:
    """An agent, and what the book looked like and how often it quoted."""

    def __init__(self, agent):
        self.agent, self.quotes, self.looks = agent, [], []

    def __call__(self, seen, at, features):
        choices = self.agent(seen, at, features)
        self.quotes.append(float((choices > 0).mean()))
        two = (seen[:, at["bid0_price"]] > 0) & (seen[:, at["ask0_price"]] > 0)
        self.looks.append([float(row[two].mean()) for row in (seen[:, at["ask0_price"]] - seen[:, at["bid0_price"]], seen[:, at["bid0_size"]], seen[:, at["ask0_size"]])])
        return choices

    def said(self):
        return {"quotes": float(np.mean(self.quotes)), **dict(zip(COLUMNS, np.mean(self.looks, 0).tolist()))}


def day(path, nets):
    from laicai_gym import ppo
    from laicai_gym.benchmark import play
    from laicai_gym.tasks import Nothing
    from laicai_gym.teach import JUDGED

    maker, trader, out = Maker(), Trader(), {}
    for kind in ("nothing", *KINDS):
        for seed in SEEDS:
            own = Nothing() if kind == "nothing" else ppo.load(f"{nets}/{kind}-{seed}.npz", maker.heads)
            for how, others in (("recording", ()), ("opposite", [] if kind == "nothing" else [seat(trader, f"{nets}/against-{kind}-{seed}.npz", 1)])):
                if kind == "nothing" and (seed or how == "opposite"):
                    continue
                agent = Watched(own)
                scores = play(maker, path, [agent], JUDGED, others=others)[0].reshape(-1, len(JUDGED)).mean(1)
                out[f"{kind}-{seed} {how}"] = {"scores": scores.round(4).tolist(), **agent.said()}
    return out


def score(days, nets, out):
    from laicai_gym.benchmark import files

    tune = files(days, "tune")
    with groups.pool() as workers, open(out, "x") as file:
        for path, said in zip(tune, workers.map(day, tune, [nets] * len(tune))):
            print(json.dumps({"day": path.stem, "agents": said}), file=file, flush=True)


def table(out):
    rows, dice = [json.loads(line) for line in open(out)], np.random.default_rng(0)
    got = {}
    for name in rows[0]["agents"]:
        parts = [row["agents"][name] for row in rows]
        got[name] = (np.concatenate([part["scores"] for part in parts]), {what: np.mean([part[what] for part in parts]) for what in ("quotes", *COLUMNS)})
    plain = got["nothing-0 recording"][1]
    kinds = {(kind, how): [got[f"{kind}-{seed} {how}"] for seed in SEEDS] for kind in KINDS for how in ("recording", "opposite")}
    print(f"{len(got['nothing-0 recording'][0])} markets, dollars a game")
    for (kind, how), own in kinds.items():
        about = {what: np.mean([one[1][what] for one in own]) for what in ("quotes", *COLUMNS)}
        print(f"  {kind:8} {how:9} {np.mean([one[0] for one in own]):8.2f}   each {' '.join(f'{one[0].mean():.2f}' for one in own)}   quotes {about['quotes']:.0%}   "
              + ", ".join(f"{what} {about[what] / plain[what] - 1:+.0%}" for what in COLUMNS) + " beside the recording")
    lost = {kind: np.array([a[0] - b[0] for a, b in zip(kinds[kind, "recording"], kinds[kind, "opposite"])]) for kind in KINDS}
    sums = {
        "opposite its fresh trader": [np.array([one[0] for one in kinds[kind, "opposite"]]) for kind in KINDS],
        "on the recording": [np.array([one[0] for one in kinds[kind, "recording"]]) for kind in KINDS],
        "lost to the trader, less is better": [lost[kind] for kind in KINDS],
    }
    for what, (alone, hard) in sums.items():
        draws = []
        for which in dice.integers(alone.shape[1], size=(groups.DRAWS, alone.shape[1])):
            seeds = dice.integers(len(SEEDS), size=len(SEEDS))  # A hardened maker began as its own seed's.
            draws.append((hard[seeds] - alone[seeds])[:, which].mean())
        print(f"  {what}: hardened less alone {hard.mean() - alone.mean():+.2f}, 95% {np.quantile(draws, 0.025):+.2f} to {np.quantile(draws, 0.975):+.2f}")


if __name__ == "__main__":
    {"train": train, "score": score, "table": table}[sys.argv[1]](*sys.argv[2:])
