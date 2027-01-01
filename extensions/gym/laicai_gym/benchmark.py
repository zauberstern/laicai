"""The benchmark: which days, which games, and how an agent is scored.

    python -m laicai_gym.benchmark DIRECTORY maker lean

An agent plays the same fixed games as every other: in each market of a
day one game from the same moment, and in the execution task two, one
buying and one selling, so that where the price goes favours nobody. Its
score for a day is the mean over the day's games, in dollars, after fees,
everything closed.
"""

import json
import pathlib
import sys

import numpy as np

from .envs import Games
from .tasks import TASKS, Lean, Nothing, Patient, Twap


def _days(month, first, last):
    return [f"2026-{month:02}-{day:02}" for day in range(first, last + 1)]


# In the order of time. 10 April is in none of them: earlier work on laicai
# had looked at it.
SEEN = "2026-04-10"
SPLITS = {
    "train": _days(3, 6, 11),
    "tune": _days(3, 15, 17),
    "test": _days(3, 18, 22) + _days(4, 3, 9) + _days(4, 14, 21),
}
# How the simple rules came out on the tuning days.
RULES = {
    "nothing": Nothing,
    "lean": lambda: Lean(behind=2, most=0),
    "twap": Twap,
    "patient": lambda: Patient(better=0, last=10),
}


def files(directory, split):
    return [pathlib.Path(directory) / f"{day}.day" for day in SPLITS[split]]


def games(task, days, afters=None):
    """The fixed games of these days, as starts of table 0, 1, 2, ...
    `afters` are other moments to start at than the benchmark's one, in
    milliseconds after a market opens."""
    starts = []
    for d, day in enumerate(days):
        for m, market in enumerate(day["markets"]):
            for after in afters or (task.after,):
                for goal in (task.goal, -task.goal) if task.goal else (0,):
                    starts.append((len(starts), d, m, market["opens"] + after, m, [goal]))
    return starts


def play(task, file, agents, afters=None, **flags):
    """Has each agent play a day's games. An agent is called with what the
    server says, its columns' places and the features, and returns a row of
    choices for each game. Returns the scores in dollars, [agent, game]."""
    from .client import Server

    task = TASKS[task] if isinstance(task, str) else task
    with Server([file]) as server:
        starts = games(task, server.days, afters)
    count = len(starts)
    # Every agent has its own table for every game, so that they go side by
    # side and none meets another.
    both = [(a * count + t, d, m, at, seed, goals) for a in range(len(agents)) for t, d, m, at, seed, goals in starts]
    env = Games(task, [file], games=len(both), **flags)
    features, over = env.reset(both), False
    env.reset = lambda: None
    while not over:
        choices = []
        for a, agent in enumerate(agents):
            own = slice(a * count, (a + 1) * count)
            choices.append(np.asarray(agent(env.seen[own], env.at, features[own]))[:, : len(task.heads)])
        features, _, over = env.step(np.concatenate(choices))
    env.close()
    return env.ended.reshape(len(agents), count)


def main():
    if len(sys.argv) < 4:
        sys.exit(__doc__)
    directory, task, *rules = sys.argv[1:]
    for file in files(directory, "test"):
        scores = play(task, file, [RULES[rule]() for rule in rules])
        print(json.dumps({"day": file.stem, **{r: round(float(s.mean()), 4) for r, s in zip(rules, scores)}}))


if __name__ == "__main__":
    main()
