import collections

import numpy as np
import pytest
from conftest import OPENS, write

from laicai_gym.benchmark import SPLITS, games, play
from laicai_gym.data import place
from laicai_gym.envs import Games, make
from laicai_gym.tasks import SHARE, TASKS, Lean, Maker, Nothing, Patient, Twap


def run(env, choose, starts=None):
    """Plays one round of games. Returns features, rewards and the ends."""
    seen, rewards, x, over = [], [], env.reset(starts), False
    while not over:
        seen.append((x, env.seen.copy()))
        x, reward, over = env.step(choose(env, x))
        rewards.append(reward)
    return seen, np.array(rewards), env.ended


def dice(seed):
    rng = np.random.default_rng(seed)
    return lambda env, x: rng.integers(0, env.task.heads, (env.games, len(env.task.heads)))


@pytest.mark.parametrize("task", TASKS)
def test_the_rewards_of_a_game_add_up_to_its_worth(day, task):
    env = Games(task, [day], games=8, seed=3)
    _, rewards, ended = run(env, dice(0))
    env.close()
    assert np.abs(ended).sum() > 1
    np.testing.assert_allclose(rewards.sum(0), ended, atol=1e-9)


def test_a_maker_who_does_nothing_makes_nothing(day):
    assert (play("maker", day, [Nothing()]) == 0).all()


def test_doing_nothing_leaves_an_order_to_be_crossed_at_the_end(day):
    both = play("execution", day, [Nothing()])[0].reshape(-1, 2)
    # Buying gains what selling loses when the price moves, so that a pair
    # pays the spread and the fee and nothing else: about one to six cents a
    # share for the two of them, on 1,000 shares each.
    assert (both.sum(1) < -20).all() and (both.sum(1) > -120).all()


def test_the_same_seed_plays_the_same_games_on_any_number_of_threads(day):
    ends = []
    for seed, threads in ((5, 1), (5, 4), (6, 4)):
        env = Games("maker", [day], games=16, seed=seed, threads=threads)
        ends.append(run(env, dice(1))[1])
        env.close()
    assert (ends[0] == ends[1]).all()
    assert (ends[0] != ends[2]).any()


def test_nothing_that_is_seen_knows_what_comes_later(day, tmp_path):
    when = OPENS + 400_000
    other = write(tmp_path / "other.day", other_after=when)
    starts = [(0, 0, 0, 301_000, 1, [0])]
    found = []
    for file in (day, other):
        env = Games("maker", [file], games=1)
        found.append(run(env, lambda env, x: np.array([[3, 3]]), starts)[0])
        env.close()
    same = [all((a == b).all() for a, b in zip(one, two)) for one, two in zip(*found)]
    assert all(same[:101]) and not all(same[101:])


def test_an_agents_score_does_not_depend_on_who_else_is_scored(day):
    rules = [Nothing(), Twap(), Patient(0), Patient(1)]
    together = play("execution", day, rules)
    assert len({tuple(t) for t in together.tolist()}) == 4
    for rule, score in zip(rules, together):
        assert (play("execution", day, [rule])[0] == score).all()


def test_a_network_is_shown_how_the_price_moved_in_one_step_and_in_ten(day):
    env = Games("maker", [day], games=8, seed=4)
    seen, _, _ = run(env, lambda env, x: np.zeros((8, 2), int))
    middles = np.array([row[:, env.at["middle"]] / 2 for _, row in seen])
    env.close()
    assert np.ptp(middles, 0).min() > 0
    for step, (features, _) in enumerate(seen):
        for column, back, scale in ((11, 1, 20), (12, 10, 50)):
            moved = (middles[step] - middles[max(0, step - back)]) / scale
            np.testing.assert_allclose(features[:, column], moved, atol=1e-6)


def test_training_games_start_anywhere_they_have_room_and_go_both_ways(day):
    env = Games("execution", [day], games=2000, seed=0)
    starts = env.anywhere()
    markets = env.server.days[0]["markets"]
    env.close()
    assert {s[2] for s in starts} == {0, 1, 2} and {s[5][0] for s in starts} == {-100_000, 100_000}
    after = [s[3] - markets[s[2]]["opens"] for s in starts]
    # A game lasts two minutes and a market fifteen; half a minute is left at
    # either end.
    assert 30_000 <= min(after) < 60_000 and 720_000 < max(after) < 750_000


