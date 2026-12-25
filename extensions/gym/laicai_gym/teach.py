"""An agent that starts as a simple rule and leaves it only where a replay
says that pays (needs jax and optax).

    python -m laicai_gym.teach ask DIRECTORY asked.npz
    python -m laicai_gym.teach fit DIRECTORY asked.npz --seed 0 --out ahead-0.npz

PPO from nothing has to find a schedule before it can better one, and the
benchmark's own networks did not: they lost to TWAP. This goes the other
way. A game replays to the byte, so at a moment of a game that the rule
plays, every other choice can be tried from that very moment, the rule
playing on after it: the same market and the same orders after it, and
what the endings differ by is what the choice was worth. `ask` does that
on the training days. `fit` has networks learn from what an agent sees
what each choice is worth, and the agent then plays as the rule, except
where they say another choice is worth more than a margin. Last, the agent
and the rule play the same games of the tuning days, and the agent is kept
only if it is surely better there; otherwise the rule is.

This is one step of policy iteration with rollouts (Lagoudakis and Parr,
2003, "Reinforcement learning as classification"; Bertsekas calls the
agent a rollout policy), and the margin is what keeps it from trusting
itself where it has seen little.
"""

import argparse
import json

import jax
import numpy as np
import optax

from . import ppo
from .benchmark import files, play
from .envs import Games
from .tasks import Execution, Twap

