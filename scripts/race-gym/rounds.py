#!/usr/bin/env python3
"""Is a second round of asking worth more than a longer first? The rules are in PROTOCOL.md, way 4.

    rounds.py ask DAYS WORK          TWAP asked about 9,600 games of the training days
    rounds.py fit DAYS WORK          five seeds: `one` fitted to half of them, `long` to all; `one` asked about
                                     4,800 games of its own, and `two` fitted to those with `one` as its rule
    rounds.py more DAYS WORK         and on: `three` with `two` as its rule, `four` with `three`
    rounds.py score DAYS WORK OUT    all on the tuning days, a number for each market
    rounds.py answers DAYS WORK OUT  the same in a market that answers what agents take (`gym serve --impact`)
    rounds.py table OUT
"""

import concurrent.futures
import json
import os
import pathlib
import sys
import time

for name in ("OMP_NUM_THREADS", "OPENBLAS_NUM_THREADS"):
    os.environ[name] = "1"

import numpy as np

SEEDS = range(5)
GAMES = 4_800
KINDS = ("one", "long", "two")
MORE = {"three": "two", "four": "three"}
DRAWS = 10_000


def ask(days, work):
    from laicai_gym.benchmark import files
    from laicai_gym.tasks import Twap
    from laicai_gym.teach import Paced, asked

    pathlib.Path(work).mkdir(parents=True, exist_ok=True)
    began = time.time()
    shown, gained, played = asked(Paced(), files(days, "train"), Twap(), games=2 * GAMES, seed=1)
    np.savez(f"{work}/asked.npz", shown=shown, gained=gained, played=played)
    print(f"{2 * GAMES} games in {time.time() - began:.0f} seconds; the rule's own choice came out at nothing more: {own(gained, played)}")


def own(gained, played):
    return bool((np.take_along_axis(gained, played[..., None], 2) == 0).all())


def fit(days, work):
    from laicai_gym.benchmark import files
    from laicai_gym.tasks import Twap
    from laicai_gym.teach import Kept, Paced, asked, save, taught

    twap = Twap()
    with np.load(f"{work}/asked.npz") as file:
        shown, gained = file["shown"], file["gained"]
    for seed in SEEDS:
        if pathlib.Path(f"{work}/two-{seed}.npz").exists():
            continue
        began = time.time()
        one = taught(twap, shown[:GAMES], gained[:GAMES], seed)
        # Its games are none of those that TWAP was asked about.
        again, more, played = asked(Paced(), files(days, "train"), one, games=GAMES, seed=100 + seed)
        assert own(more, played)
        agents = {"one": one, "long": taught(twap, shown, gained, seed), "two": taught(one, again, more, seed)}
        for kind in KINDS:
            save(f"{work}/{kind}-{seed}.npz", Kept(agents[kind], twap, float("nan")))
        print(f"seed {seed}: {time.time() - began:.0f} seconds", flush=True)


def more(days, work):
    """Each round asks about 4,800 games that no round before it saw, played by the last one's agent."""
    from laicai_gym.benchmark import files
    from laicai_gym.tasks import Twap
    from laicai_gym.teach import Kept, Paced, asked, load, save, taught

    for turn, (kind, last) in enumerate(MORE.items(), 2):
        for seed in SEEDS:
            if pathlib.Path(f"{work}/{kind}-{seed}.npz").exists():
                continue
            began = time.time()
            rule = load(f"{work}/{last}-{seed}.npz", Twap()).agent
            shown, gained, played = asked(Paced(), files(days, "train"), rule, games=GAMES, seed=100 * turn + seed)
            assert own(gained, played)
            save(f"{work}/{kind}-{seed}.npz", Kept(taught(rule, shown, gained, seed), Twap(), float("nan")))
            print(f"{kind}, seed {seed}: {time.time() - began:.0f} seconds", flush=True)


def made(work):
    return [f"{kind}-{seed}" for kind in (*KINDS, *MORE) for seed in SEEDS if pathlib.Path(f"{work}/{kind}-{seed}.npz").exists()]


def scores(day, nets, afters, flags={}):
    """TWAP and then each agent, dollars a game: [agent, market]."""
    from laicai_gym.benchmark import play
    from laicai_gym.tasks import Twap
    from laicai_gym.teach import Paced, load

    agents = [Twap()] + [load(net, Twap()).agent for net in nets]
    return [play(Paced(), day, [agent], afters, threads=1, **flags)[0].reshape(-1, 2 * len(afters)).mean(1).tolist() for agent in agents]


def answers(days, work, out):
    """Buying the thousand shares moves the price by 1, 2 and 4 cents, and so by the root of what is taken."""
    from laicai_gym.benchmark import files
    from laicai_gym.teach import JUDGED

    names, tune = made(work), files(days, "tune")

    said = {}
    with concurrent.futures.ProcessPoolExecutor(4) as pool:
        for cents in (1, 2, 4):
            # The size that moves it ten ticks, a tick being a cent.
            size = round(1000 * (10 / cents) ** 2) * 100
            parts = list(pool.map(scores, tune, [[f"{work}/{name}.npz" for name in names]] * len(tune), [JUDGED] * len(tune), [{"impact": size}] * len(tune)))
            said[cents] = dict(zip(["twap"] + names, np.concatenate(parts, 1).tolist()))
    with open(out, "x") as file:
        json.dump(said, file)


def score(days, work, out):
    from laicai_gym.benchmark import files
    from laicai_gym.teach import JUDGED

    names = made(work)
    tune, nets = files(days, "tune"), [f"{work}/{name}.npz" for name in names]
    with concurrent.futures.ProcessPoolExecutor(3) as pool:
        parts = list(pool.map(scores, tune, [nets] * len(tune), [JUDGED] * len(tune)))
    with open(out, "x") as file:
        json.dump(dict(zip(["twap"] + names, np.concatenate(parts, 1).tolist())), file)


def table(out):
    said = json.load(open(out))
    if "twap" in said:
        return tell(said)
    for cents, scores in said.items():
        print(f"\na thousand shares move the price by {cents} cents")
        tell(scores)


def tell(said):
    twap = np.array(said["twap"])
    gains = {kind: np.array([said[f"{kind}-{seed}"] for seed in SEEDS]) - twap for kind in (*KINDS, *MORE) if f"{kind}-0" in said}
    dice = np.random.default_rng(0)
    markets, seeds = dice.integers(len(twap), size=(DRAWS, len(twap))), dice.integers(len(SEEDS), size=(DRAWS, len(SEEDS)))

    def between(own):
        draws = np.array([own[s][:, m].mean() for m, s in zip(markets, seeds)])
        return f"{own.mean():+6.2f}, 95% {np.quantile(draws, 0.025):+.2f} to {np.quantile(draws, 0.975):+.2f}   seeds {' '.join(f'{one:+.2f}' for one in own.mean(1))}"

    print(f"{len(twap)} markets, dollars a game more than twap, which costs {-twap.mean():.2f}")
    for kind in gains:
        print(f"  {kind:5} {between(gains[kind])}")
    print(f"  two less long  {between(gains['two'] - gains['long'])}")
    print(f"  two less one   {between(gains['two'] - gains['one'])}")
    for kind, last in MORE.items():
        if kind in gains:
            print(f"  {kind} less {last}  {between(gains[kind] - gains[last])}")


if __name__ == "__main__":
    {"ask": ask, "fit": fit, "more": more, "answers": answers, "score": score, "table": table}[sys.argv[1]](*sys.argv[2:])
