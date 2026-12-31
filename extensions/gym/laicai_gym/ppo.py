"""PPO, in one file, for the benchmark's own agents (needs jax and optax).

    python -m laicai_gym.ppo DIRECTORY maker --seed 0 --out maker-0.npz

Proximal policy optimisation as Schulman et al. describe it, with
generalised advantage estimation. The environment is anything with
`reset()` and `step(choices)` like `envs.Games`.
"""

import argparse
import functools
import json
import time

import jax
import jax.numpy as jnp
import numpy as np
import optax

SETTINGS = dict(
    games=64, length=60, steps=2_000_000, hidden=64, rate=5e-4, epochs=4, batches=4, discount=0.99,
    smooth=0.95, clip=0.2, entropy=0.01, value=0.5, norm=0.5, scale=0.1, caution=0.0, luck=1.0, group=1, memory=0,
)
# `scale` is what a dollar of reward counts. `luck` is how much of the price's
# own moves on an open position is left in it, and `caution` what each 100
# shares open cost a step; both are for learning only and change no score.
# `group` games at a time play the same start, and each is paid what it got
# more than the others of its group (`beside`). `memory` is how many numbers
# a network carries from step to step of a game, beside what it is shown.

# What came out best for each task on the tuning days.
TUNED = {"maker": {"entropy": 0.001}, "execution": {"luck": 0.0, "entropy": 0.003, "rate": 1e-3}}


def network(key, width, hidden, heads):
    """Two hidden layers each for the choices and for the value."""

    def layer(key, a, b, size):
        return {"w": jax.nn.initializers.orthogonal(size)(key, (a, b)), "b": jnp.zeros(b)}

    keys = jax.random.split(key, 6)
    root = 2**0.5
    return {
        "choice": [layer(keys[0], width, hidden, root), layer(keys[1], hidden, hidden, root), layer(keys[2], hidden, sum(heads), 0.01)],
        "value": [layer(keys[3], width, hidden, root), layer(keys[4], hidden, hidden, root), layer(keys[5], hidden, 1, 1.0)],
    }


def run(layers, x):
    for layer in layers[:-1]:
        x = jnp.tanh(x @ layer["w"] + layer["b"])
    return x @ layers[-1]["w"] + layers[-1]["b"]


def recall(key, width, size):
    """A gated recurrent unit (Cho et al.) that is to remember `size` numbers."""
    keys = jax.random.split(key, 2)
    layer = lambda key, out: {"w": jax.nn.initializers.orthogonal(1.0)(key, (width + size, out)), "b": jnp.zeros(out)}
    return {"gates": layer(keys[0], 2 * size), "new": layer(keys[1], size)}


def remember(cell, held, x):
    """What is held after seeing `x`."""
    both = jnp.concatenate([x, held], -1)
    keep, use = jnp.split(jax.nn.sigmoid(both @ cell["gates"]["w"] + cell["gates"]["b"]), 2, -1)
    new = jnp.tanh(jnp.concatenate([x, use * held], -1) @ cell["new"]["w"] + cell["new"]["b"])
    return keep * held + (1 - keep) * new


@jax.jit
def along(cell, held, x, begins):
    """What the network is shown at each step of a stretch of play, with
    what it remembers beside it: [step, game, ...]. A game that begins
    begins with nothing. Also what is held at the end."""

    def one(held, now):
        x, begins = now
        held = remember(cell, held * (1 - begins)[:, None], x)
        return held, jnp.concatenate([x, held], -1)

    return jax.lax.scan(one, held, (x, begins))[::-1]


def split(logits, heads):
    return jnp.split(logits, np.cumsum(heads)[:-1], axis=-1)


def chance(logits, heads, choices):
    """The log of the chance of these choices, and the entropy."""
    total = spread = 0.0
    for i, part in enumerate(split(logits, heads)):
        logs = jax.nn.log_softmax(part)
        total += jnp.take_along_axis(logs, choices[..., i : i + 1], -1)[..., 0]
        spread -= (jnp.exp(logs) * logs).sum(-1)
    return total, spread


@functools.partial(jax.jit, static_argnums=2)
def act(params, x, heads, key):
    logits = run(params["choice"], x)
    parts = split(logits, heads)
    keys = jax.random.split(key, len(heads))
    choices = jnp.stack([jax.random.categorical(k, p) for k, p in zip(keys, parts)], -1)
    return choices, chance(logits, heads, choices)[0], run(params["value"], x)[..., 0]


