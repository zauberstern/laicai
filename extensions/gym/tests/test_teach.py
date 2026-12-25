import numpy as np
import pytest

pytest.importorskip("jax")
pytest.importorskip("optax")

from laicai_gym.benchmark import games, play  # noqa: E402
from laicai_gym.envs import Games  # noqa: E402
from laicai_gym.tasks import SHARE, Execution, Nothing, Patient, Twap  # noqa: E402
from laicai_gym.teach import JUDGED, Ahead, Kept, Paced, asked, fit, fitted, found, gains, load, save, surely, worth  # noqa: E402


def _columns():
    names = ["middle", "position", "goal", "left", "closes_in", "all_bought", "all_sold", "bought", "sold", "worth"]
    names += [f"{side}_{what}" for side in ("bid", "ask") for what in ("price", "left", "ahead")]
    return names + [f"{side}{level}_{what}" for side in ("bid", "ask") for level in range(5) for what in ("price", "size")]


def test_the_schedule_is_shown_beside_what_was_shown_before():
    task, plain = Paced(), Execution()
    at = {name: i for i, name in enumerate(_columns())}
    seen = np.zeros((3, len(at)), np.int64)
    # Bought 250 of 1,000 with 90 of 120 steps left; sold 100 of 1,000 with
    # 84 left, which is a step on which TWAP takes; and nothing yet at the start.
    seen[:, at["left"]] = [90, 84, 120]
    seen[:, at["goal"]] = [1000 * SHARE, -1000 * SHARE, 1000 * SHARE]
    seen[:, at["position"]] = [250 * SHARE, -100 * SHARE, 0]
    past = np.full((3, 2), 500.0)
    x = task.features(seen, at, past)
    assert x.shape == (3, task.width) and task.width == plain.width + 2
    np.testing.assert_array_equal(x[:, :-2], plain.features(seen, at, past))
    np.testing.assert_allclose(x[:, -2], [0.75 - 0.75, 0.9 - 0.7, 0.0], atol=1e-6)
    assert x[:, -1].tolist() == [0, 1, 1]


def test_what_a_choice_gains_is_asked_in_the_very_same_game(day):
    task, rule = Paced(), Twap()
    shown, gained, played = asked(task, [day], rule, games=6, rounds=3, moments=5, seed=4, threads=1)
    assert shown.shape == (6, 5, task.width) and gained.shape == (6, 5, 8) and played.shape == (6, 5)
    # The rule's own choice ends as the rule's own game, to the cent.
    own = np.take_along_axis(gained, played[..., None], 2)
    assert (own == 0).all() and (gained != 0).mean() > 0.3
    # On its clock the schedule takes 100, and off it nothing.
    clock = shown[..., -1] == 1
    assert clock.any() and (played[clock] == 5).all() and (played[~clock] == 0).all()
    # Six games that are not one another, at moments of their own.
    assert len({saw.tobytes() for saw in shown[:, :, :8].reshape(6, -1)}) == 6
    assert len({tuple(np.flatnonzero(gained[game].any(1)).tolist()) + (shown[game, :, -5].tobytes(),) for game in range(6)}) > 1
    # Asked again, the same; with another seed, other games.
    again = asked(task, [day], rule, games=6, rounds=3, moments=5, seed=4, threads=1)
    other = asked(task, [day], rule, games=6, rounds=3, moments=5, seed=5, threads=1)
    assert all((a == b).all() for a, b in zip((shown, gained, played), again)) and (gained != other[1]).any()


