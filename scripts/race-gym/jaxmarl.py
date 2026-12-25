"""JaxMARL-HFT as a runner of the race (see race.py).

    python jaxmarl.py CHECKOUT LOBSTER_DATA steps|train|check ENVS CORES

Its own environment class and its own configuration for one market maker on
100 recorded messages a step, `mm_debug_fixed_quant.json`, with nothing
changed but where the data is. `steps` is its own speed test's loop: a
compiled scan over all environments, random actions. `train` is PPO
compiled whole, environment and all, as its own trainer does it, with the
network, the settings and the update that laicai's side uses. On a CPU a
compiled scan keeps one core busy, so that the environments are split over
CORES devices, which learn together as in its own `pmap` trainer. `check`
has the agent do nothing and compares the book with the recorded one.
"""

import dataclasses
import os
import pathlib
import sys

checkout, data, mode, envs, cores = *sys.argv[1:4], int(sys.argv[4]), int(sys.argv[5])
assert envs % cores == 0
each = envs // cores
os.environ["XLA_FLAGS"] = f"--xla_force_host_platform_device_count={cores}"
sys.path.insert(0, checkout)

import jax  # noqa: E402
import jax.numpy as jnp  # noqa: E402
import numpy as np  # noqa: E402
import optax  # noqa: E402
from gymnax_exchange.jaxen.marl_env import MARLEnv  # noqa: E402
from gymnax_exchange.jaxob.config_io import load_config_from_file  # noqa: E402
from laicai_gym.ppo import SETTINGS, act, learner, network  # noqa: E402
from worker import LENGTH, STEPS, serve  # noqa: E402

config = load_config_from_file(f"{checkout}/config/env_configs/mm_debug_fixed_quant.json")
where = pathlib.Path(data)
world = dataclasses.replace(
    config.world_config, dataPath=str(where), alphatradePath=str(where), stock="BTC", timePeriod="day",
    start_resolution=8 if mode == "check" else config.world_config.start_resolution,
)
os.makedirs(where / "saved_npz", exist_ok=True)
env = MARLEnv(key=jax.random.PRNGKey(0), multi_agent_config=dataclasses.replace(config, world_config=world))
params = env.default_params
reset = jax.vmap(env.reset_env, in_axes=(0, None))
step = jax.vmap(env.step, in_axes=(0, 0, 0, None))


def split(key, count):
    keys = jax.random.split(key, count + 1)
    return keys[0], keys[1:]


def begin(key):
    return reset(jax.random.split(key, each), params)


def play(state, key):
    def body(carry, _):
        state, key = carry
        key, keys = split(key, each)
        key, now = jax.random.split(key)
        choices = jax.random.randint(now, (each,), 0, 10)  # One agent: a bare number.
        _, state, _, _, _ = step(keys, state, [choices], params)
        return (state, key), None

    return jax.lax.scan(body, (state, key), None, length=STEPS)[0]


s = {**SETTINGS, "games": each, "length": LENGTH}
heads = (10,)
tx = optax.chain(optax.clip_by_global_norm(s["norm"]), optax.adam(s["rate"], eps=1e-5))
learn = learner(heads, tx, s, shared="cores")


def update(net, x, state, key):
    def body(carry, _):
        x, state, key = carry
        key, now, _ = jax.random.split(key, 3)
        key, keys = split(key, each)
        choices, logs, values = act(net[0], x, heads, now)
        after, state, rewards, dones, _ = step(keys, state, [choices[:, 0]], params)
        over = jnp.asarray(dones["__all__"], jnp.float32).reshape(each)
        return (after[0].reshape(each, -1), state, key), (x, choices, logs, values, rewards[0].reshape(each), over)

    (x, state, key), rows = jax.lax.scan(body, (x, state, key), None, length=LENGTH)
    key, now, late = jax.random.split(key, 3)
    net = learn(net, now, *rows, act(net[0], x, heads, late)[2])
    return net, x, state, key


def check():
    """With an agent that does nothing, the best prices after so many
    messages are those of the recorded book, which its loader keeps for
    every start: here one every eight steps."""
    state = begin(jax.random.PRNGKey(3))[1]
    base = env.base_env
    starts, first = np.asarray(base.start_indeces), np.asarray(state.world_state.start_index)
    window = np.asarray(state.world_state.window_index)
    one, near, all_ = jax.jit(step), np.zeros(8, int), np.zeros(8, int)
    for turn in range(1, STEPS):
        _, state, _, _, _ = one(jax.random.split(jax.random.PRNGKey(turn), each), state, [jnp.full(each, 9)], params)
        for i in range(each) if turn % 8 == 0 else ():
            later = window[i] + turn // 8
            if later < len(starts) and starts[later] == first[i] + 100 * turn:
                book = np.asarray(base.books[later])
                world = state.world_state
                miss = abs(int(book[0]) - int(world.best_asks[i, -1, 0])) + abs(int(book[2]) - int(world.best_bids[i, -1, 0]))
                near[turn // 8] += miss == 0
                all_[turn // 8] += 1
    print(f"{near.sum()} of {all_.sum()} best bids and offers are the recorded ones")
    print("after 8, 16, ... steps:", *(f"{n}/{a}" for n, a in zip(near[1:], all_[1:])))


if mode == "check":
    sys.exit(check())

keys = jax.random.split(jax.random.PRNGKey(1), cores)
obs, state = jax.pmap(begin)(keys)

if mode == "steps":
    play = jax.pmap(play)

    def go():
        global state, keys
        state, keys = play(state, keys)
        jax.block_until_ready(state)
        return envs * STEPS

else:
    x = obs[0].reshape(cores, each, -1)
    first = network(jax.random.key(2), x.shape[-1], s["hidden"], heads)
    net = jax.tree.map(lambda leaf: jnp.stack([leaf] * cores), (first, tx.init(first)))
    update = jax.pmap(update, axis_name="cores")

    def go():
        global net, x, state, keys
        net, x, state, keys = update(net, x, state, keys)
        jax.block_until_ready(net)
        return envs * LENGTH


serve(go, {"side": "JaxMARL-HFT", "envs": envs, "width": int(obs[0].shape[-1])})
