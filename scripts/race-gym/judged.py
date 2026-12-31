#!/usr/bin/env python3
"""The eight judged days, played once. The rules are at the end of the first part of PROTOCOL.md.

    judged.py play DAYS PPO ROUNDS LAST LET OUT
    judged.py table OUT
    judged.py more DAYS ROUNDS MORE       the 22 days of 31 December, 10:35
    judged.py settled MORE OUT            those, the eight, and both together
    judged.py rest DAYS ROUNDS MORE       round two and doing nothing, on every day of DAYS (15:44)
    judged.py rested REST MORE OUT        what they say beside the others

PPO is what `groups.py train` wrote, ROUNDS what `rounds.py fit` and `more` wrote, LAST the name of
the last round that was better than the one before it (two, three or four), and LET a directory with
the agents that the gate let through. OUT has a line for each day
with every agent's score for each market, and `play` refuses to write one that is there already.
"""

import concurrent.futures
import itertools
import json
import os
import pathlib
import sys

for name in ("OMP_NUM_THREADS", "OPENBLAS_NUM_THREADS"):
    os.environ[name] = "1"

import numpy as np

from later import AFTER, GATE, JUDGED, SETTLING

DRAWS = 10_000


def one(day, named):
    from groups import Shown

    from laicai_gym import ppo
    from laicai_gym.benchmark import play
    from laicai_gym.tasks import Nothing, Twap
    from laicai_gym.teach import Paced, load

    task, scores = Paced(), {}
    for name, path in [("twap", None), *(pair for pair in named if pair[0] != "twap")]:
        if path is None:
            agent = Nothing() if name == "nothing" else Twap()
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


def rest(days, rounds, out):
    named = [("nothing", None)] + [(f"two-{seed}", f"{rounds}/two-{seed}.npz") for seed in range(5)]
    more(days, rounds, out, named, sorted(path.stem for path in pathlib.Path(days).glob("*.day")))


def rested(rest_, more_, judged_):
    """Round two against the round one that saw as many games, and all of them against doing nothing."""
    found = {}
    for path in (more_, judged_, rest_):
        for row in map(json.loads, open(path)):
            own = found.setdefault(row["day"], {})
            assert own.get("twap", row["scores"]["twap"]) == row["scores"]["twap"], "TWAP plays the same games everywhere"
            own.update({name.replace("last", "four"): one for name, one in row["scores"].items()})
    dice, parts = np.random.default_rng(0), {"the 22 days": SETTLING, "the 8 judged days": JUDGED, "all 30": SETTLING + JUDGED}
    for part, days in parts.items():
        print(part)
        rows = [{"day": day, "scores": found[day]} for day in days]
        compare(alive(rows, ("nothing", "twap", "long", "two", "four")), (("two", "long"), ("two", "twap"), ("twap", "nothing"), ("four", "nothing")), dice)
    print("the 12 gate days")
    compare(alive([{"day": day, "scores": found[day]} for day in GATE], ("nothing", "twap", "two")), (("twap", "nothing"), ("two", "nothing")), dice)


def more(days, rounds, out, named=None, which=SETTLING):
    named = named or [(f"{kind}-{seed}", f"{rounds}/{kind}-{seed}.npz") for kind in ("four", "long") for seed in range(5)]
    assert all(path is None or pathlib.Path(path).exists() for _, path in named)
    done = {json.loads(line)["day"] for line in open(out)} if os.path.exists(out) else set()
    files = [path for day in which if day not in done and (path := pathlib.Path(days) / f"{day}.day").exists()]
    with open(out, "a") as file, concurrent.futures.ProcessPoolExecutor(int(os.environ.get("WORKERS", 2))) as pool:
        for path, scores in zip(files, pool.map(one, files, [named] * len(files))):
            print(json.dumps({"day": path.stem, "scores": scores}), file=file, flush=True)


def alive(rows, kinds=("four", "long", "twap")):
    """Each kind's agents by day, over the markets where TWAP did not pay everything there is to pay."""
    out = {kind: [] for kind in kinds}
    for row in rows:
        kept = np.array(row["scores"]["twap"]) > -500
        if kept.sum() < 20:
            print(f"  {row['day']} is left out: {kept.sum()} markets with a book")
            continue
        for kind, own in out.items():
            own.append([np.array(scores)[kept].mean() for name, scores in row["scores"].items() if name.split("-")[0] == ("last" if kind == "four" and "last-0" in row["scores"] else kind)])
    return {kind: np.array(own).T for kind, own in out.items()}


def compare(kinds, pairs, dice):
    for ours, theirs in pairs:
        a, b = kinds[ours], kinds[theirs]
        gap, many = a.mean(0) - b.mean(0), a.shape[1]
        which = dice.integers(many, size=(DRAWS, many))
        one, two = dice.integers(len(a), size=(DRAWS, len(a))), dice.integers(len(b), size=(DRAWS, len(b)))
        draws = a[one[:, :, None], which[:, None, :]].mean((1, 2)) - b[two[:, :, None], which[:, None, :]].mean((1, 2))
        turned = np.abs(dice.choice((-1, 1), size=(100_000, many)) @ gap) / many
        chance = ((turned >= abs(gap.mean()) - 1e-9).sum() + 1) / 100_001
        if len(b) > 1:  # As in `table`: the larger of that and every way to deal the ten networks anew.
            both = np.concatenate([a.mean(1), b.mean(1)])
            dealt = np.array([both[list(own)].sum() * 2 - both.sum() for own in itertools.combinations(range(len(both)), len(a))]) / len(a)
            chance = max(chance, float((np.abs(dealt) >= abs(gap.mean()) - 1e-9).mean()))
        print(f"  {ours} {a.mean():.2f} less {theirs} {b.mean():.2f}: {gap.mean():+.2f}, 95% {np.quantile(draws, 0.025):+.2f} to {np.quantile(draws, 0.975):+.2f}, ahead on {(gap > 0).sum()} of {many} days, p {chance:.4f}")


def settled(more, judged):
    new, old = ([json.loads(line) for line in open(path)] for path in (more, judged))
    assert sorted(row["day"] for row in new) == sorted(SETTLING), "the days are not all there"
    dice = np.random.default_rng(0)
    for name, rows in (("the 22 days", new), ("the 8 judged days", old), ("all 30", new + old)):
        print(name)
        compare(alive(rows), (("four", "twap"), ("four", "long"), ("long", "twap")), dice)


if __name__ == "__main__":
    {"play": play_all, "table": table, "more": more, "settled": settled, "rest": rest, "rested": rested}[sys.argv[1]](*sys.argv[2:])