def test_what_was_asked_is_what_playing_it_out_by_hand_ends_with(day):
    """One game, one moment: the gain of a choice is the end of a game in
    which that choice is made there and the schedule everywhere else."""
    task, rule = Paced(), Twap()
    shown, gained, played = asked(task, [day], rule, games=1, rounds=1, moments=1, seed=9, threads=1)
    # The same start, found the way `asked` finds it.
    env = Games(task, [day], games=9, seed=9, threads=1)
    _, d, m, at, luck, goals = env.anywhere()[0]
    env.close()
    when = int(np.random.default_rng(9).choice(120, 1, replace=False)[0])

    class Once:
        def __init__(self, choice):
            self.choice, self.step = choice, 0

        def __call__(self, seen, at, features):
            said = rule(seen, at, features)
            if self.step == when:
                assert (features[0] == shown[0, 0]).all()
                said = np.full_like(said, self.choice)
            self.step += 1
            return said

    env = Games(task, [day], games=9, threads=1)
    x, over = env.reset([(t, d, m, at, luck, goals) for t in range(9)]), False
    agents = [Twap()] + [Once(choice) for choice in range(8)]
    env.reset = lambda: None
    while not over:
        x, _, over = env.step(np.concatenate([agent(env.seen[t : t + 1], env.at, x[t : t + 1]) for t, agent in enumerate(agents)]))
    env.close()
    np.testing.assert_array_equal(gained[0, 0], env.ended[1:] - env.ended[0])


def test_a_network_learns_what_each_choice_is_worth_from_what_is_seen():
    dice = np.random.default_rng(0)
    shown = dice.choice([0.0, 1.0], (4000, 1, 2)).astype(np.float32)
    # The first choice is worth $3 where the first feature is lit, the
    # second loses $2 where the second is, and both come with $5 of chance.
    mean = np.stack([3 * shown[..., 0], -2 * shown[..., 1], 0 * shown[..., 0]], -1)
    net = fitted(shown, mean + dice.normal(0, 5, mean.shape), seed=1, hidden=16, epochs=20)
    x = np.array([[1, 0], [0, 1], [1, 1], [0, 0]], np.float32)
    np.testing.assert_allclose(worth([net], x), [[3, 0, 0], [0, -2, 0], [3, -2, 0], [0, 0, 0]], atol=0.5)


def test_the_agent_leaves_its_rule_only_for_a_choice_worth_the_margin():
    # A network that says what it is shown, once the two tanh are undone.
    tanh = lambda dollars: np.arctanh(np.arctanh(np.array(dollars, np.float32) * 0.1))
    first = [{"w": np.eye(3, dtype=np.float32), "b": np.zeros(3, np.float32)}] * 3
    rule = lambda seen, at, features: np.full((len(features), 1), 1)
    x = tanh([[2.5, 0, 0], [1.5, 0, 0], [0, 0, 3.0], [1.0, 3.5, 3.0], [3.0, 1.5, 0], [0, -1, 0.9]])
    np.testing.assert_allclose(worth([first], x), [[2.5, 0, 0], [1.5, 0, 0], [0, 0, 3], [1, 3.5, 3], [3, 1.5, 0], [0, -1, 0.9]], atol=1e-4)
    # More than $2 above the rule's own choice, which is the second: the
    # first by 2.5, not by 1.5; the third by 3; nothing where the rule's own
    # is the best; not by 1.5; and by 1.9 only if the margin is less.
    assert Ahead([first], rule, margin=2.0)(None, None, x)[:, 0].tolist() == [0, 1, 2, 1, 1, 1]
    assert Ahead([first], rule, margin=1.8)(None, None, x)[:, 0].tolist() == [0, 1, 2, 1, 1, 2]
    # Worth exactly the margin more is not more than the margin.
    half = np.arctanh(np.arctanh(np.array([[0.5, 0, 0]], np.float32)))
    exact = float(worth([first], half)[0, 0])
    assert Ahead([first], rule, margin=exact)(None, None, half)[0, 0] == 1 and Ahead([first], rule, margin=exact - 1e-3)(None, None, half)[0, 0] == 0
    # Two networks are their mean: one that says nothing halves the other.
    none = [{"w": np.zeros((3, 3), np.float32), "b": np.zeros(3, np.float32)}] * 3
    assert Ahead([first, none], rule, margin=2.0)(None, None, x)[:, 0].tolist() == [1, 1, 1, 1, 1, 1]
    assert Ahead([first, none], rule, margin=1.2)(None, None, x)[:, 0].tolist() == [0, 1, 2, 1, 1, 1]


