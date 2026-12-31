"""An agent that starts as a simple rule and leaves it only where a replay
says that pays (needs jax and optax).

    python -m laicai_gym.teach ask DIRECTORY asked.npz
    python -m laicai_gym.teach fit DIRECTORY asked.npz --seed 0 --out ahead-0.npz
    python -m laicai_gym.teach gate DAYS ahead-0.npz ahead-1.npz ...

PPO from nothing has to find a schedule before it can better one, and the
benchmark's own networks did not: they lost to TWAP. This goes the other
way. A running game can be copied, so at a moment of a game that the rule
plays, every other choice can be tried from that very moment, the rule
playing on after it: the same market and the same orders after it, and
what the endings differ by is what the choice was worth. `ask` does that
on the training days. `fit` has networks learn from what an agent sees
what each choice is worth, and the agent then plays as the rule, except
where they say another choice is worth more than a margin. `ask` and `fit`
take `--agent` for another round, in which that agent is the rule. Last,
`gate` has every agent that was fitted and its rule play the same games of
days kept for nothing else, and writes into each file whether it may play
in its rule's place (`gate.py`); until then the rule does.

This is policy iteration with rollouts (Lagoudakis and Parr,
2003, "Reinforcement learning as classification"; Bertsekas calls the
agent a rollout policy), and the margin is what keeps it from trusting
itself where it has seen little.
"""

import argparse
import datetime
import json
import pathlib

import jax
import numpy as np
import optax

from . import ppo
from .benchmark import SEEN, SPLITS, files, play
from .client import Server
from .envs import Games
from .gate import LEVEL, chances
from .tasks import DOLLAR, Execution, Twap

# `games` of the rule are replayed, `rounds` at a time, with `moments` of
# each at which every choice is tried. A seed's agent is `nets` networks,
# each fitted to a resampling of the games; a dollar counts `scale` to them.
# `margin` is how many dollars more than the rule's a choice must be worth.
SETTINGS = dict(games=9600, rounds=24, moments=4, nets=3, hidden=64, epochs=30, rate=1e-3, decay=1e-2, batch=256, scale=0.1, margin=2.0)
# Where the games of the judging start in each market: six that do not
# overlap, since one game a market says too little.
JUDGED = tuple(range(60_000, 780_000, 120_000))


class Paced(Execution):
    """The execution task, shown the schedule as well: how far it is behind
    a straight line from the start to the goal, and whether this is a step
    on which TWAP takes. Same games, same choices, same score."""

    every = 12
    width = Execution.width + 2

    def features(self, seen, at, past):
        left = seen[:, at["left"]]
        open_ = np.abs(seen[:, at["goal"]] - seen[:, at["position"]]) / self.goal
        behind = open_ - left / self.flags["steps"]
        more = np.stack([behind, left % self.every == 0], 1).astype(np.float32)
        return np.concatenate([super().features(seen, at, past), more], 1)


