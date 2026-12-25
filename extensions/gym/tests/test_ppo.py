import numpy as np
import pytest

pytest.importorskip("jax")
pytest.importorskip("optax")

from laicai_gym.ppo import advantages, load, run, save, train  # noqa: E402


def test_advantages_by_hand():
    rewards, values = np.array([[1.0], [2.0], [3.0]]), np.array([[0.5], [1.0], [1.5]])
    over = np.array([[0.0], [1.0], [0.0]])
    got = advantages(rewards, values, np.array([4.0]), over, 0.9, 0.5)
    # The last: 3 + 0.9 x 4 - 1.5. The second ends a game: 2 - 1. The first:
    # 1 + 0.9 x 1 - 0.5 + 0.9 x 0.5 x 1.
    np.testing.assert_allclose(got[:, 0], [1.85, 1.0, 5.1], rtol=1e-6)


class Signs:
    """Two choices, each paid when it names the sign of its feature."""

    def __init__(self, games):
        self.dice, self.games = np.random.default_rng(0), games

    def reset(self):
        self.x = self.dice.choice([-1.0, 1.0], (self.games, 2)).astype(np.float32)
        self.steps = 0
        return self.x

    def step(self, choices):
        reward = (choices == (self.x > 0)).mean(1).astype(float)
        self.steps += 1
        over = self.steps == 10
        if over:
            self.ended = reward
            return self.reset(), reward, over
        self.x = self.dice.choice([-1.0, 1.0], (self.games, 2)).astype(np.float32)
        return self.x, reward, over


def test_a_price_on_being_sure_keeps_it_unsure():
    settings = dict(games=32, length=20, steps=25_600, rate=3e-3, scale=1.0)
    x = np.ones((1, 2), np.float32)
    sure, unsure = (np.abs(np.diff(np.asarray(run(train(Signs(32), (2, 2), 2, seed=1, entropy=e, **settings)["choice"], x))[0, :2]))[0] for e in (0.0, 5.0))
    assert sure > 2 and unsure < 0.5


def test_it_learns_and_a_saved_network_chooses_the_same(tmp_path):
    settings = dict(games=32, length=20, steps=25_600, rate=3e-3, scale=1.0)
    first, again = (train(Signs(32), (2, 2), 2, seed=1, **settings) for _ in range(2))
    assert all((a[k] == b[k]).all() for net in first for a, b in zip(first[net], again[net]) for k in a)
    save(tmp_path / "net.npz", first)
    agent = load(tmp_path / "net.npz", (2, 2))
    x = np.array([[1, 1], [1, -1], [-1, 1], [-1, -1]], np.float32)
    assert agent(None, None, x).tolist() == [[1, 1], [1, 0], [0, 1], [0, 0]]
