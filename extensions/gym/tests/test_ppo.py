import numpy as np
import pytest

pytest.importorskip("jax")
pytest.importorskip("optax")

from laicai_gym.envs import Games  # noqa: E402
from laicai_gym.ppo import advantages, beside, load, run, save, train  # noqa: E402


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


def test_a_copy_is_paid_what_it_got_more_than_the_others_of_its_group():
    got = beside(np.array([5.0, 1.0, 3.0, 10.0, 10.0, 10.0]), 3)
    np.testing.assert_allclose(got, [5 - 2, 1 - 4, 3 - 3, 0, 0, 0])


def test_what_the_others_got_says_nothing_about_ones_own_choice():
    """What is taken off depends on the market and the others alone, so the
    mean gain of a choice over the other choice stays what it was."""
    dice = np.random.default_rng(0)
    choice, market = dice.integers(2, size=(20_000, 4)), dice.normal(0, 50, (20_000, 1))
    paid = (choice * 2.0 + market + dice.normal(0, 1, choice.shape)).ravel()
    own, after = choice.ravel() == 1, beside(paid, 4)
    assert after[own].mean() - after[~own].mean() == pytest.approx(2, abs=0.05)
    assert after.std() < paid.std() / 20


def test_a_group_plays_one_start_and_does_as_one_until_its_choices_differ(day):
    env = Games("execution", [day], games=8, group=4, seed=3, threads=1)
    starts = env.anywhere()
    assert [start[0] for start in starts] == list(range(8))
    assert len({str(start[1:]) for start in starts[:4]}) == len({str(start[1:]) for start in starts[4:]}) == 1
    assert starts[0][1:] != starts[4][1:]
    env.reset(starts)
    same, _, _ = env.step(np.full((8, 1), 5))
    assert (same[:4] == same[0]).all()
    apart, reward, _ = env.step(np.array([[0], [7]] * 4))
    assert (apart[0] != apart[1]).any() and (beside(reward, 4)[:4] != 0).any()
    env.close()
    # Alone, the games are the ones they always were.
    one, other = (Games("execution", [day], games=8, seed=3, threads=1, **more) for more in ({}, {"group": 1}))
    assert one.anywhere() == other.anywhere()
    one.close(), other.close()
    with pytest.raises(ValueError, match="groups of"):
        Games("execution", [day], games=8, group=3)


def test_groups_that_are_compared_have_to_be_groups_that_are_dealt():
    with pytest.raises(ValueError, match="groups of 1"):
        train(Signs(32), (2, 2), 2, group=4)


def test_a_luck_that_a_group_shares_does_not_keep_it_from_learning():
    class Loud(Signs):
        """What the signs pay, and a hundred times as much that each group
        gets alike whatever it chooses."""

        group = 4

        def step(self, choices):
            x, reward, over = super().step(choices)
            return x, reward + np.repeat(self.dice.normal(0, 100, self.games // 4), 4), over

    settings = dict(games=32, length=20, steps=25_600, rate=3e-3, scale=1.0)
    x = np.array([[1, 1], [1, -1], [-1, 1], [-1, -1]], np.float32)
    right = lambda env, **more: (np.asarray(run(train(env, (2, 2), 2, seed=1, **settings, **more)["choice"], x)).reshape(4, 2, 2).argmax(2) == (x > 0)).mean()
    assert right(Loud(32), group=4) == 1.0


class Told:
    """The first step shows a sign, and the last of six pays for naming it."""

    def __init__(self, games):
        self.dice, self.games, self.task = np.random.default_rng(0), games, None

    def reset(self):
        self.steps, self.sign = 0, self.dice.choice([-1.0, 1.0], self.games)
        return self._show()

    def _show(self):
        return np.stack([self.sign * (self.steps == 0), np.full(self.games, self.steps == 5)], 1).astype(np.float32)

    def step(self, choices):
        self.steps += 1
        over = self.steps == 6
        reward = ((choices[:, 0] == (self.sign > 0)) * over).astype(float)
        if over:
            self.ended = reward
        return self.reset() if over else self._show(), reward, over


def test_a_memory_names_at_the_end_what_only_the_beginning_showed(tmp_path):
    settings = dict(games=64, length=15, steps=120_000, rate=3e-3, scale=1.0, entropy=0.001)
    plain, own = (train(Told(64), (2,), 2, seed=1, memory=memory, **settings) for memory in (0, 16))
    save(tmp_path / "own.npz", own)
    right = []
    for net in (plain, own):
        save(tmp_path / "net.npz", net)
        agent, env, got = load(tmp_path / "net.npz", (2,)), Told(200), []
        x = env.reset()
        for _ in range(18):  # Three games, one after the other, with one agent.
            choices = agent(np.full((200, 1), 6 - env.steps), {"left": 0}, x)
            x, reward, over = env.step(choices)
            if over:
                got.append(reward.mean())
        right.append(got)
    assert max(right[0]) < 0.65 and min(right[1]) > 0.97, right