def test_a_choice_that_does_not_exist_is_refused_and_nothing_is_played(day):
    env = Games("execution", [day], games=2)
    env.reset()
    before = env.seen.copy()
    for bad in ([[-1], [0]], [[8], [0]], [[0]], [0, 0], [[0, 0], [0, 0]]):
        with pytest.raises(ValueError):
            env.step(bad)
    assert (env.server.look()[:, 0] == before).all()
    env.close()


def table(task, **columns):
    row = {"position": 0, "goal": 0, "left": 9, "bid_price": 0, "bid_left": 0, "ask_price": 0, "ask_left": 0}
    row |= {"bid0_price": 480, "bid0_size": 700, "bid1_price": 450, "ask0_price": 510, "ask0_size": 700, "ask1_price": 530, **columns}
    return np.array([list(row.values())]), {n: i for i, n in enumerate(row)}


def test_a_makers_choices_only_wait():
    seen, at = table("maker")
    moves = lambda *choice: TASKS["maker"].moves(seen, at, np.array([choice]))[0, 0].tolist()
    assert moves(0, 0)[1] == moves(0, 0)[3] == 0
    assert moves(3, 1) == [0, 100 * SHARE, -2, 100 * SHARE, 0]
    assert moves(4, 0) == [1, 100 * SHARE, -3, 0, 0]


def test_an_execution_agent_trades_only_towards_its_goal():
    def moves(choice, position, goal):
        seen, at = table("execution", position=position, goal=goal)
        return TASKS["execution"].moves(seen, at, np.array([[choice]]))[0, 0].tolist()

    assert moves(0, 0, 1000) == [-2, 0, -2, 0, 0]
    # Half of it done, the rest waits at the best price.
    assert moves(2, 60_000, 100_000) == [0, 40_000, 0, 0, 0]
    assert moves(3, -60_000, -100_000) == [1, 0, 1, 40_000, 0]
    # Three cents across, and one beyond.
    assert moves(5, 0, 100_000) == [4, 100 * SHARE, 4, 0, 1]
    # Never more than is left.
    assert moves(7, -99_000, -100_000) == [4, 0, 4, 1000, 1]
    assert moves(7, 500, 500)[1::2] == [0, 0]


def test_the_way_across_is_measured_from_the_best_of_the_others():
    def better(goal, **columns):
        seen, at = table("execution", goal=goal, **columns)
        return TASKS["execution"].moves(seen, at, np.array([[5]]))[0, 0, 0]

    # Six cents from 450 to 510, two from 510 to 530: the best price is the
    # agent's own order and nobody else's.
    assert better(100_000, bid_price=480, bid_left=700) == 7
    assert better(-100_000, ask_price=510, ask_left=700) == 6
    # Somebody else is there too, or the agent is further back.
    assert better(100_000, bid_price=480, bid_left=600) == 4
    assert better(100_000, bid_price=450, bid_left=700) == 4
    # Nobody else bids at all: the server counts from a cent below the offer.
    assert better(100_000, bid_price=480, bid_left=700, bid1_price=0) == 2
    assert better(-100_000, ask0_price=0, ask0_size=0) == 2


def test_flags_given_to_an_environment_are_those_the_task_is_read_by(day):
    env = Games("maker", [day], games=4, seed=1, steps=7, hold=2_000, depth=8)
    seen, rewards, ended = run(env, lambda env, x: np.full((4, 2), 4))
    assert len(rewards) == 7 and env.lasts == 7_000 and TASKS["maker"].flags["steps"] == 300
    assert seen[0][0][:, 6].tolist() == [1.0] * 4
    held = np.array([row[:, env.at["position"]] for _, row in seen])
    np.testing.assert_allclose(np.array([x[:, 4] for x, _ in seen]), held / 2_000, atol=1e-6)
    # The offers are the offers, however many prices of each side there are.
    x, row = seen[0]
    np.testing.assert_allclose(x[:, 21 + 5], np.abs(row[:, env.at["ask0_price"]] - row[:, env.at["middle"]] / 2) / 100, atol=1e-6)
    env.close()

    env = Games("maker", [day], games=2, steps=5, step_acts=10)
    assert env.server.hello["step_in"] == "acts" and env.server.hello["step"] == 10
    env.close()
    env = Games("maker", [day], games=2, depth=3)
    with pytest.raises(ValueError):
        env.reset()
    env.close()


