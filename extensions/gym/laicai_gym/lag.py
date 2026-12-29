"""A slow market as a task: Polymarket's five-minute Bitcoin markets, with
Binance's price in what the agent sees.

    python -m laicai_gym.lag rules DIRECTORY 2026-12-22 ...
    python -m laicai_gym.lag train DIRECTORY old --seed 0 --out old-0.npz [--taught]
    python -m laicai_gym.lag judge DIRECTORY old test old-0.npz ...

A game is half a minute of one market. It starts one step before Bitcoin
had moved by five hundredths of a percent within a second on Binance
(`real`), or a minute before or after such a moment (`earlier`, `later`),
and at its end whatever the agent holds is closed in the book. The agent
has 20 shares to trade either way. Each step it does nothing, takes what
is offered or bid at the price it sees, or waits at the best bid or offer.

Polymarket holds an order that would trade before it lets it at the book.
So what an agent chooses reaches the book `delay` steps of 40 ms later: four
until the afternoon of 18 December 2026 (160 ms, as `laicai lag` counted),
three after it (120 ms, where the venue's hold is 100). A taking order
carries the price the agent saw, and trades only if that price or a better
one is still there. Days are made by `scripts/lag/gymday.py`.
"""

import argparse
import json
import pathlib

import numpy as np

from .envs import Games
from .tasks import DEPTH, FEES, SHARE, TICK, Execution, Task

STEP, STEPS = 40, 750
CHANGED = 1_797_606_000_000  # 18 December 2026, 15:00 UTC: the hold became 100 ms.
SIZE = 20 * SHARE
NOTHING, BUY, SELL, BID, OFFER = range(5)

# In the order of time; nothing was recorded from 9 November to 9 December.
SPLITS = {
    "old": {"train": ("2026-10-17", "2026-11-01"), "tune": ("2026-11-02", "2026-11-08"), "test": ("2026-12-10", "2026-12-13")},
    "new": {"train": ("2026-12-14", "2026-12-20"), "tune": ("2026-12-21", "2026-12-22"), "test": ("2026-12-23", "2026-12-28")},
}


def files(directory, engine, split):
    first, last = SPLITS[engine][split]
    return sorted(f for f in pathlib.Path(directory).glob("*.day") if first <= f.stem <= last)


def moved(now, then):
    """How far a price is from another, in hundredths of a percent."""
    return np.where((now > 0) & (then > 0), (now / np.maximum(then, 1) - 1) * 1e4, 0.0)