def asked(task, days, rule, games=SETTINGS["games"], rounds=SETTINGS["rounds"], moments=SETTINGS["moments"], seed=0, threads=4):
    """Has `rule` play games, somewhere in these days. At `moments` of each
    game every choice is tried once in a copy of it, `rule` playing on; so
    `rule` has to go by what it is shown and remember nothing. Returns what
    was seen at each moment [game, moment, feature], what each choice there
    ended with more than the rule's own, in dollars [game, moment, choice],
    and which the rule's own was [game, moment]."""
    (choices,) = task.heads
    copies = 1 + moments * choices
    env = Games(task, days, games=rounds * copies, seed=seed, threads=threads)
    dice = np.random.default_rng(seed)
    steps = env.task.flags["steps"]
    shown, gained, played = [], [], []
    for _ in range(-(-games // rounds)):
        # Each game has a table for the rule's own way through it and one
        # for every other, which is copied from it when its moment comes.
        first = [(g * copies, *start[1:]) for g, start in enumerate(env.anywhere()[:rounds])]
        when, what = np.full((rounds, copies), -1), np.zeros((rounds, copies), np.int64)
        for game in range(rounds):
            when[game, 1:] = np.repeat(dice.choice(steps, moments, replace=False), choices)
            what[game, 1:] = np.tile(np.arange(choices), moments)
        saw, own, ended = _branched(env.server, env.task, rule, first, when.ravel(), what.ravel(), copies)
        ended = ended.reshape(rounds, copies)
        shown.append(saw.reshape(rounds, copies, -1)[:, 1::choices])
        played.append(own.reshape(rounds, copies)[:, 1::choices])
        gained.append((ended[:, 1:] - ended[:, :1]).reshape(rounds, moments, choices))
    env.close()
    return np.concatenate(shown)[:games], np.concatenate(gained)[:games], np.concatenate(played)[:games]


def _branched(server, task, rule, first, when, what, copies):
    """Plays the games `first` with `rule`, each at the first of its `copies`
    tables. Every other table gets a copy of its game at step `when`, makes
    choice `what` there and goes on with `rule`. Returns what was seen at
    that step, what the rule would have done, and how every table ended."""
    at, steps, tables = server.at, task.flags["steps"], len(when)
    trunk = np.arange(tables) // copies * copies
    seen, on = np.zeros((tables, len(server.sees)), np.int64), when < 0
    seen[on] = server.start(first)[:, 0]
    middles = np.zeros((steps, tables))
    saw, own = np.zeros((tables, task.width), np.float32), np.zeros(tables, np.int64)
    for step in range(steps):
        now = np.flatnonzero(when == step)
        if len(now):
            seen[now] = server.fork(np.stack([trunk[now], now], 1))[:, 0]
            middles[:step, now] = middles[:step, trunk[now]]
            on[now] = True
        middles[step] = seen[:, at["middle"]] / 2
        playing = np.flatnonzero(on)
        # The middle price of a step and of ten steps ago, or the first.
        past = middles[[max(step - 1, 0), max(step - 10, 0)]][:, playing].T
        x = task.features(seen[playing], at, past)
        said = np.array(rule(seen[playing], at, x))[:, :1]
        here = when[playing] == step
        saw[now], own[now] = x[here], said[here, 0]
        said[here, 0] = what[now]
        seen[playing] = server.step_at(playing, task.moves(seen[playing], at, said))[:, 0]
    return saw, own, seen[:, at["worth"]] / 2 / DOLLAR


def fitted(shown, gained, seed=0, hidden=64, epochs=30, rate=1e-3, decay=1e-2, batch=256, scale=0.1, **_):
    """A network that says from what is seen what each choice is worth:
    the mean of what it gained, which is all that least squares can find in
    so much chance."""
    shown, gained = shown.reshape(-1, shown.shape[-1]), gained.reshape(-1, gained.shape[-1]) * scale
    layers = ppo.network(jax.random.key(seed), shown.shape[1], hidden, (gained.shape[1],))["choice"]
    batch = min(batch, len(shown))
    count = len(shown) // batch
    tx = optax.adamw(optax.cosine_decay_schedule(rate, epochs * count), weight_decay=decay)

    @jax.jit
    def step(state, part):
        layers, opt = state
        off = lambda layers: ((ppo.run(layers, part[0]) - part[1]) ** 2).mean()
        updates, opt = tx.update(jax.grad(off)(layers), opt, layers)
        return (optax.apply_updates(layers, updates), opt), None

    state, dice = (layers, tx.init(layers)), np.random.default_rng(seed)
    for _ in range(epochs):
        order = dice.permutation(len(shown))[: count * batch].reshape(count, batch)
        state, _ = jax.lax.scan(step, state, (shown[order], gained[order]))
    return jax.tree.map(np.asarray, state[0])


def worth(nets, features, scale=0.1):
    """What the networks say each choice is worth, in dollars: their mean."""
    # In numpy, which does not compile anew for every number of games.
    says = []
    for *hidden, last in nets:
        x = np.asarray(features)
        for layer in hidden:
            x = np.tanh(x @ layer["w"] + layer["b"])
        says.append(x @ last["w"] + last["b"])
    return np.mean(says, 0) / scale


class Ahead:
    """Plays as `rule`, except where the networks say that another choice
    is worth `margin` dollars more than the rule's."""

    def __init__(self, nets, rule, margin=SETTINGS["margin"], scale=0.1):
        self.nets, self.rule, self.margin, self.scale = nets, rule, margin, scale

    def __call__(self, seen, at, features):
        said = np.asarray(self.rule(seen, at, features))[:, 0]
        says = worth(self.nets, features, self.scale)
        best, rows = says.argmax(1), np.arange(len(said))
        leaves = says[rows, best] - says[rows, said] > self.margin
        return np.where(leaves, best, said)[:, None]


def found(nets, shown, gained, played, margin, scale=0.1):
    """What leaving the rule as `Ahead` would was worth at moments that
    were asked: dollars a moment, its standard error, and how often it
    leaves. It means something only for moments the networks were not
    fitted to."""
    shown, gained, played = shown.reshape(-1, shown.shape[-1]), gained.reshape(-1, gained.shape[-1]), played.ravel()
    says = worth(nets, shown, scale)
    best, rows = says.argmax(1), np.arange(len(played))
    leaves = says[rows, best] - says[rows, played] > margin
    won = np.where(leaves, gained[rows, best], 0.0)
    return float(won.mean()), float(won.std() / len(won) ** 0.5), float(leaves.mean())


def gains(task, days, agent, than, afters=None):
    """What `agent` scores more than `than`, in dollars, for each market of
    these days: both play the same games, and a market's games are one
    number, since they share what the price did."""
    out = []
    for day in days:
        scores = play(task, day, [agent, than], afters)
        each = len(afters or [0]) * (2 if task.goal else 1)
        out.append((scores[0] - scores[1]).reshape(-1, each).mean(1))
    return np.concatenate(out)


def daily(task, days, agents, than, afters=None):
    """What each agent scores more than `than` on each of these days, in
    dollars a game: [agent, day]. One after another, since a day's games
    for many agents at once do not fit into memory."""
    out = np.zeros((len(agents), len(days)))
    for d, day in enumerate(days):
        rule = play(task, day, [than], afters)[0]
        for a, agent in enumerate(agents):
            out[a, d] = (play(task, day, [agent], afters)[0] - rule).mean()
    return out


class Kept:
    """What a fitting ends with. The agent plays if the gate has let it
    through, and its rule until then. `chance` is what the gate said, and
    `gain` what the agent scored more on the gate's days than what it was
    held against there. Before the gate, `gain` is of the tuning days, and
    against the rule it was fitted to, in a second round the first's agent."""

    def __init__(self, agent, rule, gain, chance=1.0):
        self.agent, self.rule, self.gain, self.chance = agent, rule, gain, chance
        self.kept = chance <= LEVEL

    def __call__(self, seen, at, features):
        return (self.agent if self.kept else self.rule)(seen, at, features)


def taught(rule, shown, gained, seed=0, **settings):
    """An agent of a seed's networks, each fitted to a resampling of the
    games that were asked about `rule`."""
    s = {**SETTINGS, **settings}
    dice = np.random.default_rng(seed)
    nets = []
    for net in range(s["nets"]):
        drawn = dice.integers(len(shown), size=len(shown))
        nets.append(fitted(shown[drawn], gained[drawn], seed=seed * 1000 + net, **s))
    return Ahead(nets, rule, s["margin"], s["scale"])


def fit(task, tune_days, rule, shown, gained, seed=0, **settings):
    """An agent `taught` this, and what it gains on the tuning days."""
    agent = taught(rule, shown, gained, seed, **settings)
    return Kept(agent, rule, float(gains(task, tune_days, agent, rule, JUDGED).mean()))


def unused(days):
    """Says no to days the gate must not have: the benchmark's own, by name
    or by when their markets opened, and one market given twice."""
    with Server(list(days)) as server:
        opened = [{market["opened"] for market in day["markets"]} for day in server.days]
    dates = {datetime.datetime.fromtimestamp(when / 1000, datetime.UTC).date().isoformat() for when in set().union(*opened)}
    known = {SEEN, *(day for split in SPLITS.values() for day in split)}
    used = sorted((dates | {pathlib.Path(day).stem for day in days}) & known)
    if used:
        raise ValueError(f"{', '.join(used)}: the benchmark's own days are used; the gate needs others")
    if len(set().union(*opened)) < sum(map(len, opened)):
        raise ValueError("a day is given twice; to the gate it is one day")


def gate(task, days, kept, than, afters):
    """Holds all agents that were tried against the rule on days kept for
    this, and says so in each. Returns what each gained a day."""
    unused(days)
    found = daily(task, days, [one.agent for one in kept], than, afters)
    for one, own, chance in zip(kept, found, chances(found)):
        one.gain, one.chance, one.kept = float(own.mean()), float(chance), bool(chance <= LEVEL)
    return found


def save(path, kept):
    """An agent whose rule is itself an agent is saved with all its rounds,
    the first one first."""
    rounds, agent = [], kept.agent
    while isinstance(agent, Ahead):
        rounds.insert(0, agent)
        agent = agent.rule
    layers = {
        f"round{r}net{n}layer{i}{name}": v
        for r, one in enumerate(rounds)
        for n, net in enumerate(one.nets)
        for i, layer in enumerate(net)
        for name, v in layer.items()
    }
    plays = np.array([[one.margin, one.scale] for one in rounds])
    np.savez(path, **layers, plays=plays, gated=np.array([kept.gain, kept.chance]))


def load(path, rule):
    """The agent of a file, its first round starting from `rule`. A file of
    before the gate had days of its own counts as not let through."""
    with np.load(path) as file:
        named = {"round0" + name if name.startswith("net") else name: file[name] for name in file.files}
    agent, plays = rule, named["plays"].reshape(-1, 2)
    for r, (margin, scale) in enumerate(plays.tolist()):
        own = [name for name in named if name.startswith(f"round{r}net")]
        count = 1 + max(int(name[name.index("net") + 3 : name.index("layer")]) for name in own)
        nets = [[{name: named[f"round{r}net{n}layer{i}{name}"] for name in "wb"} for i in range(3)] for n in range(count)]
        agent = Ahead(nets, agent, margin, scale)
    gain, chance = named["gated"].tolist() if "gated" in named else (float("nan"), 1.0)
    return Kept(agent, rule, gain, chance)


def main():
    ask = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    ask.add_argument("what", choices=("ask", "fit", "gate"))
    ask.add_argument("directory", help="where the days are; for `gate`, days that were used for nothing else")
    ask.add_argument("files", nargs="+", help="what was asked; for `gate`, every agent that was fitted")
    ask.add_argument("--seed", type=int, default=0)
    ask.add_argument("--out")
    ask.add_argument("--agent", help="an agent of the round before, to play in the rule's place")
    ask.add_argument("--after", type=int, nargs="+", help="for `gate`: when games start, in seconds after a market opens")
    ask.add_argument("--threads", type=int, default=4)
    for name, value in SETTINGS.items():
        ask.add_argument("--" + name, type=type(value))
    args = vars(ask.parse_args())
    settings = {name: args[name] for name in SETTINGS if args[name] is not None}
    task, twap = Paced(), Twap()
    if args["what"] == "gate":
        days = sorted(pathlib.Path(args["directory"]).glob("*.day"))
        if len(days) < 2:
            ask.error("the gate needs days, and with fewer than five it lets nobody through")
        kept = [load(path, twap) for path in args["files"]]
        try:
            found = gate(task, days, kept, twap, [1000 * after for after in args["after"]] if args["after"] else None)
        except ValueError as wrong:
            ask.error(str(wrong))
        for path, one, gains_ in zip(args["files"], kept, found):
            save(path, one)
            print(json.dumps({"agent": path, "days": len(days), "gain": round(float(gains_.mean()), 4), "chance": round(one.chance, 5), "kept": one.kept}))
        return
    if len(args["files"]) != 1:
        ask.error("one file of what was asked")
    (asked_,) = args["files"]
    rule = load(args["agent"], twap).agent if args["agent"] else twap
    if args["what"] == "ask":
        s = {**SETTINGS, **settings}
        shown, gained, played = asked(task, files(args["directory"], "train"), rule, s["games"], s["rounds"], s["moments"], args["seed"], args["threads"])
        np.savez(asked_, shown=shown, gained=gained, played=played)
        print(json.dumps({"games": len(shown), "moments": int(played.size)}))
        return
    if not args["out"]:
        ask.error("fit needs --out")
    with np.load(asked_) as file:
        shown, gained = file["shown"], file["gained"]
    kept = fit(task, files(args["directory"], "tune"), rule, shown, gained, args["seed"], **settings)
    save(args["out"], kept)
    print(json.dumps({"seed": args["seed"], "gain": round(kept.gain, 4)}))


if __name__ == "__main__":
    main()
