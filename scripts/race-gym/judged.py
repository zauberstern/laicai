#!/usr/bin/env python3
"""The eight judged days, played once. The rules are at the end of the first part of PROTOCOL.md.

    judged.py play DAYS PPO ROUNDS LAST LET OUT
    judged.py table OUT

PPO is what `groups.py train` wrote, ROUNDS what `rounds.py fit` and `more` wrote, LAST the name of
the last round that was better than the one before it (two, three or four), and LET a directory with
the agents that the gate let through. OUT has a line for each day
with every agent's score for each market, and `play` refuses to write one that is there already.
"""

import concurrent.futures
import json
import os
import pathlib
import sys

for name in ("OMP_NUM_THREADS", "OPENBLAS_NUM_THREADS"):
    os.environ[name] = "1"

import numpy as np

from later import AFTER, JUDGED

DRAWS = 10_000


def one(day, named):
    from groups import Shown

    from laicai_gym import ppo
    from laicai_gym.benchmark import play
    from laicai_gym.tasks import Twap
    from laicai_gym.teach import Paced, load

    task, scores = Paced(), {}
    for name, path in [("twap", None), *named]:
        if path is None:
            agent = Twap()
        elif name.startswith(("today", "group")):
            agent = Shown(ppo.load(path, task.heads))
        else:
            agent = load(path, Twap()).agent
        scores[name] = play(task, day, [agent], AFTER, threads=1)[0].reshape(-1, 2 * len(AFTER)).mean(1).round(4).tolist()
    return scores


def play_all(days, nets, rounds, last, let, out):
    named = [(f"{kind}-{seed}", f"{nets}/{kind}-{seed}.npz") for kind in ("today", "group") for seed in range(10)]
    named += [(f"{kind}-{seed}", f"{rounds}/{kind}-{seed}.npz") for kind in ("long", "two") for seed in range(5)]
    named += [(f"last-{seed}", f"{rounds}/{last}-{seed}.npz") for seed in range(5)]
    named += [(f"let-{path.stem}", str(path)) for path in sorted(pathlib.Path(let).glob("*.npz"))]
    assert all(pathlib.Path(path).exists() for _, path in named)
    files = [pathlib.Path(days) / f"{day}.day" for day in JUDGED]
    with open(out, "x") as file, concurrent.futures.ProcessPoolExecutor(2) as pool:  # Some of these days take 5 GB each.
        for path, scores in zip(files, pool.map(one, files, [named] * len(files))):
            print(json.dumps({"day": path.stem, "scores": scores}), file=file, flush=True)


def table(out):
    rows = [json.loads(line) for line in open(out)]
    names = list(rows[0]["scores"])
    days = {name: np.array([np.mean(row["scores"][name]) for row in rows]) for name in names}
    kinds = {kind: np.array([days[name] for name in names if name.startswith(kind + "-")]) for kind in ("today", "group", "long", "two", "last", "let")}
    kinds["twap"] = days["twap"][None]
    print(f"{len(rows)} days, dollars a game")
    for kind, own in kinds.items():
        if len(own):
            print(f"  {kind:6} {own.mean():8.2f}   each {' '.join(f'{one:.2f}' for one in own.mean(1))}")
    dice, found = np.random.default_rng(0), []
    for ours, theirs in (("group", "today"), ("two", "long"), ("last", "twap"), ("let", "twap")):
        a, b = kinds[ours], kinds[theirs]
        if not len(a):
            print(f"  {ours}: nobody")
            continue
        which = dice.integers(len(rows), size=(DRAWS, len(rows)))
        one, two = dice.integers(len(a), size=(DRAWS, len(a))), dice.integers(len(b), size=(DRAWS, len(b)))
        draws = a[one[:, :, None], which[:, None, :]].mean((1, 2)) - b[two[:, :, None], which[:, None, :]].mean((1, 2))
        # With eight days that resampling finds something in 11 of 100 cases where
        # nothing is. So the chance is the larger of two that hold their level: every
        # way to turn the days round, and every way or 10,000 to deal the networks anew.
        gap = a.mean(0) - b.mean(0)
        turned = np.abs((1 - 2 * (np.arange(1 << len(gap))[:, None] >> np.arange(len(gap)) & 1)) @ gap)
        chance = float((turned >= turned[0] - 1e-9).mean())
        if len(b) > 1:
            both = np.concatenate([a.mean(1), b.mean(1)])
            dealt = np.array([own[: len(a)].mean() - own[len(a) :].mean() for own in (dice.permutation(both) for _ in range(DRAWS))])
            chance = max(chance, float(((np.abs(dealt) >= abs(gap.mean()) - 1e-9).sum() + 1) / (DRAWS + 1)))
        found.append((chance, f"{ours} less {theirs}: {a.mean() - b.mean():+.2f}, 95% {np.quantile(draws, 0.025):+.2f} to {np.quantile(draws, 0.975):+.2f}, ahead on {(a.mean(0) > b.mean(0)).sum()} of {len(rows)} days"))
    worst = 0
    for place, (chance, said) in enumerate(sorted(found)):
        # Four were written down; one that nobody was let through for counts as well.
        worst = max(worst, min(1, chance * (4 - place)))
        print(f"  {said}, p {worst:.4f} after Holm")


if __name__ == "__main__":
    {"play": play_all, "table": table}[sys.argv[1]](*sys.argv[2:])
