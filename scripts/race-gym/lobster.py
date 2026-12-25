#!/usr/bin/env python3
"""Writes the first markets of a gym day the way LOBSTER writes a stock's
day, which is what JaxMARL-HFT reads: one pair of files a market.

    lobster.py 2026-03-07.day DIRECTORY [markets] [levels]

LOBSTER knows no order that takes: a take becomes an execution of what
waited, at each price it reached. An order that was traded away says
nothing when it goes, so that there are a few messages fewer than acts.
JaxMARL-HFT puts executions of one moment together as one order's. The
recording knows milliseconds and has several acts in one, so that each act
is given its own microsecond.
"""

import bisect
import pathlib
import struct
import sys

import numpy as np

OPENS = 34_200  # LOBSTER's clock starts at half past nine.
WIDER = 10  # It counts prices in ten-thousandths of a dollar, laicai in thousandths.


def read(path, markets):
    raw = pathlib.Path(path).read_bytes()
    assert raw[:16] == b"laicai gym day 1"
    count = struct.unpack_from("<3I", raw, 16)[2]
    table = [struct.unpack_from("<6Q", raw, 28 + 48 * m) for m in range(count)]
    at = 28 + 48 * count
    for name, _, opens, _, _, acts in table[:markets]:
        yield name, opens, np.frombuffer(raw, "<u4", 4 * acts, at).reshape(-1, 4)
        at += 16 * acts


def messages(acts, levels):
    """Yields (milliseconds, act, type, order, size, price, direction, book)."""
    # Bids are kept by their price below nothing, so that both sides have
    # their best price first.
    prices, books, orders = ([], []), ({}, {}), {}
    book = np.zeros((levels, 4), np.int64)

    def show():
        for side in (0, 1):
            shown = prices[side][:levels]
            for i in range(levels):
                empty = (9_999_999_999, 0) if side else (-9_999_999_999, 0)
                at = (abs(shown[i]) * WIDER, sum(q for q in books[side][shown[i]].values())) if i < len(shown) else empty
                book[i, 0 if side else 2], book[i, 1 if side else 3] = at
        return book.reshape(-1).tolist()

    def less(side, key, slot, size):
        level = books[side][key]
        level[slot] -= size
        if not level[slot]:
            del level[slot], orders[slot]
        if not level:
            del books[side][key]
            prices[side].remove(key)

    for number, (at, head, price, size) in enumerate(acts.tolist()):
        kind, slot = head >> 29, head & (1 << 29) - 1
        if kind < 2:
            key = price if kind else -price
            if key not in books[kind]:
                bisect.insort(prices[kind], key)
                books[kind][key] = {}
            books[kind][key][slot] = size
            orders[slot] = (kind, key)
            yield at, number, 1, slot, size, price, 1 - 2 * kind, show()
        elif kind == 4:
            if slot in orders:
                side, key = orders[slot]
                left = books[side][key][slot]
                less(side, key, slot, left)
                yield at, number, 3, slot, left, abs(key), 1 - 2 * side, show()
        else:
            hits = 3 - kind  # A buyer meets the offers.
            worst = price if hits else -price
            while size and prices[hits] and prices[hits][0] <= worst:
                key = prices[hits][0]
                first, done = next(iter(books[hits][key])), 0
                while size and key in books[hits]:
                    slot, waits = next(iter(books[hits][key].items()))
                    now = min(size, waits)
                    less(hits, key, slot, now)
                    size, done = size - now, done + now
                yield at, number, 4, first, done, abs(key), 1 - 2 * hits, show()


def main():
    day, to = sys.argv[1], pathlib.Path(sys.argv[2])
    markets, levels = (int(a) for a in (sys.argv[3:] + ["8", "10"][len(sys.argv) - 3 :]))
    to.mkdir(parents=True, exist_ok=True)
    for number, (name, opens, acts) in enumerate(read(day, markets)):
        # Every market starts at the moment it opens, with what waited then.
        rows, last, first = 0, None, 0
        with open(to / f"{number:02}_{name}_message_{levels}.csv", "w") as m, open(to / f"{number:02}_{name}_orderbook_{levels}.csv", "w") as b:
            for at, act, kind, slot, size, price, direction, book in messages(acts, levels):
                if at < opens:
                    continue
                late = at - opens
                if late != last:
                    last, first = late, act
                m.write(f"{OPENS + late // 1000}.{late % 1000:03}{act - first:03}000,{kind},{slot + 1},{size},{price * WIDER},{direction}\n")
                b.write(",".join(map(str, book)) + "\n")
                rows += 1
        print(f"market {name}: {len(acts)} acts, {rows} messages since it opened", flush=True)


if __name__ == "__main__":
    main()
