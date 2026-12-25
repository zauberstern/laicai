"""laicai's side of the race (see race.py).

    python laicai.py DAY steps|train GAMES THREADS [MARKETS]

The market maker of JaxMARL-HFT's `mm_debug_fixed_quant.json` on laicai's
gym: 64 steps of 100 recorded acts, the same eight things seen and the
same ten choices, among the same recorded markets.
"""

import os
import sys

day, mode, games, threads = sys.argv[1], sys.argv[2], int(sys.argv[3]), int(sys.argv[4])
markets = int(sys.argv[5]) if len(sys.argv) > 5 else 8

import jax  # noqa: E402
import numpy as np  # noqa: E402
import optax  # noqa: E402
from laicai_gym.envs import Games  # noqa: E402
from laicai_gym.ppo import SETTINGS, act, learner, network  # noqa: E402
from laicai_gym.tasks import FEES, SHARE, TICK, Task  # noqa: E402
from worker import LENGTH, STEPS, serve  # noqa: E402

# Half spreads away from the best bid and from the best offer.
BIDS = np.array([0, 1, 2, 3, 4, 0, 2, 5, 1, 0])
ASKS = np.array([0, 1, 2, 3, 4, 2, 0, 1, 5, 0])
FLAT = 9  # The tenth choice trades what is held away.


class Maker(Task):
    flags = {"steps": STEPS, "step_acts": 100, "hold": 500 * SHARE, "depth": 1, **FEES}
    heads = (10,)
    width = 8

    def moves(self, seen, at, choices):
        choice, position = choices[:, 0], seen[:, at["position"]]
        spread = np.maximum(seen[:, at["ask0_price"]] - seen[:, at["bid0_price"]], TICK)
        half, flat = spread // 2 // TICK + 1, choice == FLAT
        out = np.empty((len(choice), 1, 5), np.int64)
        across = spread // TICK + 10 * half
        out[:, 0, 0] = np.where(flat, across, -BIDS[choice] * half)
        out[:, 0, 1] = np.where(flat, np.maximum(-position, 0), 100 * SHARE)
        out[:, 0, 2] = np.where(flat, across, -ASKS[choice] * half)
        out[:, 0, 3] = np.where(flat, np.maximum(position, 0), 100 * SHARE)
        out[:, 0, 4] = flat
        return out

    def features(self, seen, at, past):
        see = lambda name: seen[:, at[name]]
        bid, ask = see("bid0_price"), see("ask0_price")
        columns = [bid, ask, ask - bid, see("bid0_size") / 1000, see("ask0_size") / 1000, see("middle") / 2, see("left"), see("position") / 1000]
        return (np.stack(columns, 1) / 1000).astype(np.float32)


def latest(file, acts):
    """For each market of a day's file, the moment after which fewer than
    `acts` of its acts are still to come."""
    data = np.memmap(file, np.uint8, "r")
    count = int(data[24:28].view("<u4")[0])
    begins, found = 28 + 48 * count, []
    for row in data[28:begins].reshape(count, 48):
        own = int(row[40:48].copy().view("<u8")[0])
        found.append(int(data[begins + 16 * (own - acts) :][:4].copy().view("<u4")[0]))
        begins += 16 * own
    return found


class Near(Games):
    def anywhere(self):
        """Any moment of the first markets with 6,400 acts still to come."""
        starts = []
        for table, market in enumerate(self.dice.integers(markets, size=self.games)):
            opens = self.markets[market][2]
            starts.append((table, 0, int(market), int(self.dice.integers(opens, LATEST[market])), table, [0]))
        return starts


LATEST = latest(day, STEPS * 100)


env = Near(Maker(), [day], games=games, threads=threads)

if mode == "steps":
    env.reset()

    def go():
        for _ in range(STEPS):
            env.step(env.dice.integers(0, 10, (games, 1)))
        return games * STEPS

else:
    s = {**SETTINGS, "games": games, "length": LENGTH}
    heads = env.task.heads
    tx = optax.chain(optax.clip_by_global_norm(s["norm"]), optax.adam(s["rate"], eps=1e-5))
    first = network(jax.random.key(2), env.task.width, s["hidden"], heads)
    net, learn, key, x = (first, tx.init(first)), learner(heads, tx, s), jax.random.key(1), env.reset()

    def go():
        global net, key, x
        rows = []
        for _ in range(LENGTH):
            key, now = jax.random.split(key)
            choices, logs, values = act(net[0], x, heads, now)
            after, reward, over = env.step(np.asarray(choices))
            rows.append((x, choices, logs, values, reward.astype(np.float32), np.full(games, over, np.float32)))
            x = after
        key, now, late = jax.random.split(key, 3)
        net = learn(net, now, *(np.stack(c) for c in zip(*rows)), act(net[0], x, heads, late)[2])
        jax.block_until_ready(net)
        return games * LENGTH


serve(go, {"side": "laicai", "envs": games, "width": env.task.width})
env.close()
os._exit(0)