def test_a_seller_sees_the_mirror_image_of_what_a_buyer_sees():
    sides = ("bid", "ask")
    names = ["left", "closes_in", "middle", "position", "goal", "all_bought", "all_sold", "bought", "sold"]
    names += [f"{s}_{w}" for s in sides for w in ("price", "left", "ahead")]
    names += [f"{s}{n}_{w}" for s in sides for n in range(5) for w in ("price", "size")]
    env_at = {n: i for i, n in enumerate(names)}
    buyer = dict(left=50, closes_in=300_000, middle=2 * 305, position=20_000, goal=100_000, all_bought=700, all_sold=90, bought=500, sold=0)
    buyer |= dict(bid_price=300, bid_left=80_000, bid_ahead=1234, ask_price=0, ask_left=0, ask_ahead=0)
    seller = dict(buyer, middle=2 * 695, position=-20_000, goal=-100_000, all_bought=90, all_sold=700, bought=0, sold=500)
    seller |= dict(ask_price=700, ask_left=80_000, ask_ahead=1234, bid_price=0, bid_left=0, bid_ahead=0)
    for n in range(5):
        bid, ask = (300 - 10 * n, 100 + n), (310 + 10 * n, 900 - n) if n < 4 else (0, 0)
        for side, other, (price, size) in (("bid", "ask", bid), ("ask", "bid", ask)):
            buyer |= {f"{side}{n}_price": price, f"{side}{n}_size": size}
            seller |= {f"{other}{n}_price": 1000 - price if price else 0, f"{other}{n}_size": size}
    seen = np.array([[who[n] for n in names] for who in (buyer, seller)])
    before = seen.copy()
    past = np.array([[300.0, 290.0], [700.0, 710.0]])
    one, two = TASKS["execution"].features(seen, env_at, past)
    np.testing.assert_allclose(one, two, atol=1e-6)
    assert (seen == before).all() and len(one) == TASKS["execution"].width


def test_the_luck_in_a_reward_is_the_price_on_what_was_open(day):
    """An agent that does nothing for a hundred steps has made nothing but
    luck."""
    env = Games("execution", [day], games=4, seed=2)
    env.reset()
    moved = 0
    for _ in range(100):
        _, reward, _ = env.step(np.zeros((4, 1), int))
        np.testing.assert_allclose(reward, env.luck, atol=1e-9)
        moved += np.abs(reward).sum()
    env.close()
    assert moved > 1


def test_the_rules_do_what_they_say():
    seen, at = table("maker", position=150 * SHARE)
    assert Lean(1, 100)(seen, at, None).tolist() == [[0, 2]]
    assert Lean(1, 200)(seen, at, None).tolist() == [[2, 2]]
    seen, at = table("maker", position=-150 * SHARE)
    assert Lean(0, 100)(seen, at, None).tolist() == [[3, 0]]
    choices = lambda rule: [int(rule(*table("execution", left=left), None)[0, 0]) for left in range(120, 0, -1)]
    assert collections.Counter(choices(Twap())) == {5: 10, 0: 110}
    assert choices(Patient(1, 20)) == [3] * 100 + [7] * 20


def test_no_day_is_in_two_splits_and_the_test_days_are_the_last():
    train, tune, test = (SPLITS[s] for s in ("train", "tune", "test"))
    assert len(test) == 20 and "2026-04-10" not in train + tune + test
    assert sorted({*train, *tune, *test}) == train + tune + test


def test_every_agent_starts_at_the_same_moments_and_buys_as_often_as_it_sells(day):
    env = Games("execution", [day], games=1)
    starts = games(env.task, env.server.days)
    env.close()
    assert [s[0] for s in starts] == list(range(6))
    assert [s[5][0] for s in starts] == [100_000, -100_000] * 3
    assert all(a[1:5] == b[1:5] for a, b in zip(starts[::2], starts[1::2]))


