"""The slow market as a task, on a made-up market: a still book, and a
price from outside that jumps once."""

import json
import subprocess

import numpy as np
import pytest

from laicai_gym.client import command
from laicai_gym.data import ROW
from laicai_gym.lag import BUY, CHANGED, NOTHING, SELL, STEP, STEPS, Moves, Rule, Still, play, summary

OPENS, JUMPS = 1_000_000, 1_100_000


def write(directory, name, t, leaves=None, later=0):
    """A market of five minutes: 5,000 shares bid at 50 cents and offered at
    52, and 53 behind. Outside, 90,000.00 until `JUMPS` and 90,090.00 from
    then. With `leaves`, the offer at 52 goes at that moment. The one game
    is the move, heard at `t`. `later` puts all of it that much later."""
    rows = [(OPENS - 500, 0, 9_000_000, 0, 5), (OPENS - 400, 0, 500, 500_000, 0), (OPENS - 400, 0, 520, 500_000, 1), (OPENS - 400, 0, 530, 500_000, 1)]
    rows += [(JUMPS, 0, 9_009_000, 0, 5)]
    if leaves:
        rows.append((leaves, 0, 520, 0, 1))
    rows = sorted((at + later, *rest) for at, *rest in rows)
    path = directory / f"{name}.day"
    raw = path.with_suffix(".rows")
    raw.write_bytes(b"laicai gym rows1" + np.uint32(1).tobytes() + np.array([(7, OPENS + later, OPENS + later + 300_000)], "<u8").tobytes() + np.array(rows, ROW).tobytes())
    subprocess.run([command(), "gym", "build", "--rows", raw, "--out", path], check=True, stdout=subprocess.DEVNULL)
    (directory / f"{name}.games.json").write_text(json.dumps([{"market": 0, "round": 7, "t": t + later, "kind": "real"}]))
    return path


def positions(env, choices):
    """Plays one choice a step and says what was held after each."""
    env.reset(env.deal([0]))
    held = []
    for choice in choices:
        env.send(np.array([[choice]]))
        env._show(env.server._seen(1))
        held.append(int(env.seen[0, env.at["position"]]))
    return held


def test_a_choice_reaches_the_book_as_many_steps_later_as_the_venue_holds_it(tmp_path):
    for later, delay in ((0, 4), (CHANGED, 3)):
        env = Moves([write(tmp_path, f"d{delay}", JUMPS, later=later)], games=1)
        assert env.pool[0][3] == delay
        held = positions(env, [BUY] + [NOTHING] * 6)
        assert held == [0] * delay + [2000] * (7 - delay)
        env.close()


def test_a_taking_order_whose_price_is_gone_is_not_sent(tmp_path):
    # The offer the agent saw goes 100 ms after it chose; its order would arrive after 160.
    env = Moves([write(tmp_path, "gone", JUMPS, leaves=JUMPS + 100)], games=1)
    held = positions(env, [BUY] + [NOTHING] * 8)
    assert held == [0] * 9
    assert int(env.seen[0, env.at["bid_left"]]) == 0 and int(env.seen[0, env.at["refused"]]) == 0
    # One that still finds it trades at the price seen, and no further.
    held = positions(env, [NOTHING, SELL] + [NOTHING] * 6)
    assert held[-1] == -2000 and int(env.seen[0, env.at["cash"]]) == 2000 * 500 - 35_000
    env.close()


def test_the_rule_takes_the_side_the_outside_price_moved_to_once(tmp_path):
    file = write(tmp_path, "rule", JUMPS)
    kinds, made, shares = play(file, [Rule(), Still()], tables=2)
    assert kinds == ["real"] and shares.tolist() == [[20.0], [0.0]]
    # Bought 20 at 52 cents, sold at 50 at the end, and the fee on both.
    fee = lambda cents: -(-2000 * cents * 10 * 70_000 * (1000 - cents * 10) // (1_000_000 * 1000))
    assert made[0, 0] == pytest.approx((2000 * (500 - 520) - fee(52) - fee(50)) / 100_000)
    assert made[1, 0] == 0
    assert summary(kinds, made[0], shares[0])["cents"] == pytest.approx(100 * made[0, 0] / 20, abs=1e-3)


def test_what_is_seen_of_the_outside_price_is_what_had_been_heard(tmp_path):
    env = Moves([write(tmp_path, "seen", JUMPS)], games=1)
    features = env.reset(env.deal([0]))
    # A step before the jump nothing has moved; the step after, ten hundredths of a percent, in fives.
    assert features[0, -4:].tolist() == pytest.approx([0, 0, 0, 1])
    features, _, _ = env.step(np.array([[NOTHING]]))
    assert int(env.seen[0, env.at["heard"]]) == 9_009_000 and int(env.seen[0, env.at["heard_second"]]) == 9_000_000
    assert features[0, -4:].tolist() == pytest.approx([2, 2, 0.5, 1], abs=1e-3)
    for _ in range(1000 // STEP + 1):
        features, _, _ = env.step(np.array([[NOTHING]]))
    # A second on, the move is no longer of the last second, and still of the game.
    assert features[0, -4:].tolist() == pytest.approx([0, 2, 0.5, 1], abs=1e-3)
    assert STEPS * STEP == 30_000
    env.close()
