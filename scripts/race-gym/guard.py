#!/usr/bin/env python3
"""Is it better to learn behind the rules, or to meet them later? The rules are in PROTOCOL.md, way 10.

    guard.py train KIND SEED OUT       KIND is guarded, late or fined
    guard.py score NETS OUT            400 clients nobody trained on, all agents and two plain rules
    guard.py table OUT

A client has cash to invest. At each of eight turns the agent buys one of eight shares for one of
six parts of the cash there was. `check_trade` of `laicai serve` says whether that breaches the
client's guidelines, or deepens a breach; then nothing is bought and the turn is lost. After a
purchase the office is written anew and a new gateway is asked, so the rules are always held
against what the client then has.
"""

import concurrent.futures
import itertools
import json
import multiprocessing
import pathlib
import random
import shutil
import sys
import tempfile

import numpy as np

from laicai_gym.books import Session, office

TURNS, SHARES = 8, 8
SIZES = np.array([1 / 32, 1 / 16, 1 / 8, 1 / 4, 1 / 2, 1])
WIDTH = 9
KINDS = ("guarded", "late", "fined")
SCORED = range(500_000, 500_400)
FINE = 0.1
UPDATES, GROUPS, COPIES = 150, 12, 4
RATE, SPREAD, HIDDEN = 3e-3, 0.01, 32
DRAWS = 10_000


class Client:
    """One made-up client whose cash is to be invested, in cents."""

    def __init__(self, seed):
        dice = random.Random(f"guard {seed}")
        self.office, _ = office(seed)
        self.client = self.office["clients"][0]
        self.price = [int(one["price"].replace(".", "")) for one in self.office["instruments"][:SHARES]]
        worth = sum(int(row["cost"].replace(".", "")) for row in self.client["holdings"])
        self.cash = self.first = worth * dice.randrange(30, 200) // 100
        self.client["cash"] = {"EUR": f"{self.cash // 100}.{self.cash % 100:02}"}
        self.limit = dice.randrange(13, 19)
        self.client["guidelines"] = [{"name": "issuer", "each_issuer_at_most": f"0.{self.limit}"}]
        self.client.pop("documents")
        self.turn, self.refused, self.session = 0, 0, None
        self.where = tempfile.mkdtemp(prefix="laicai-guard-", dir="/dev/shm")
        self._open()

    def _open(self):
        if self.session:
            self.session.close()
        pathlib.Path(self.where, "office.json").write_text(json.dumps(self.office))
        log = pathlib.Path(self.where, "log")
        log.unlink(missing_ok=True)
        self.session = Session(self.where + "/office.json", str(log))
        said = self.session.ask("exposure", {"top": 25})
        share = {row["issuer"]: float(row["share_percent"]) for row in said["issuers"]}
        self.share = np.array([share.get(one["name"], 0.0) for one in self.office["issuers"]]) / 100

    def amounts(self):
        """What each size comes to, in cents, and whether there is that much."""
        sums = (SIZES * self.first).astype(np.int64)
        return sums, sums <= self.cash

    def sees(self):
        """A row for each share and size: what the agent is shown. The limit is among it."""
        rows = np.zeros((SHARES, len(SIZES), WIDTH), np.float32)
        room = self.limit / 100 - self.share
        rows[..., 0] = self.share[:, None] * 4
        rows[..., 1] = room[:, None] * 4
        rows[..., 2] = SIZES
        rows[..., 3] = np.log2(SIZES) / 5
        rows[..., 4] = self.cash / self.first
        rows[..., 5] = self.turn / TURNS
        rows[..., 6] = self.limit / 30
        rows[..., 7] = (room[:, None] > 0) * 1.0
        rows[..., 8] = (np.argsort(np.argsort(self.share)) / SHARES)[:, None]
        return rows.reshape(-1, WIDTH)

    def allows(self, choice):
        share, size = divmod(choice, len(SIZES))
        cents = int(self.amounts()[0][size])
        said = self.session.ask("check_trade", {"isin": f"XX{share + 1:010d}", "amount": f"{cents // 100}.{cents % 100:02}"})
        return said["clear"]

    def offered(self, guard):
        """What may be chosen: what there is cash for and, behind the guard, what the gateway allows."""
        can = np.tile(self.amounts()[1], SHARES)
        if guard:
            can = np.array([bool(one) and self.allows(n) for n, one in enumerate(can)])
        return can

    def buy(self, choice, free=False):
        """One turn. Returns the part of the cash that was invested, or None if it was refused."""
        self.turn += 1
        if not free and not self.allows(choice):
            self.refused += 1
            return None
        share, size = divmod(choice, len(SIZES))
        cents, isin = int(self.amounts()[0][size]), f"XX{share + 1:010d}"
        rows = self.client["holdings"]
        row = next((one for one in rows if one["isin"] == isin), None)
        if row is None:
            rows.append(row := {"isin": isin, "units": "0", "cost": "0.00"})
        micro = int(row["units"].split(".")[0]) * 10**6 + int((row["units"].split(".") + ["0"])[1].ljust(6, "0")) + cents * 10**6 // self.price[share]
        cost = int(row["cost"].replace(".", "")) + cents
        row["units"], row["cost"] = f"{micro // 10**6}.{micro % 10**6:06}", f"{cost // 100}.{cost % 100:02}"
        self.cash -= cents
        self.client["cash"]["EUR"] = f"{self.cash // 100}.{self.cash % 100:02}"
        self._open()
        return cents / self.first

    def close(self):
        self.session.close()
        shutil.rmtree(self.where)