@functools.partial(jax.jit, static_argnums=2)
def best(params, x, heads):
    """The likeliest choices."""
    return jnp.stack([p.argmax(-1) for p in split(run(params["choice"], x), heads)], -1)


def advantages(rewards, values, last, over, discount, smooth):
    def back(carry, now):
        advantage, after = carry
        reward, value, ended = now
        delta = reward + discount * after * (1 - ended) - value
        advantage = delta + discount * smooth * (1 - ended) * advantage
        return (advantage, value), advantage

    _, out = jax.lax.scan(back, (jnp.zeros_like(last), last), (rewards, values, over), reverse=True)
    return out


def beside(rewards, group):
    """Each reward less the mean of the others' in its group. Which of the
    others' choices were lucky has nothing to do with one's own, so what is
    learned is the same on average; what the market did to all of them alike
    is gone."""
    own = rewards.reshape(-1, group)
    return ((own * group - own.sum(1, keepdims=True)) / (group - 1)).reshape(rewards.shape)


def learner(heads, tx, s, shared=None):
    """One update from one stretch of play, compiled. `shared` names the
    axis of a `pmap` over which devices learn one network together."""

    def loss(params, x, choices, before, advantage, returns, *start):
        if start:
            x, _ = along(params["memory"], start[0][0], x, start[1])
        logs, spread = chance(run(params["choice"], x), heads, choices)
        ratio = jnp.exp(logs - before)
        advantage = (advantage - advantage.mean()) / (advantage.std() + 1e-8)
        gain = jnp.minimum(ratio * advantage, jnp.clip(ratio, 1 - s["clip"], 1 + s["clip"]) * advantage)
        off = run(params["value"], x)[..., 0] - returns
        return -gain.mean() + s["value"] * 0.5 * (off**2).mean() - s["entropy"] * spread.mean()

    def batch(state, part):
        params, opt = state
        grads = jax.grad(loss)(params, *part)
        if shared:
            grads = jax.lax.pmean(grads, shared)
        updates, opt = tx.update(grads, opt, params)
        return (optax.apply_updates(params, updates), opt), None

    @jax.jit
    def learn(state, key, x, choices, logs, values, rewards, over, last, *start):
        gained = advantages(rewards, values, last, over, s["discount"], s["smooth"])
        data = (x, choices, logs, gained, gained + values)
        count = rewards.size
        if start:
            # A memory is learned from whole stretches, so the games are dealt and not the steps.
            data, games = (*data, start[0][None], start[1]), rewards.shape[1]

            def epoch(state, key):
                order = jax.random.permutation(key, games)[: games - games % s["batches"]].reshape(s["batches"], -1)
                return jax.lax.scan(batch, state, [d[:, order].swapaxes(0, 1) for d in data])

            return jax.lax.scan(epoch, state, jax.random.split(key, s["epochs"]))[0]
        data = [d.reshape(count, *d.shape[2:]) for d in data]

        def epoch(state, key):
            order = jax.random.permutation(key, count)[: count - count % s["batches"]].reshape(s["batches"], -1)
            return jax.lax.scan(batch, state, [d[order] for d in data])

        return jax.lax.scan(epoch, state, jax.random.split(key, s["epochs"]))[0]

    return learn


