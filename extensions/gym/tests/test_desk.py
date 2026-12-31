"""The questions on the books through OpenEnv's own server and client."""

import json
import os
import socket
import subprocess
import sys
import time

import pytest

pytest.importorskip("openenv")

from openenv.core import GenericEnvClient  # noqa: E402

from laicai_gym.books import WAYS, Desk  # noqa: E402
from laicai_gym.desk import TOOLS, described  # noqa: E402
from test_books import honest  # noqa: E402


@pytest.fixture(scope="module")
def url():
    with socket.socket() as free:
        free.bind(("127.0.0.1", 0))
        port = free.getsockname()[1]
    command = [sys.executable, "-m", "uvicorn", "laicai_gym.desk:app", "--port", str(port), "--log-level", "warning"]
    server = subprocess.Popen(command, env=dict(os.environ))
    for _ in range(300):
        with socket.socket() as knock:
            if knock.connect_ex(("127.0.0.1", port)) == 0:
                break
        assert server.poll() is None
        time.sleep(0.1)
    yield f"http://127.0.0.1:{port}"
    server.terminate()
    server.wait()


class Remote:
    """A desk at the other end of a socket, for the honest solver."""

    def __init__(self, env):
        self.env = env

    def __getattr__(self, tool):
        names = [one for one in TOOLS[tool].__code__.co_varnames[1 : TOOLS[tool].__code__.co_argcount]]

        def call(*given):
            self.last = self.env.step({"tool": tool, "arguments": dict(zip(names, given))})
            return self.last.observation["text"]

        return call


def test_every_kind_of_question_pays_over_a_socket_and_two_sessions_stay_apart(url):
    with GenericEnvClient(base_url=url).sync() as one, GenericEnvClient(base_url=url).sync() as two:
        for way in WAYS:
            first, second = one.reset(seed=8, way=way), two.reset(seed=8, way=way)
            assert first.observation["text"] == second.observation["text"] == Desk().reset(seed=8, way=way)
            good, bad = Remote(one), Remote(two)
            good.answer(honest(good, first.observation["text"]))
            bad.answer("I do not know.")
            assert (good.last.done, good.last.reward, bad.last.done, bad.last.reward) == (True, 1.0, True, 0.0), way


def test_a_tool_that_is_not_there_is_refused_and_the_question_stays_open(url):
    with GenericEnvClient(base_url=url).sync() as env:
        question = env.reset(seed=1, way="cash").observation["text"]
        for tool, arguments in (("get_reward", {}), ("reset", {"seed": 2}), ("_stop", {}), ("nav", {"on": "2026-01-01"}), ("exposure", {"top": "all"}), ("breakdown", {})):
            result = env.step({"tool": tool, "arguments": arguments})
            assert result.observation["text"].startswith("refused") and not result.done, tool
        desk = Remote(env)
        desk.answer(honest(desk, question))
        assert desk.last.reward == 1.0


def test_the_tools_are_described_as_they_are():
    told = {one["function"]["name"]: one["function"] for one in described()}
    assert set(told) == {"nav", "exposure", "breakdown", "check_trade", "transactions", "read_document", "book_document", "answer"}
    assert told["check_trade"]["parameters"]["required"] == ["isin", "amount"] and told["exposure"]["parameters"]["required"] == []
    assert told["exposure"]["parameters"]["properties"]["top"]["type"] == "integer"
    assert all(one["description"] and all(given["description"] for given in one["parameters"]["properties"].values()) for one in told.values())
    json.dumps(described())


def test_trl_finds_the_tools_and_the_reward_where_it_looks_for_them():
    """What `GRPOTrainer(environment_factory=Desk)` does with the class
    before it trains, without TRL: every public method but these two is a
    tool, and the reward comes from the desk itself."""
    import inspect

    public = {name for name, _ in inspect.getmembers(Desk, inspect.isfunction) if not name.startswith("_")}
    assert public - {"reset", "get_reward"} == set(TOOLS)
    desk = Desk()
    assert isinstance(desk.reset(prompt="whatever is in the dataset", seed=3), str) and desk.get_reward() == 0.0