def test_what_leaving_was_worth_is_counted_only_where_the_agent_leaves():
    net = [{"w": np.eye(2, dtype=np.float32), "b": np.zeros(2, np.float32)}] * 2 + [{"w": np.eye(2, dtype=np.float32), "b": np.zeros(2, np.float32)}]
    shown = np.arctanh(np.arctanh(np.array([[[0.0, 0.3]], [[0.0, 0.1]], [[0.0, 0.5]], [[0.0, 0.25]]], np.float32)))
    gained = np.array([[[0.0, 4.0]], [[0.0, 100.0]], [[0.0, -1.0]], [[0.0, 7.0]]])
    played = np.zeros((4, 1), np.int64)
    # It says $3, $1, $5 and $2.50: it leaves three times, for 4, -1 and 7.
    mean, error, leaves = found([net], shown, gained, played, margin=2.0)
    assert (round(mean, 6), leaves) == (2.5, 0.75)
    assert error == pytest.approx(np.std([4, 0, -1, 7]) / 2)


def test_what_is_surely_gained_is_below_the_mean_and_below_zero_for_noise():
    dice = np.random.default_rng(0)
    assert surely(np.full(40, 2.0)) == 2.0
    won = 1 + dice.normal(0, 1, 100)
    assert 0.7 < surely(won) < won.mean()
    assert surely(dice.normal(0, 1, 100)) < 0
    # Of the numbers 0 to 99 the mean of a resampling is 49.5 give or take
    # 2.89, and 95 of 100 are above 1.645 of those less.
    assert surely(np.arange(100.0)) == pytest.approx(49.5 - 1.645 * 2.887, abs=0.15)
    # One market that went well is not enough.
    assert surely(np.array([30.0] + [-0.1] * 29)) < 0


def test_an_agent_that_did_not_surely_gain_gives_way_to_its_rule():
    agent, rule = (lambda seen, at, x: "agent"), (lambda seen, at, x: "rule")
    assert Kept(agent, rule, 1.0, 0.01)(0, 0, 0) == "agent"
    assert Kept(agent, rule, 1.0, 0.0)(0, 0, 0) == "rule"
    assert Kept(agent, rule, 3.0, -0.5)(0, 0, 0) == "rule"


def test_gains_are_one_number_a_market_from_the_same_games(day):
    task = Paced()
    scores = play(task, day, [Twap(), Nothing()])
    won = gains(task, [day, day], Twap(), Nothing())
    assert len(won) == 6 and (won[:3] == won[3:]).all()
    # A market's two games are the buying and the selling from one moment.
    np.testing.assert_allclose(won[:3], [(scores[0, m : m + 2] - scores[1, m : m + 2]).mean() for m in (0, 2, 4)])
    assert (gains(task, [day], Twap(), Twap()) == 0).all()
    assert (won != 0).all()


def test_the_judging_plays_six_games_a_market_that_do_not_overlap(day):
    task = Paced()
    assert all(b - a >= task.flags["steps"] * task.flags["step_ms"] for a, b in zip(JUDGED, JUDGED[1:]))
    assert JUDGED[-1] + task.flags["steps"] * task.flags["step_ms"] <= 900_000
    from laicai_gym.client import Server

    with Server([day]) as server:
        starts = games(task, server.days, JUDGED)
        opens = [market["opens"] for market in server.days[0]["markets"]]
    assert len(starts) == 3 * 6 * 2
    # Market by market, moment by moment, the buying and then the selling.
    assert [(s[2], s[3] - opens[s[2]], s[5][0] > 0) for s in starts] == [(m, after, buys) for m in range(3) for after in JUDGED for buys in (True, False)]
    scores = play(task, day, [Twap(), Patient()], JUDGED)
    won = gains(task, [day], Twap(), Patient(), JUDGED)
    np.testing.assert_allclose(won, (scores[0] - scores[1]).reshape(3, 12).mean(1))


