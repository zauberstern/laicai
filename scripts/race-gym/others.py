"""ABIDES and tradefloor as runners of the race (see race.py).

    python others.py abides CHECKOUT SECONDS PROCESSES
    python others.py tradefloor PROCESSES

Neither can replay a recorded day, so each runs its own market, in as many
processes as there are cores. ABIDES: `rmsc04`, its background of about a
thousand agents, with its daily investor, a step every SECONDS of market
time; `count` in place of PROCESSES says how many orders that is.
tradefloor: its trading environment with one name, three choices and a pool
of sixteen markets.
"""

import json
import multiprocessing
import random
import sys
import time
import types

from worker import TURN


def abides(checkout, seconds):
    # Its package registers itself with ray on import and uses it for
    # nothing else here.
    for name in ("ray", "ray.tune", "ray.tune.registry"):
        sys.modules[name] = types.ModuleType(name)
    sys.modules["ray.tune.registry"].register_env = lambda *_: None
    custom = types.ModuleType("custom")
    custom.MyCallbacks = object
    sys.modules["abides_gym.envs.markets_execution_custom_metrics"] = custom
    for part in ("core", "markets", "gym"):
        sys.path.insert(0, f"{checkout}/abides-{part}")
    from abides_gym.envs.markets_daily_investor_environment_v0 import SubGymMarketsDailyInvestorEnv_v0

    env = SubGymMarketsDailyInvestorEnv_v0(background_config="rmsc04", timestep_duration=f"{seconds}s")
    return env, 3


def tradefloor():
    from tradefloor.gym import TradingEnv

    # A pool of markets is built once and forked at every reset, which its
    # documentation gives as the way to train.
    return TradingEnv(names=1, action_mode="discrete", seeds=range(16)), 3


def one(make, args, number, pipe):
    random.seed(number)
    env, choices = make(*args)
    if hasattr(env, "seed"):
        env.seed(number)
    # tradefloor builds each market of its pool the first time it draws it.
    for _ in range(1 if make is abides else 100):
        env.reset()
    pipe.send("ready")
    while pipe.recv() == "go":
        steps, began = 0, time.perf_counter()
        while time.perf_counter() - began < TURN:
            # Old gym says it is over in one place, gymnasium in two.
            if any(env.step(random.randrange(choices))[2:-1]):
                env.reset()
            steps += 1
        pipe.send(steps)


def count(env, choices, steps=200):
    """Orders and cancels that reach the exchange in a step."""
    env.seed(1)
    env.reset()
    exchange = next(a for a in env.kernel.agents if "Exchange" in type(a).__name__)
    kinds, receive = {}, exchange.receive_message

    def counted(now, sender, message):
        kinds[type(message).__name__] = kinds.get(type(message).__name__, 0) + 1
        return receive(now, sender, message)

    exchange.receive_message = counted
    for _ in range(steps):
        env.step(random.randrange(choices))
    print({kind: round(n / steps, 1) for kind, n in kinds.items()})


def main():
    make, args, side = (abides, sys.argv[2:4], "ABIDES") if sys.argv[1] == "abides" else (tradefloor, (), "tradefloor")
    if sys.argv[-1] == "count":
        return count(*make(*args))
    pipes = []
    for number in range(int(sys.argv[-1])):
        here, there = multiprocessing.Pipe()
        multiprocessing.Process(target=one, args=(make, args, number, there), daemon=True).start()
        pipes.append(here)
    for pipe in pipes:
        pipe.recv()
    print(json.dumps({"ready": True, "side": side, "envs": len(pipes)}), flush=True)
    for line in sys.stdin:
        began = time.perf_counter()
        for pipe in pipes:
            pipe.send("go")
        steps = sum(pipe.recv() for pipe in pipes)
        print(json.dumps({"steps": steps, "seconds": round(time.perf_counter() - began, 4)}), flush=True)


if __name__ == "__main__":
    main()
