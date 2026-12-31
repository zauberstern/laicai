import itertools

import numpy as np
import pytest

from laicai_gym.gate import LEVEL, WAYS, chances


def test_one_agents_chance_is_counted_by_hand():
    # Of the eight ways to turn three days, only leaving them as they are
    # looks as good, or better.
    assert chances([3.0, 2.0, 4.0]) == [1 / 8]
    # And with one of five days lost by a little: as good are the day being
    # won too, and itself.
    gains = np.array([3.0, 2.0, 4.0, 3.0, -0.1])
    looks = lambda x: x.mean() / (x.std(ddof=1) / 5**0.5)
    by_hand = np.mean([looks(gains * way) >= looks(gains) - 1e-9 for way in itertools.product((1, -1), repeat=5)])
    assert by_hand == 2 / 32 and chances(gains) == [by_hand]


def test_with_four_days_nobody_passes_and_with_five_somebody_can():
    assert chances(np.full(4, 9.0) + np.arange(4))[0] == 1 / 16 > LEVEL
    assert chances(np.full(5, 9.0) + np.arange(5))[0] == 1 / 32 < LEVEL


def test_an_agent_that_is_its_rule_gains_nothing_and_does_not_pass():
    assert chances(np.zeros((1, 12))) == [1.0]
    said = chances(np.stack([np.zeros(12), 5 + np.random.default_rng(0).normal(0, 1, 12)]))
    assert said[0] > 0.9 and said[1] < 0.001
    # The same loss every day, and the same gain.
    assert chances(np.full(12, -2.0)) == [1.0] and chances(np.full(12, 2.0)) == [1 / 4096]


def test_everybody_who_had_a_try_counts():
    dice = np.random.default_rng(3)
    # Two and a half standard errors above nothing.
    good = dice.normal(0, 1, 12)
    good = (good - good.mean()) / good.std(ddof=1) + 2.5 / 12**0.5
    alone = chances(good)[0]
    among = chances(np.stack([good, *dice.normal(0, 1, (19, 12))]))[0]
    assert alone < LEVEL < among
    # Twenty that are one and the same had one try between them.
    assert chances(np.stack([good] * 20))[0] == alone


@pytest.mark.parametrize("days", [5, 12, 20])
def test_families_without_an_edge_rarely_get_anybody_through_and_a_planted_edge_does(days):
    dice = np.random.default_rng(days)
    fooled = found = 0
    for _ in range(200):
        # Ten agents that share much of what a day brings, as agents fitted
        # to the same games do.
        gains = 0.8 * dice.normal(0, 3, (1, days)) + 0.6 * dice.normal(0, 3, (10, days))
        fooled += (chances(gains) <= LEVEL).any()
        gains[4] += 12
        found += chances(gains)[4] <= LEVEL
    assert fooled <= 20
    assert found >= 160 or days == 5


def test_beyond_what_can_be_tried_ways_are_drawn_and_the_same_ones_again():
    gains = np.random.default_rng(1).normal(0.6, 1, (3, 30))
    said = chances(gains)
    assert (said == chances(gains)).all() and said.min() < 0.05
    # Not one of the ways drawn may be as good, but the days as they were are.
    assert chances(np.full(40, 1.0))[0] == 1 / WAYS


def test_what_is_no_number_is_refused():
    for bad in ([1.0], [[1.0, float("nan")]], [[1.0], [2.0]], [[[1.0, 2.0]]]):
        with pytest.raises(ValueError):
            chances(bad)


def test_an_agent_whose_days_swing_widely_does_not_hide_a_steady_one():
    dice = np.random.default_rng(5)
    steady, loud = 1 + dice.normal(0, 0.5, 12), dice.normal(0, 50, 12)
    assert chances(np.stack([steady, loud]))[0] < 0.01