def test_a_seed_is_fitted_judged_saved_and_plays_the_same_when_read_back(day, tmp_path):
    task, rule = Paced(), Twap()
    shown, gained, _ = asked(task, [day], rule, games=24, rounds=12, moments=3, seed=1, threads=2)
    kept = fit(task, [day], rule, shown, gained, seed=3, nets=2, hidden=8, epochs=3, margin=0.0)
    assert len(kept.agent.nets) == 2 and kept.kept == (kept.surely > 0)
    # With no margin at all it leaves the schedule, and the judging sees it:
    # six games a market, the agent's score less the rule's.
    assert kept.gain != 0
    won = gains(task, [day], kept.agent, rule, JUDGED)
    assert (kept.gain, kept.surely) == (float(won.mean()), surely(won))
    again = fit(task, [day], rule, shown, gained, seed=3, nets=2, hidden=8, epochs=3, margin=0.0)
    other = fit(task, [day], rule, shown, gained, seed=4, nets=2, hidden=8, epochs=3, margin=0.0)
    assert (again.gain, again.surely) == (kept.gain, kept.surely) and other.gain != kept.gain
    save(tmp_path / "agent.npz", kept)
    back = load(tmp_path / "agent.npz", rule)
    assert (back.gain, back.surely, back.kept, back.agent.margin) == (kept.gain, kept.surely, kept.kept, 0.0)
    first, second, twap = play(task, day, [kept.agent, back.agent, rule])
    assert (first == second).all() and (first != twap).any()
    # A margin nothing reaches: the agent is its rule.
    far = Ahead(kept.agent.nets, rule, margin=1e9)
    assert (play(task, day, [far])[0] == twap).all()


def test_a_seeds_networks_are_fitted_to_resamplings_of_their_own(day, monkeypatch):
    from laicai_gym import teach

    fits = []
    monkeypatch.setattr(teach, "fitted", lambda shown, gained, seed, **_: fits.append((seed, shown[:, 0, 0].tolist())) or "net")
    judged = []
    monkeypatch.setattr(teach, "gains", lambda task, days, agent, than, afters: judged.append((days, afters)) or np.zeros(3))
    shown = np.arange(40, dtype=np.float32).reshape(40, 1, 1)
    for seed in (3, 4):
        teach.fit(Paced(), [day, "another"], Twap(), shown, shown, seed=seed, nets=2)
    # Judged on all the days it was given, six games a market.
    assert judged == [([day, "another"], JUDGED)] * 2
    # Drawn from all the games, the last ones too.
    assert max(max(games) for _, games in fits) > 35
    # No two start alike, and no two are shown the same games: each a
    # resampling, in which some games come twice and some not at all.
    assert len({seed for seed, _ in fits}) == 4
    drawn = [tuple(games) for _, games in fits]
    assert len(set(drawn)) == 4 and all(len(set(games)) < 40 and set(games) <= set(range(40)) for games in drawn)


def test_asking_starts_no_games_but_those_it_asks_about(day, monkeypatch):
    starts = []
    reset = Games.reset
    monkeypatch.setattr(Games, "reset", lambda self, given=None: starts.append(given) or reset(self, given))
    asked(Paced(), [day], Twap(), games=6, rounds=3, moments=2, seed=1, threads=1)
    # Two rounds, each started where it was told to; a game that started
    # itself would also move on the dice that the next round is drawn with.
    assert len(starts) == 2 and all(given and len(given) == 3 * 17 for given in starts)
    # Three games a round, each played 17 times from one start, and no two
    # of the six the same.
    began = [[start[1:] for start in given] for given in starts]
    assert all(len({str(start) for start in given}) == 3 and given[0] == given[16] != given[17] for given in began)
    assert len({str(start) for given in began for start in given}) == 6
