"""The tasks as an OpenEnv environment (needs openenv-core).

    LAICAI_GYM_TASK=execution LAICAI_GYM_DAYS=/days uvicorn laicai_gym.openenv:app

Every session has its own games and its own server process.
"""

import glob
import os
import uuid

from openenv.core.env_server import Environment, create_app
from openenv.core.env_server.types import Action, Observation, State
from pydantic import Field

from .envs import make


class Choice(Action):
    """One step's choice."""

    choice: list[int] = Field(..., description="One number for each head of the task: two for the maker, one for execution")


class Seen(Observation):
    """What the agent sees."""

    features: list[float] = Field(default_factory=list, description="What a network is shown")
    book: dict[str, int] = Field(default_factory=dict, description="The same in whole numbers, as the server says it")


class Playing(State):
    """The game being played."""

    task: str = ""


class Market(Environment[Choice, Seen, Playing]):
    SUPPORTS_CONCURRENT_SESSIONS = True

    def __init__(self, task=None, days=None):
        super().__init__()
        self.task = task or os.environ.get("LAICAI_GYM_TASK", "maker")
        days = days or sorted(glob.glob(os.path.join(os.environ.get("LAICAI_GYM_DAYS", "."), "*.day")))
        if not days:
            raise FileNotFoundError("no day files; set LAICAI_GYM_DAYS to a directory of them")
        self.env = make(self.task, days)
        self.over = True
        self._state = Playing(task=self.task)

    def reset(self, seed=None, episode_id=None, start=None, **_):
        """Starts a game: anywhere, or at `start` = [0, day, market, at, seed, [goal]]
        with `at` in milliseconds of that market's record."""
        features, book = self.env.reset(seed=seed, options={"start": start} if start else None)
        self.over = False
        self._state = Playing(task=self.task, episode_id=episode_id or str(uuid.uuid4()), step_count=0)
        return Seen(features=features.tolist(), book=book, done=False, reward=0.0)

    def step(self, action, timeout_s=None, **_):
        if self.over:
            raise RuntimeError("no game is being played; reset first")
        features, reward, self.over, _, book = self.env.step(action.choice)
        self._state.step_count += 1
        return Seen(features=features.tolist(), book=book, done=self.over, reward=reward)

    @property
    def state(self):
        return self._state

    def close(self):
        self.env.close()


def __getattr__(name):
    # The app is made when somebody asks for it, not on import.
    if name == "app":
        return create_app(Market, Choice, Seen, env_name="laicai_gym", max_concurrent_envs=int(os.environ.get("LAICAI_GYM_SESSIONS", "4")))
    raise AttributeError(name)