def test_a_fill_becomes_a_trade_where_the_size_fell():
    at = np.array([0, 0, 10_000, 11_000, 12_000], np.uint64)
    price = np.array([500, 510, 500, 500, 510], np.uint32)
    size = np.array([900, 800, 600, 500, 100], np.uint32)
    says = np.array([0, 1, 0, 0, 1], np.uint32)

    def found(*trades):
        tally = collections.Counter()
        return place(at, price, size, says, trades, tally), dict(tally)

    # A seller of 300 at 500, seen as the drop from 900 to 600.
    assert found((13_100, 500, 300, False, "a")) == ([(2, 10_000, 500, 300, 4)], {"whole": 300})
    # Two fills of one order made one drop.
    assert found((13_100, 500, 200, False, "a"), (13_100, 500, 100, False, "a"))[1] == {"whole": 300}
    # A buyer took a part of the drop from 800 to 100; the rest was cancelled.
    assert found((15_100, 510, 400, True, "a")) == ([(4, 12_000, 510, 400, 3)], {"part": 400})
    # A drop is one trade's, however many fills would fit it: the second had
    # none, and the size is put back after it.
    rows, tally = found((13_100, 500, 300, False, "a"), (13_200, 500, 300, False, "b"))
    assert tally == {"whole": 300, "unseen": 300} and len(rows) == 3
    # A buyer does not take from the bids, so the feed did not show this one:
    # the size is put back after it.
    rows, tally = found((13_100, 500, 300, True, "a"))
    assert tally == {"unseen": 300} and [r[2:] for r in rows] == [(500, 300, 3), (500, 900, 0)]


def test_the_gymnasium_environment_plays_the_same_game(day):
    pytest.importorskip("gymnasium")
    from gymnasium.utils.env_checker import check_env

    env = make("execution", [day], seed=1)
    check_env(env, skip_render_check=True)
    start = (0, 0, 1, 301_000, 1, [100_000])
    x, book = env.reset(options={"start": start})
    assert book["goal"] == 100_000
    total, over, steps = 0.0, False, 0
    while not over:
        x, reward, over, cut, book = env.step([3])
        total, steps = total + reward, steps + 1
        assert not cut
    env.close()
    many = Games("execution", [day], games=1)
    ended = run(many, lambda env, x: np.array([[3]]), [start])[2]
    many.close()
    assert steps == 120 and total == pytest.approx(ended[0]) and total != 0


def test_a_seat_that_could_not_trade_is_refused(day):
    with pytest.raises(ValueError, match="could not trade"):
        Games("execution", [day], games=2, others=[("maker", None, 1)])


def test_another_seat_plays_in_the_same_book_and_only_where_it_is_told_to(day):
    """The maker quotes at the best prices; opposite is one who always buys 100."""

    class Buys(Maker):
        heads = (1,)

        def moves(self, seen, at, choices):
            out = np.zeros((len(choices), 1, 5), np.int64)
            out[:, 0, 0], out[:, 0, 1], out[:, 0, 4] = 5, 100 * SHARE, 1
            return out

    asked = []

    def buyer(seen, at, features):
        asked.append(seen[:, at["position"]].copy())
        return np.zeros((len(seen), 1), np.int64)

    env = Games("maker", [day], games=8, seed=1, threads=1, others=[(Buys(), buyer, 0.5)])
    alone = Games("maker", [day], games=8, seed=1, threads=1)
    shown, plain = env.reset(), alone.reset()
    assert (shown == plain).all()
    for _ in range(20):
        env.step(np.full((8, 2), 4))
        alone.step(np.full((8, 2), 4))
    sold, usual = env.seen[:, env.at["position"]], alone.seen[:, env.at["position"]]
    assert (asked[-1][:4] > 0).all() and (asked[-1][4:] == 0).all()
    assert (sold[4:] == usual[4:]).all(), "where nobody sits opposite, the game is the same"
    assert (sold[:4] < usual[:4]).any(), "what the other bought, the maker sold"
    env.close(), alone.close()
