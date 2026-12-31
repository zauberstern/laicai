"""A day of a futures exchange's market-by-order record -> rows for `replay`.

    python3 cme.py es-mbo-2026-11-09.parquet es.rows
    cargo run --release --bin replay -- es.rows es-1.ops 5000000 [rows to pass over]

The records are samples ticksstart gives away on Hugging Face ("free for
research and learning", not to be sold or uploaded again): every order
event of one trading day on CME Globex, for E-mini S&P 500 (`ES`), micro
Nasdaq (`MNQ`), gold (`GC`) and micro gold (`MGC`) futures, every contract
month and calendar spread of each. `docs/BENCHMARKS.md` names the
revisions. Nothing of them is kept in this repository.

- Reading starts at the full snapshot of 19:00 New York on Sunday, whose
  orders come in as limit orders.
- An order added is a limit order that waits with what is left.
- A trade print names the order that took. Its prints that follow one
  another are one order that takes and leaves, for their sum, at the worst
  of their prices. Prints without a side (the opening, and trades implied
  through spreads) are left out; the orders they filled are cancelled when
  the exchange takes them off.
- A cancellation is a cancellation.
- An order changed is cancelled and placed again, unless the change only
  says what a fill had left. On CME an order made smaller keeps its place in
  the queue, and here it loses it; how many there are is printed.

The record names nobody, so the traders are invented: a thousand who wait
and a hundred who take. Prices are in hundredths, and a spread's, which can
be under zero, are moved up by one amount for the whole day.
"""
import argparse

import numpy as np
import pyarrow as pa
import pyarrow.parquet as pq

ROW = np.dtype([("kind", "u1"), ("buy", "u1"), ("tif", "u1"), ("inst", "u1"), ("price", "<u4"), ("size", "<u8"), ("oid", "<u8"), ("user", "<u4"), ("inst_high", "<u4")])  # fmt: skip
CENT = 10_000_000


def makers(oid):
    return (1 + ((oid * np.uint64(0x9E3779B97F4A7C15)) >> np.uint64(40)) % np.uint64(1000)).astype(np.uint32)


def main():
    p = argparse.ArgumentParser()
    p.add_argument("record")
    p.add_argument("out")
    a = p.parse_args()
    # One column at a time and as small as it goes: micro Nasdaq's day has to fit 16 GB.
    pa.set_memory_pool(pa.system_memory_pool())
    read = lambda name: pq.read_table(a.record, columns=[name])[name]  # noqa: E731
    names = {b: i for i, b in enumerate("ACFMNRT")}

    def letters(column):
        d = read(column).cast(pa.string()).combine_chunks().dictionary_encode()
        return d.indices.to_numpy(zero_copy_only=False).astype(np.uint8), d.dictionary.to_pylist()

    codes, said = letters("action")
    action = np.array([names[s] for s in said], np.uint8)[codes]
    codes, said = letters("side")
    buy, sided = np.array([s == "B" for s in said])[codes], np.array([s != "N" for s in said])[codes]
    del codes
    # The second time every contract's book is cleared, a full snapshot follows.
    cleared = np.flatnonzero(action == names["R"])
    contracts = len(np.unique(read("instrument_id").to_numpy()[cleared]))
    keep = np.isin(action, [names[c] for c in "ACFMT"])
    keep[: cleared[contracts]] = False
    keep &= (action != names["T"]) | sided
    action, buy = action[keep], buy[keep]
    column = lambda name: read(name).to_numpy()[keep]  # noqa: E731
    inst_id, price, size, oid = column("instrument_id"), column("price"), column("size").astype(np.int32), column("order_id")
    del keep, sided
    assert (price % CENT == 0).all(), "a price finer than a hundredth"
    price = price // CENT
    inst = np.searchsorted(np.unique(inst_id), inst_id).astype(np.int32)
    lowest = np.full(inst.max() + 1, 1, np.int64)
    np.minimum.at(lowest, inst, price)
    price = (price + (1 - lowest)[inst]).astype(np.int32)
    del inst_id

    A, C, F, M, T = (names[c] for c in "ACFMT")
    # What each change of an order says that its fills had not said already.
    mine = np.flatnonzero(np.isin(action, [A, F, M]))
    mine = mine[np.argsort(oid[mine], kind="stable")]
    act, o, pr, sz = action[mine], oid[mine], price[mine], size[mine]
    filled = np.cumsum(np.where(act == F, sz, 0))
    sets = np.flatnonzero(act != F)
    before = np.r_[-1, np.arange(len(sets) - 1)]
    same = (before >= 0) & (o[sets] == o[sets[before]]) & (pr[sets] == pr[sets[before]])
    left = sz[sets[before]] - (filled[sets] - filled[sets[before]])
    changes = act[sets] == M
    nothing_new = changes & same & (sz[sets] == left)
    smaller = int((changes & same & (sz[sets] < left)).sum())
    silent = np.zeros(len(action), bool)
    silent[mine[sets[nothing_new]]] = True
    del mine, act, o, pr, sz, filled, sets, before, same, left, changes

    # A taker's prints that follow one another are one order.
    prints = np.flatnonzero(action == T)
    new = np.r_[True, (oid[prints][1:] != oid[prints][:-1]) | (inst[prints][1:] != inst[prints][:-1])]
    first = np.flatnonzero(new)
    asked = np.add.reduceat(size[prints], first)
    high, low = np.maximum.reduceat(price[prints], first), np.minimum.reduceat(price[prints], first)
    at = prints[first]
    size[at] = asked
    price[at] = np.where(buy[at], high, low)
    silent[prints[~new]] = True
    silent |= action == F

    live = np.flatnonzero(~silent)
    times = np.where(action[live] == M, 2, 1)
    source = np.repeat(live, times)
    again = np.r_[False, source[1:] == source[:-1]]  # the second row of a change
    act = action[source]
    rows = np.zeros(len(source), ROW)
    rows["kind"] = (act == C) | ((act == M) & ~again)
    rows["buy"], rows["oid"] = buy[source], oid[source]
    rows["tif"] = np.where(act == T, 2, 1)
    rows["inst"], rows["inst_high"] = inst[source] & 255, inst[source] >> 8
    rows["price"], rows["size"] = price[source], size[source]
    takers = (1001 + oid[source] % 100).astype(np.uint32)
    rows["user"] = np.where(act == T, takers, makers(oid[source].astype(np.uint64)))
    # A taker's number is its own: what is left of it is added under the same one.
    rows["oid"] = np.where(act == T, rows["oid"] | np.uint64(1 << 63), rows["oid"])
    rows.tofile(a.out)
    count = lambda c: int((action == c).sum())  # noqa: E731
    print(f"{len(rows)} rows, {len(lowest)} contracts; added {count(A)}, cancelled {count(C)}, taking {len(first)}, "
          f"changed {count(M)}, of them {int(nothing_new.sum())} only what a fill left and {smaller} only made smaller")


if __name__ == "__main__":
    main()