def train(env, heads, width, seed=0, report=None, start=None, **settings):
    """Trains a network on `env` and returns it as numpy arrays."""
    s = {**SETTINGS, **settings}
    if s["group"] != getattr(env, "group", 1):
        raise ValueError(f"the games come in groups of {getattr(env, 'group', 1)} and are to be compared in groups of {s['group']}")
    updates = s["steps"] // (s["games"] * s["length"])
    key, first = jax.random.split(jax.random.key(seed))
    size = s["memory"]
    params = network(first, width + size, s["hidden"], heads)
    if size:
        params["memory"] = recall(jax.random.fold_in(first, 1), width, size)
    held, begins = jnp.zeros((s["games"], size)), np.ones(s["games"], np.float32)
    if start is not None:
        # The choices begin as somebody taught them; the value is learned here.
        params = {**params, "choice": start}
    rate = optax.linear_schedule(s["rate"], 0.0, updates * s["epochs"] * s["batches"])
    tx = optax.chain(optax.clip_by_global_norm(s["norm"]), optax.adam(rate, eps=1e-5))
    state = (params, tx.init(params))
    learn = learner(heads, tx, s)
    x = env.reset()
    began, ends = time.time(), []
    for update in range(updates):
        rows, start = [], [held] if size else []
        for _ in range(s["length"]):
            key, now = jax.random.split(key)
            shown = x
            if size:
                shown, held = along(state[0]["memory"], held, x[None], begins[None])
                shown = shown[0]
            choices, logs, values = act(state[0], shown, heads, now)
            after, reward, over = env.step(np.asarray(choices))
            if over:
                ends.append(float(env.ended.mean()))
            if s["caution"]:
                reward = reward - s["caution"] * np.abs(env.seen[:, env.at["position"]] - env.seen[:, env.at["goal"]]) / 10_000
            if s["luck"] != 1:
                reward = reward - (1 - s["luck"]) * env.luck
            if s["group"] > 1:
                reward = beside(reward, s["group"])
            rows.append((x, choices, logs, values, (reward * s["scale"]).astype(np.float32), np.full(len(reward), over, np.float32), begins))
            x, begins = after, np.full(len(reward), over, np.float32)
        key, now, late = jax.random.split(key, 3)
        shown = along(state[0]["memory"], held, x[None], begins[None])[0][0] if size else x
        last = act(state[0], shown, heads, late)[2]
        columns = [jnp.stack(c) if i in (1, 2, 3) else np.stack(c) for i, c in enumerate(zip(*rows))]
        *columns, begun = columns
        state = learn(state, now, *columns, last, *start, *([begun] if size else []))
        if report and (update + 1) % max(1, updates // 10) == 0:
            report({"steps": (update + 1) * s["games"] * s["length"], "seconds": round(time.time() - began, 1), "mean_end": round(np.mean(ends[-10:]), 3) if ends else None})
    return jax.tree.map(np.asarray, state[0])


class Trained:
    """A trained network as an agent of the benchmark: its likeliest choice."""

    def __init__(self, params, heads):
        self.params, self.heads = params, tuple(heads)
        self.held, self.left = None, None

    def __call__(self, seen, at, features):
        if "memory" not in self.params:
            return np.asarray(best(self.params, features, self.heads))
        left = seen[:, at["left"]]
        if self.held is None or len(self.held) != len(left):
            self.held, self.left = np.zeros((len(left), self.params["memory"]["new"]["b"].size), np.float32), np.zeros(len(left))
        # Where more steps are left than before, another game has begun.
        shown, self.held = along(self.params["memory"], self.held, features[None], (left >= self.left).astype(np.float32)[None])
        self.left = left.copy()
        return np.asarray(best(self.params, shown[0], self.heads))


def save(path, params):
    np.savez(path, **{f"{net}{i}{name}": v for net, layers in params.items() for i, l in (layers.items() if isinstance(layers, dict) else enumerate(layers)) for name, v in l.items()})


def load(path, heads):
    kept = np.load(path)
    params = {net: [{name: kept[f"{net}{i}{name}"] for name in "wb"} for i in range(3)] for net in ("choice", "value")}
    if "memorynewb" in kept:
        params["memory"] = {part: {name: kept[f"memory{part}{name}"] for name in "wb"} for part in ("gates", "new")}
    return Trained(params, heads)


def main():
    from .benchmark import files
    from .envs import Games

    ask = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    ask.add_argument("directory")
    ask.add_argument("task")
    ask.add_argument("--seed", type=int, default=0)
    ask.add_argument("--out", required=True)
    ask.add_argument("--threads", type=int, default=1)
    for name, value in SETTINGS.items():
        ask.add_argument("--" + name, type=type(value))
    args = vars(ask.parse_args())
    settings = {**SETTINGS, **TUNED.get(args["task"], {})}
    settings |= {name: args[name] for name in SETTINGS if args[name] is not None}
    env = Games(args["task"], files(args["directory"], "train"), games=settings["games"], seed=args["seed"], group=settings["group"], threads=args["threads"])
    report = lambda line: print(json.dumps({"task": args["task"], "seed": args["seed"], **line}), flush=True)
    params = train(env, env.task.heads, env.task.width, seed=args["seed"], report=report, **settings)
    env.close()
    save(args["out"], params)


if __name__ == "__main__":
    main()
