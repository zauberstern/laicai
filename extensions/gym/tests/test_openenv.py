"""Through OpenEnv's own server and client, over a socket."""

import os
import socket
import subprocess
import sys
import time

import pytest

pytest.importorskip("openenv")

from openenv.core import GenericEnvClient  # noqa: E402

from laicai_gym.envs import make  # noqa: E402

START = [0, 0, 1, 301_000, 1, [0]]


@pytest.fixture(scope="module")
def url(day):
    with socket.socket() as free:
        free.bind(("127.0.0.1", 0))
        port = free.getsockname()[1]
    env = {**os.environ, "LAICAI_GYM_DAYS": str(day.parent), "LAICAI_GYM_TASK": "maker"}
    command = [sys.executable, "-m", "uvicorn", "laicai_gym.openenv:app", "--port", str(port), "--log-level", "warning"]
    server = subprocess.Popen(command, env=env)
    for _ in range(300):
        with socket.socket() as knock:
            if knock.connect_ex(("127.0.0.1", port)) == 0:
                break
        assert server.poll() is None
        time.sleep(0.1)
    yield f"http://127.0.0.1:{port}"
    server.terminate()
    server.wait()


def test_two_sessions_play_the_game_that_gymnasium_plays(url, day):
    env = make("maker", [day])
    env.reset(options={"start": START})
    expected = [env.step([3, 3])[1] for _ in range(300)]
    env.close()
    with GenericEnvClient(base_url=url).sync() as one, GenericEnvClient(base_url=url).sync() as two:
        assert one.reset(start=START).observation["book"]["left"] == 300
        two.reset(start=START)
        got = []
        for step in range(300):
            result = one.step({"choice": [3, 3]})
            got.append(result.reward)
            if step < 5:
                two.step({"choice": [0, 0]})
        assert result.done and got == pytest.approx(expected) and any(got)
        assert two.state()["step_count"] == 5


def test_a_choice_that_does_not_exist_does_not_end_the_session(url):
    with GenericEnvClient(base_url=url).sync() as env:
        env.reset(start=START)
        with pytest.raises(Exception, match="choices are"):
            env.step({"choice": [9, 9]})
        assert env.step({"choice": [0, 0]}).observation["book"]["left"] == 299