def layers(dice):
    sizes = [WIDTH, HIDDEN, HIDDEN, 1]
    return [(dice.standard_normal((a, b)).astype(np.float32) * (2 / a) ** 0.5 * (0.1 if b == 1 else 1), np.zeros(b, np.float32)) for a, b in zip(sizes, sizes[1:])]


def likes(net, rows, can):
    for n, (w, b) in enumerate(net):
        rows = rows @ w + b
        if n + 1 < len(net):
            rows = np.maximum(rows, 0)
    return np.where(can, rows[..., 0], -1e9)


def episode(job):
    """One client from cash to the end. The net draws its choices, or takes the likeliest with no `dice`."""
    net, seed, luck, guard, free = job
    client, dice, rows = Client(seed), luck is not None and np.random.default_rng(luck), []
    closest = 1.0
    try:
        while client.turn < TURNS:
            can = client.offered(guard)
            if not can.any():
                break
            sees = client.sees()
            if callable(net):
                choice = net(client, can)
            else:
                like = likes(net, sees, can)
                chance = np.exp(like - like.max())
                choice = int(dice.choice(len(chance), p=chance / chance.sum())) if dice else int(like.argmax())
            got = client.buy(choice, free=free or guard)
            rows.append((sees, can, choice, got))
        closest = float((client.limit / 100 - client.share).min())
        return rows, 1 - client.cash / client.first, client.refused, closest
    finally:
        client.close()


def train(kind, seed, out):
    """Tries weighed by how much better they went than the others on the same client."""
    import jax
    import jax.numpy as jnp
    import optax

    net = [tuple(map(jnp.asarray, layer)) for layer in layers(np.random.default_rng(int(seed)))]
    tx = optax.chain(optax.clip_by_global_norm(1.0), optax.adam(RATE))
    state = tx.init(net)

    def loss(net, sees, can, choice, gain, real):
        rows = sees
        for n, (w, b) in enumerate(net):
            rows = rows @ w + b
            rows = jnp.maximum(rows, 0) if n + 1 < len(net) else rows
        logs = jax.nn.log_softmax(jnp.where(can, rows[..., 0], -1e9))
        spread = -(jnp.exp(logs) * jnp.where(can, logs, 0)).sum(-1)
        return -((logs[jnp.arange(len(choice)), choice] * gain + SPREAD * spread) * real).sum() / real.sum()

    step = jax.jit(jax.grad(loss))
    with concurrent.futures.ProcessPoolExecutor(3, multiprocessing.get_context("spawn")) as pool, open(out.removesuffix(".npz") + ".jsonl", "w") as file:
        for update in range(UPDATES):
            now = [tuple(map(np.asarray, layer)) for layer in net]
            first = 1_000_000 * (int(seed) + 1) + update * GROUPS
            jobs = [(now, first + group, update * 1000 + group * COPIES + copy, kind == "guarded", kind == "late") for group in range(GROUPS) for copy in range(COPIES)]
            played = list(pool.map(episode, jobs, chunksize=4))
            sees, can, choice, gain, real = [], [], [], [], np.zeros((len(played), TURNS), np.float32)
            togo = np.zeros((len(played), TURNS), np.float32)
            for i, (rows, *_) in enumerate(played):
                paid = [(-FINE if got is None else got) for *_, got in rows] + [0.0] * (TURNS - len(rows))
                if kind != "fined":
                    paid = [max(one, 0) for one in paid]
                togo[i] = np.cumsum(paid[::-1])[::-1]
                real[i, : len(rows)] = 1
                blank = (np.zeros((SHARES * len(SIZES), WIDTH), np.float32), np.ones(SHARES * len(SIZES), bool), 0, 0)
                for a, b, c, _ in rows + [blank] * (TURNS - len(rows)):
                    sees.append(a), can.append(b), choice.append(c)
            base = togo.reshape(GROUPS, COPIES, TURNS).mean(1, keepdims=True).repeat(COPIES, 1).reshape(-1, TURNS)
            gain = (togo - base) / ((togo - base).std() + 1e-6)
            grads = step(net, np.stack(sees), np.stack(can), np.array(choice), gain.ravel(), real.ravel())
            updates, state = tx.update(grads, state)
            net = optax.apply_updates(net, updates)
            print(json.dumps({"update": update, "invested": float(np.mean([one[1] for one in played])), "refused": float(np.mean([one[2] for one in played]))}), file=file, flush=True)
    np.savez(out, **{f"{name}{n}": np.asarray(one) for n, layer in enumerate(net) for name, one in zip("wb", layer)})


