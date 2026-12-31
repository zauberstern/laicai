"""The questions of `laicai_gym.books` as an OpenEnv environment (needs
openenv-core).

    uvicorn laicai_gym.desk:app

An action is a tool and what it is asked, and the last one is `answer`,
which ends the episode and pays it. Every session has a client, a gateway
and a signed log of its own.
"""

import inspect
import json
import os
import typing
import uuid

from openenv.core.env_server import Environment, create_app
from openenv.core.env_server.types import Action, Observation, State
from pydantic import Field

from .books import Desk

TOOLS = {name: tool for name, tool in inspect.getmembers(Desk, inspect.isfunction) if not name.startswith("_") and name not in ("reset", "get_reward")}


def described():
    """The tools as a model is told of them, in the shape most trainers take."""
    kinds = {int: "integer", str: "string"}
    out = []
    for name, tool in TOOLS.items():
        hints, given = typing.get_type_hints(tool), list(inspect.signature(tool).parameters.values())[1:]
        about, _, rest = inspect.getdoc(tool).partition("\n\n")
        lines = dict(line.strip().split(": ", 1) for line in rest.partition("Returns:")[0].splitlines() if ": " in line)
        properties = {one.name: {"type": kinds[hints[one.name]], "description": lines[one.name]} for one in given}
        needed = [one.name for one in given if one.default is one.empty]
        out.append({"type": "function", "function": {"name": name, "description": about, "parameters": {"type": "object", "properties": properties, "required": needed}}})
    return out


class Call(Action):
    """A tool, and what it is asked."""

    tool: str = Field(..., description="One of: " + ", ".join(TOOLS))
    arguments: dict[str, typing.Any] = Field(default_factory=dict, description="By name")


class Told(Observation):
    """The question first, and then what each tool says."""

    text: str = ""
    tools: list[dict[str, typing.Any]] = Field(default_factory=list, description="The tools there are, told once with the question")


class Asking(State):
    """The question that is open."""

    question: str = ""


class Books(Environment[Call, Told, Asking]):
    SUPPORTS_CONCURRENT_SESSIONS = True

    def __init__(self):
        super().__init__()
        self.desk, self.over = Desk(), True
        self._state = Asking()

    def reset(self, seed=None, episode_id=None, way=None, **_):
        """The question of this seed; `way` asks for one kind of question."""
        question = self.desk.reset(seed=seed, way=way)
        self.over = False
        self._state = Asking(question=question, episode_id=episode_id or str(uuid.uuid4()), step_count=0)
        return Told(text=question, tools=described(), done=False, reward=0.0)

    def step(self, action, timeout_s=None, **_):
        if self.over:
            raise RuntimeError("no question is open; reset first")
        self._state.step_count += 1
        tool = TOOLS.get(action.tool)
        try:
            if tool is None:
                raise TypeError(f"there is no tool {json.dumps(action.tool)}")
            inspect.signature(tool).bind(self.desk, **action.arguments)
        except TypeError as wrong:
            return Told(text=f"refused: {wrong}", done=False, reward=0.0)
        text = tool(self.desk, **action.arguments)
        self.over = action.tool == "answer"
        return Told(text=text, done=self.over, reward=self.desk.get_reward() if self.over else 0.0)

    @property
    def state(self):
        return self._state

    def close(self):
        self.desk._stop()


def __getattr__(name):
    # The app is made when somebody asks for it, not on import.
    if name == "app":
        return create_app(Books, Call, Told, env_name="laicai_books", max_concurrent_envs=int(os.environ.get("LAICAI_GYM_SESSIONS", "8")))
    raise AttributeError(name)
