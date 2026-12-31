"""A made-up day for the tests: three markets of a quarter of an hour, in
which a price wanders, sizes change and somebody trades every second."""

import random
import subprocess

import numpy as np
import pytest

from laicai_gym.client import command
from laicai_gym.data import ROW

OPENS, LASTS = 1_000_000, 900_000


def write(path, seed=1, markets=3, other_after=None, date=0):
    """Writes a day. With `other_after`, what happens from that moment on is
    different, and everything before it the same. `date` counts days from
    the first of 1970."""
    rows, table = [], []
    for market in range(markets):
        opens = OPENS + 86_400_000 * date + market * LASTS
        table.append((70 + market, opens, opens + LASTS))
        dice, late = random.Random(seed * 100 + market), random.Random(-1 - market)
        bid = 500
        for level in range(6):
            rows.append((opens - 1000, market, bid - 10 * level, 50_000 + 10_000 * level, 0))
            rows.append((opens - 1000, market, bid + 10 + 10 * level, 50_000 + 10_000 * level, 1))
        for second in range(LASTS // 1000 - 1):
            at = opens + 1000 * second + 500
            if other_after is not None and at >= other_after:
                dice = late
            if dice.random() < 0.1 and 200 < bid < 800:
                # The best price on one side goes, and the other side follows.
                up = dice.random() < 0.5
                gone, new = (bid + 10, bid + 10) if up else (bid, bid)
                rows.append((at, market, gone, 0, 1 if up else 0))
                rows.append((at + 1, market, new, 40_000 + dice.randrange(40_000), 0 if up else 1))
                bid += 10 if up else -10
                far = bid + 60 if up else bid - 50
                rows.append((at + 1, market, far, 90_000, 1 if up else 0))
                continue
            side = dice.randrange(2)
            price, traded = bid + 10 * side, 100 * dice.randrange(1, 20)
            rows.append((at, market, price, traded, 4 - side))
            rows.append((at, market, price, 40_000 + dice.randrange(40_000), side))
    rows = np.array([(at, m, p, s, w) for at, m, p, s, w in rows], ROW)
    raw = path.with_suffix(".rows")
    raw.write_bytes(b"laicai gym rows1" + np.uint32(markets).tobytes() + np.array(table, "<u8").tobytes() + rows.tobytes())
    subprocess.run([command(), "gym", "build", "--rows", raw, "--out", path], check=True, stdout=subprocess.DEVNULL)
    return path


@pytest.fixture(scope="session")
def day(tmp_path_factory):
    return write(tmp_path_factory.mktemp("days") / "made.day")