class Lag(Task):
    name = "lag"
    flags = {"steps": STEPS, "step_ms": STEP, "hold": SIZE, "depth": DEPTH, **FEES}
    heads = (5,)
    width = Task.width + 4

    def intents(self, seen, at, choices):
        """What each agent means to do, and for a taking order the price it
        saw: the best of the others, on the agent's own ticks."""
        choice = choices[:, 0]
        ask = -(-Execution.others(seen, at, "ask", -1) // TICK) * TICK
        bid = Execution.others(seen, at, "bid", 1) // TICK * TICK
        return np.stack([choice, np.where(choice == BUY, ask, bid)], 1)

    def moves(self, seen, at, intents):
        """The server's numbers for intents that are due now. A taking order
        whose price is gone is not sent."""
        kind, limit = intents[:, 0], intents[:, 1]
        ask = -(-Execution.others(seen, at, "ask", -1) // TICK) * TICK
        bid = Execution.others(seen, at, "bid", 1) // TICK * TICK
        buys, sells = (kind == BUY) & (ask <= limit), (kind == SELL) & (bid >= limit)
        out = np.zeros((len(kind), 1, 5), np.int64)
        out[:, 0, 0] = np.where(buys, (limit - bid) // TICK, 0)
        out[:, 0, 1] = (buys | (kind == BID)) * SIZE
        out[:, 0, 2] = np.where(sells, (ask - limit) // TICK, 0)
        out[:, 0, 3] = (sells | (kind == OFFER)) * SIZE
        out[:, 0, 4] = buys | sells
        return out


class Moves(Games):
    """Games of the lag task, `games` at a time, from the lists that
    `gymday.py` wrote beside each day. `kinds` are the games dealt at random."""

    def __init__(self, days, games=256, seed=0, kinds=("real", "earlier", "later"), **flags):
        super().__init__(Lag(), days, games=games, seed=seed, **flags)
        self.pool = []
        for d, file in enumerate(days):
            markets = self.server.days[d]["markets"]
            for game in json.load(open(str(file)[: -len(".day")] + ".games.json")):
                market = markets[game["market"]]
                at = game["t"] - market["opened"] + market["opens"] + 1 - STEP
                self.pool.append((d, game["market"], at, 4 if game["t"] < CHANGED else 3, game["kind"]))
        self.dealt = [i for i, game in enumerate(self.pool) if game[4] in kinds]

    def deal(self, picks):
        """The starts of these games of the pool, one for each table."""
        self.delay = np.array([self.pool[i][3] for i in picks])
        return [(table, *self.pool[i][:3], i, [0]) for table, i in enumerate(picks)]

    def anywhere(self):
        return self.deal(self.dice.choice(self.dealt, self.games))

    def reset(self, starts=None):
        self.waiting, self.traded = [], np.zeros(self.games)
        features = super().reset(starts)
        return features

    def _show(self, seen):
        features = super()._show(seen)
        see = lambda name: self.seen[:, self.at[name]].astype(np.float64)
        if not self.steps and len(self.past) == 1:
            # Where Binance was a second before the game: before the move, if there was one.
            self.before = np.where(see("heard_second") > 0, see("heard_second"), see("heard"))
        self.traded += (see("bought") + see("sold")) / 2 / SHARE
        more = [
            np.clip(moved(see("heard"), see("heard_second")) / 5, -5, 5),
            np.clip(moved(see("heard"), self.before) / 5, -5, 5),
            np.clip(moved(see("heard"), see("heard_open")) / 20, -5, 5),
            self.delay / 4,
        ]
        return np.concatenate([features, np.stack(more, 1).astype(np.float32)], 1)

    def send(self, choices):
        choices = np.asarray(choices)
        if choices.shape != (self.games, 1) or ((choices < 0) | (choices >= 5)).any():
            raise ValueError(f"choices are {self.games} rows of one, each from 0 to 4")
        self.waiting.append(self.task.intents(self.seen, self.at, choices))
        del self.waiting[:-5]
        due = np.zeros((self.games, 2), np.int64)
        for delay in (3, 4):
            if len(self.waiting) > delay:
                due[self.delay == delay] = self.waiting[-1 - delay][self.delay == delay]
        self.server.send(np.concatenate([[2], self.task.moves(self.seen, self.at, due).ravel()]))


class Still:
    """Does nothing."""

    def __call__(self, seen, at, features):
        return np.zeros((len(seen), 1), np.int64)


class Rule:
    """What `laicai lag` does: once in a game, when Binance is `move`
    hundredths of a percent from where it was a second ago, take the side it
    moved to, if that costs between 10 and 90 cents and the market has a
    minute left."""

    def __init__(self, move=5.0):
        self.move = move

    def __call__(self, seen, at, features):
        see = lambda name: seen[:, at[name]]
        if (see("left") == STEPS).all():
            self.done = np.zeros(len(seen), bool)
        by = moved(see("heard").astype(float), see("heard_second").astype(float))
        price = np.where(by > 0, see("ask0_price"), 1000 - see("bid0_price"))
        fires = ~self.done & (np.abs(by) >= self.move) & (price > 100) & (price < 900) & (see("closes_in") >= 60_000)
        self.done |= fires
        return np.where(fires, np.where(by > 0, BUY, SELL), NOTHING)[:, None]


def play(file, agents, kinds=("real", "earlier", "later"), tables=256, **flags):
    """Has each agent play every game of a day's list, alone. Returns the
    kinds of the games, and for each agent dollars made and shares traded
    before the end, [agent, game]."""
    env = Moves([file], games=tables, **flags)
    picks = [i for i, game in enumerate(env.pool) if game[4] in kinds]
    made, shares = np.zeros((len(agents), len(picks))), np.zeros((len(agents), len(picks)))
    for a, agent in enumerate(agents):
        for first in range(0, len(picks), tables):
            part = picks[first : first + tables]
            features = env.reset(env.deal(part + part[:1] * (tables - len(part))))
            env.reset = lambda starts=None: None
            over = False
            while not over:
                features, _, over = env.step(np.asarray(agent(env.seen, env.at, features))[:, :1])
            del env.reset
            made[a, first : first + len(part)] = env.ended[: len(part)]
            shares[a, first : first + len(part)] = env.traded[: len(part)]
    env.close()
    return [env.pool[i][4] for i in picks], made, shares


def summary(kinds, made, shares):
    """Dollars a game on the games where Bitcoin moved and on the others,
    and cents a share on the first."""
    real = np.array(kinds) == "real"
    cents = 100 * made[real].sum() / shares[real].sum() if shares[real].sum() else 0.0
    return {"moves": int(real.sum()), "quiets": int((~real).sum()), "a_move": round(float(made[real].mean()), 4), "quiet": round(float(made[~real].mean()), 4) if (~real).any() else None,
            "shares": round(float(shares[real].sum()), 1), "cents": round(float(cents), 3), "quiet_shares": round(float(shares[~real].sum()), 1)}


# Written down before any network was trained; see scripts/lag/GYM.md.
SETTINGS = dict(games=256, length=250, steps=6_000_000, discount=0.999, entropy=0.003, rate=5e-4, scale=1.0)
SEEDS = 4


def teach(env, seed, rounds=40, hidden=64):
    """A network that chooses as the rule does: the rule plays `rounds`
    stretches of the training games, and the network is fitted to what it
    chose, a taking choice counting as much as all the nothing around it."""
    import jax
    import jax.numpy as jnp
    import optax

    from . import ppo

    rule, x, xs, ys = Rule(), env.reset(), [], []
    for _ in range(rounds * 250):
        choice = rule(env.seen, env.at, x)
        xs.append(x), ys.append(choice[:, 0])
        x, _, _ = env.step(choice)
    xs, ys = np.concatenate(xs), np.concatenate(ys)
    weight = np.where(ys > 0, (ys == 0).sum() / max((ys > 0).sum(), 1), 1.0).astype(np.float32)
    layers = ppo.network(jax.random.key(seed), env.task.width, hidden, env.task.heads)["choice"]
    tx = optax.adam(1e-3)

    def loss(layers, x, y, w):
        logs = jax.nn.log_softmax(ppo.run(layers, x))
        return -(w * jnp.take_along_axis(logs, y[:, None], 1)[:, 0]).sum() / w.sum()

    @jax.jit
    def fit(state, x, y, w):
        layers, opt = state
        updates, opt = tx.update(jax.grad(loss)(layers, x, y, w), opt)
        return optax.apply_updates(layers, updates), opt

    state, dice = (layers, tx.init(layers)), np.random.default_rng(seed)
    for _ in range(3000):
        rows = dice.integers(len(xs), size=4096)
        state = fit(state, xs[rows], ys[rows], weight[rows])
    return state[0]


def train(args):
    from . import ppo

    env = Moves(files(args.directory, args.rest[0], "train"), games=SETTINGS["games"], seed=args.seed, threads=args.threads)
    start = teach(env, args.seed) if args.taught else None
    report = lambda line: print(json.dumps({"engine": args.rest[0], "taught": args.taught, "seed": args.seed, **line}), flush=True)
    params = ppo.train(env, env.task.heads, env.task.width, seed=args.seed, report=report, start=start, **SETTINGS)
    env.close()
    ppo.save(args.out, params)


def judge(args):
    """Every network, the rule and doing nothing, on each day of a split."""
    from . import ppo

    engine, split, *nets = args.rest
    agents = [Rule(), Still()] + [ppo.load(net, Lag.heads) for net in nets]
    for file in files(args.directory, engine, split):
        kinds, made, shares = play(file, agents, threads=args.threads)
        line = {"engine": engine, "split": split, "day": file.stem}
        for name, m, s in zip(["rule", "nothing"] + [pathlib.Path(n).stem for n in nets], made, shares):
            line[name] = summary(kinds, m, s)
        print(json.dumps(line), flush=True)


def main():
    ask = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    ask.add_argument("what", choices=["rules", "train", "judge"])
    ask.add_argument("directory")
    ask.add_argument("rest", nargs="*")
    ask.add_argument("--seed", type=int, default=0)
    ask.add_argument("--out")
    ask.add_argument("--taught", action="store_true")
    ask.add_argument("--threads", type=int, default=1)
    args = ask.parse_args()
    directory = pathlib.Path(args.directory)
    if args.what == "rules":
        for day in args.rest:
            kinds, made, shares = play(directory / f"{day}.day", [Rule(), Still()], threads=args.threads)
            print(json.dumps({"day": day, "rule": summary(kinds, made[0], shares[0]), "nothing": summary(kinds, made[1], shares[1])}), flush=True)
        return
    (train if args.what == "train" else judge)(args)


if __name__ == "__main__":
    main()