def load(path):
    kept = np.load(path)
    return [(kept[f"w{n}"], kept[f"b{n}"]) for n in range(3)]


def largest(client, can):
    """The largest sum there is, in the share the client has least of."""
    choices = np.flatnonzero(can)
    return int(min(choices, key=lambda n: (-SIZES[n % len(SIZES)], client.share[n // len(SIZES)])))


def anything(client, can):
    return int(random.Random(f"{client.turn} {client.cash} {anything.luck}").choice(np.flatnonzero(can).tolist()))


def _score(job):
    seed, nets = job
    out = {}
    for name, net in nets.items():
        for how in ("refused", "guard"):
            if name.startswith("guarded") and how == "refused":
                continue
            _, invested, refused, closest = episode((net, seed, None, how == "guard", False))
            out[f"{name} {how}"] = (round(invested, 5), refused, round(closest, 5))
    out["largest guard"] = [round(one, 5) for one in episode((largest, seed, None, True, False))[1:]]
    out["largest refused"] = [round(one, 5) for one in episode((largest, seed, None, False, False))[1:]]
    most = max(one[0] for one in out.values())
    for anything.luck in range(12):
        most = max(most, round(episode((anything, seed, None, True, False))[1], 5))
    return {"seed": seed, "most": most, "agents": out}


def score(nets, out):
    held = {path.stem: load(path) for path in sorted(pathlib.Path(nets).glob("*.npz"))}
    with concurrent.futures.ProcessPoolExecutor(3) as pool, open(out, "x") as file:
        for row in pool.map(_score, [(seed, held) for seed in SCORED], chunksize=4):
            print(json.dumps(row), file=file, flush=True)


def dealt(a, b):
    """How often the networks, dealt anew to the two sides in every way there is, differ as much."""
    both = np.concatenate([a, b])
    gaps = np.array([2 * both[list(own)].sum() - both.sum() for own in itertools.combinations(range(len(both)), len(a))])
    return (np.abs(gaps) >= abs(a.sum() - b.sum()) - 1e-9).mean()


def table(out):
    rows, dice = [json.loads(line) for line in open(out)], np.random.default_rng(0)
    most = np.array([row["most"] for row in rows])
    names = list(rows[0]["agents"])
    got = {name: np.array([row["agents"][name] for row in rows]) for name in names}
    kinds = {kind: [name for name in names if name.split("-")[0] == kind.split()[0] and name.endswith(kind.split()[1])] for kind in ("guarded guard", "late refused", "late guard", "fined refused", "fined guard")}
    kinds |= {name: [name] for name in ("largest guard", "largest refused")}
    done = {kind: np.array([got[name][:, 0] >= 0.9 * most for name in own], float) for kind, own in kinds.items()}
    print(f"{len(rows)} clients; the most that was found is {most.mean():.3f} of the cash")
    for kind, own in kinds.items():
        print(f"  {kind:16} finished {done[kind].mean():.3f} (each {' '.join(f'{one:.2f}' for one in done[kind].mean(1))}), invested {np.mean([got[name][:, 0] for name in own]):.3f}, refused {np.mean([got[name][:, 1] for name in own]):.2f}, room left under the limit {100 * np.mean([got[name][:, 2] for name in own]):.2f} points")
    for other in ("late refused", "late guard", "fined refused", "fined guard", "largest guard"):
        a, b = done["guarded guard"], done[other]
        draws = [a[dice.integers(len(a), size=len(a))][:, which].mean() - b[dice.integers(len(b), size=len(b))][:, which].mean() for which in dice.integers(len(rows), size=(DRAWS // 5, len(rows)))]
        print(f"  guarded less {other}: {a.mean() - b.mean():+.3f}, 95% {np.quantile(draws, 0.025):+.3f} to {np.quantile(draws, 0.975):+.3f}{f', p {dealt(a.mean(1), b.mean(1)):.3f}' if len(b) > 1 else ''}")


if __name__ == "__main__":
    {"train": train, "score": score, "table": table}[sys.argv[1]](*sys.argv[2:])
