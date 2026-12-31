"""Environments: many games at once for training, and one as a Gymnasium
environment for everybody else."""

import copy

import numpy as np

from .client import Server
from .tasks import DOLLAR, TASKS


class Games:
    """`games` games of one task, all in step. A game starts at a random
    moment of a random market unless `reset` is told where. `flags` go to
    the server in place of the task's own; a step counted in acts
    (`step_acts`) replaces one counted in milliseconds. With `group`, each
    start is dealt to that many tables next to each other, so that what sets
    their games apart is what their agents do. `others` fills more seats:
    for each a task, an agent for it, and the share of the tables at which
    it plays; at the rest its seat does nothing. All of a table meet in one
    book, under the task's own flags. Its goal is to hold nothing at the end, so
    the task has to allow a position on the way (`hold`), as `maker` does."""

    def __init__(self, task, days, games=64, seed=0, group=1, others=(), **flags):
        if group < 1 or games % group:
            raise ValueError(f"{games} games are not groups of {group}")
        # The task as it is played here: what it says of its steps, its
        # range and its fees has to be what the server was told.
        self.task = copy.copy(TASKS[task] if isinstance(task, str) else task)
        self.task.flags = {**self.task.flags, **flags}
        if flags.get("step_acts"):
            self.task.flags.pop("step_ms", None)
        if others and not self.task.flags.get("hold"):
            raise ValueError("another seat could not trade here: the task allows no position beside its goal (`hold`)")
        self.others = [(TASKS[own] if isinstance(own, str) else own, agent, round(share * games)) for own, agent, share in others]
        self.server = Server(days, games=games, agents=1 + len(self.others), **self.task.flags)
        self.games, self.group, self.at = games, group, self.server.at
        self.dice = np.random.default_rng(seed)
        self.lasts = self.task.flags["steps"] * self.task.flags.get("step_ms", 0)
        self.markets = [
            (d, m, market["opens"], market["closes"])
            for d, day in enumerate(self.server.days)
            for m, market in enumerate(day["markets"])
        ]

    def anywhere(self):
        """A random start for each game, away from the market's first and
        last half minute; the same for all of a group."""
        groups = self.games // self.group
        goals = self.task.goals(self.dice, groups)
        starts = []
        for table, pick in enumerate(self.dice.integers(len(self.markets), size=groups)):
            day, market, opens, closes = self.markets[pick]
            when = self.dice.integers(opens + 30_000, closes - self.lasts - 30_000)
            starts.append((table, day, market, int(when), int(self.dice.integers(1 << 62)), [int(goals[table])]))
        return [(start[0] * self.group + copy, *start[1:]) for start in starts for copy in range(self.group)]

    def _show(self, seen):
        self.seen, self.beside = seen[:, 0], seen[:, 1:]
        middle = self.seen[:, self.at["middle"]] / 2
        self.past.append(middle)
        past = np.stack([self.past[max(-2, -len(self.past))], self.past[max(-11, -len(self.past))]], 1)
        del self.past[:-11]
        self.ago = past
        return self.task.features(self.seen, self.at, past)

    def reset(self, starts=None):
        self.past, self.steps = [], 0
        seats = [0] * len(self.others)
        seen = self.server.start([(*start[:-1], [*start[-1], *seats]) for start in starts or self.anywhere()])
        self.worth = np.zeros(self.games)
        return self._show(seen)

    def step(self, choices):
        """Plays the agents' choices. Returns features, rewards in dollars
        and whether the games are over; they are over together, and the
        features are then those of the next games."""
        self.send(choices)
        return self.receive()

    def send(self, choices):
        choices, heads = np.asarray(choices), np.array(self.task.heads)
        if choices.shape != (self.games, len(heads)) or ((choices < 0) | (choices >= heads)).any():
            raise ValueError(f"choices are {self.games} rows of {len(heads)}, each from 0 to below {tuple(heads.tolist())}")
        moves = [self.task.moves(self.seen, self.at, choices)]
        for seat, (task, agent, tables) in enumerate(self.others):
            seen = self.beside[:, seat]
            own = task.moves(seen, self.at, np.asarray(agent(seen, self.at, task.features(seen, self.at, self.ago))))
            own[tables:] = 0
            moves.append(own)
        moves = np.concatenate(moves, 1)
        self.server.send(np.concatenate([[2], moves.ravel()]))

    def receive(self):
        open_ = self.seen[:, self.at["position"]] - self.seen[:, self.at["goal"]]
        middle = self.seen[:, self.at["middle"]]
        features = self._show(self.server._seen(self.games))
        worth = self.seen[:, self.at["worth"]] / 2 / DOLLAR
        reward, self.worth = worth - self.worth, worth
        # The part of the reward that the price made and not the agent: the
        # move of the middle price on what was open before the step.
        self.luck = open_ * (self.seen[:, self.at["middle"]] - middle) / 2 / DOLLAR
        self.steps += 1
        over = self.steps == self.task.flags["steps"]
        self.ended = worth if over else None
        return (self.reset() if over else features), reward, over

    def close(self):
        self.server.close()


def make(task, days, seed=0, **flags):
    """One game at a time, as a `gymnasium.Env`."""
    import gymnasium

    class Env(gymnasium.Env):
        metadata = {"render_modes": []}

        def __init__(self):
            self.games = Games(task, days, games=1, seed=seed, **flags)
            shape = (self.games.task.width,)
            self.observation_space = gymnasium.spaces.Box(-np.inf, np.inf, shape, np.float32)
            self.action_space = gymnasium.spaces.MultiDiscrete(self.games.task.heads)

        def _info(self):
            return dict(zip(self.games.server.sees, self.games.seen[0].tolist()))

        def reset(self, *, seed=None, options=None):
            super().reset(seed=seed)
            if seed is not None:
                self.games.dice = np.random.default_rng(seed)
            start = (options or {}).get("start")
            features = self.games.reset(start and [start])
            return features[0], self._info()

        def step(self, action):
            games = self.games
            games.send(np.asarray(action)[None])
            features = games._show(games.server._seen(1))
            worth = games.seen[:, games.at["worth"]] / 2 / DOLLAR
            reward, games.worth = worth - games.worth, worth
            over = bool(games.seen[0, games.at["left"]] == 0)
            return features[0], float(reward[0]), over, False, self._info()

        def close(self):
            self.games.close()

    return Env()