# `games` of the rule are replayed, `rounds` at a time, with `moments` of
# each at which every choice is tried. A seed's agent is `nets` networks,
# each fitted to a resampling of the games; a dollar counts `scale` to them.
# `margin` is how many dollars more than the rule's a choice must be worth.
SETTINGS = dict(games=9600, rounds=24, moments=4, nets=3, hidden=64, epochs=30, rate=1e-3, decay=1e-2, batch=256, scale=0.1, margin=2.0)
DRAWS = 10_000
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
    """Replays games that `rule` plays, somewhere in these days. At
    `moments` of each game every choice is tried once, `rule` playing on.
    Returns what was seen at each moment [game, moment, feature], what each
    choice there ended with more than the rule's own, in dollars [game,
    moment, choice], and which the rule's own was [game, moment]."""
    (choices,) = task.heads
    copies = 1 + moments * choices
    env = Games(task, days, games=rounds * copies, seed=seed, threads=threads)
    dice = np.random.default_rng(seed)
    steps = env.task.flags["steps"]
    shown, gained, played = [], [], []
    for _ in range(-(-games // rounds)):
        # Every game is played `copies` times from the same start. The first
        # is the rule's own; each other leaves it once, at one moment.
        first = env.anywhere()[:rounds]
        starts = [(g * copies + c, day, market, at, luck, goals) for g, (_, day, market, at, luck, goals) in enumerate(first) for c in range(copies)]
        when, what = np.full((rounds, copies), -1), np.zeros((rounds, copies), np.int64)
        for game in range(rounds):
            when[game, 1:] = np.repeat(dice.choice(steps, moments, replace=False), choices)
            what[game, 1:] = np.tile(np.arange(choices), moments)
        when, what = when.ravel(), what.ravel()
        x = env.reset(starts)
        saw, own = np.zeros((len(starts), env.task.width), np.float32), np.zeros(len(starts), np.int64)
        for step in range(steps):
            said = np.array(rule(env.seen, env.at, x))[:, :1]
            now = when == step
            saw[now], own[now] = x[now], said[now, 0]
            said[now, 0] = what[now]
            x = _step(env, said)
        ended = env.ended.reshape(rounds, copies)
        shown.append(saw.reshape(rounds, copies, -1)[:, 1::choices])
        played.append(own.reshape(rounds, copies)[:, 1::choices])
        gained.append((ended[:, 1:] - ended[:, :1]).reshape(rounds, moments, choices))
    env.close()
    return np.concatenate(shown)[:games], np.concatenate(gained)[:games], np.concatenate(played)[:games]


def _step(env, choices):
    """A step that does not start games of the environment's own choosing
    when these are over."""
    env.send(choices)
    last = env.steps == env.task.flags["steps"] - 1
    reset, env.reset = env.reset, (lambda: None) if last else env.reset
    try:
        return env.receive()[0]
    finally:
        env.reset = reset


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
    return np.mean([np.asarray(ppo.run(net, features)) for net in nets], 0) / scale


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


def surely(gains, draws=DRAWS, seed=0):
    """The gain that 95 of 100 resamplings of the markets are above."""
    dice = np.random.default_rng(seed)
    means = gains[dice.integers(len(gains), size=(draws, len(gains)))].mean(1)
    return float(np.quantile(means, 0.05))


class Kept:
    """What a fitting ends with: the agent if it beat its rule on days it
    was not fitted on, and the rule if it did not."""

    def __init__(self, agent, rule, gain, surely):
        self.agent, self.rule, self.gain, self.surely = agent, rule, gain, surely
        self.kept = surely > 0

    def __call__(self, seen, at, features):
        return (self.agent if self.kept else self.rule)(seen, at, features)


def fit(task, tune_days, rule, shown, gained, seed=0, **settings):
    """Fits a seed's networks, each to a resampling of the games that were
    asked, and judges the agent on the tuning days."""
    s = {**SETTINGS, **settings}
    dice = np.random.default_rng(seed)
    nets = []
    for net in range(s["nets"]):
        drawn = dice.integers(len(shown), size=len(shown))
        nets.append(fitted(shown[drawn], gained[drawn], seed=seed * 1000 + net, **s))
    agent = Ahead(nets, rule, s["margin"], s["scale"])
    won = gains(task, tune_days, agent, rule, JUDGED)
    return Kept(agent, rule, float(won.mean()), surely(won))


def save(path, kept):
    agent = kept.agent
    layers = {f"net{n}layer{i}{name}": v for n, net in enumerate(agent.nets) for i, layer in enumerate(net) for name, v in layer.items()}
    np.savez(path, **layers, judged=np.array([kept.gain, kept.surely]), plays=np.array([agent.margin, agent.scale]))


def load(path, rule):
    with np.load(path) as file:
        count = 1 + max(int(name[3 : name.index("layer")]) for name in file.files if name.startswith("net"))
        nets = [[{name: file[f"net{n}layer{i}{name}"] for name in "wb"} for i in range(3)] for n in range(count)]
        (gain, sure), (margin, scale) = file["judged"].tolist(), file["plays"].tolist()
    return Kept(Ahead(nets, rule, margin, scale), rule, gain, sure)


def main():
    ask = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    ask.add_argument("what", choices=("ask", "fit"))
    ask.add_argument("directory")
    ask.add_argument("asked")
    ask.add_argument("--seed", type=int, default=0)
    ask.add_argument("--out")
    ask.add_argument("--threads", type=int, default=4)
    for name, value in SETTINGS.items():
        ask.add_argument("--" + name, type=type(value))
    args = vars(ask.parse_args())
    settings = {name: args[name] for name in SETTINGS if args[name] is not None}
    task, rule = Paced(), Twap()
    if args["what"] == "ask":
        s = {**SETTINGS, **settings}
        shown, gained, played = asked(task, files(args["directory"], "train"), rule, s["games"], s["rounds"], s["moments"], args["seed"], args["threads"])
        np.savez(args["asked"], shown=shown, gained=gained, played=played)
        print(json.dumps({"games": len(shown), "moments": int(played.size)}))
        return
    if not args["out"]:
        ask.error("fit needs --out")
    with np.load(args["asked"]) as file:
        shown, gained = file["shown"], file["gained"]
    kept = fit(task, files(args["directory"], "tune"), rule, shown, gained, args["seed"], **settings)
    save(args["out"], kept)
    print(json.dumps({"seed": args["seed"], "gain": round(kept.gain, 4), "surely": round(kept.surely, 4), "kept": kept.kept}))


if __name__ == "__main__":
    main()
