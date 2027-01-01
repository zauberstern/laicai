"""A day of Kalshi's order books, level by level -> rows for `flow`.

    python3 kalshi_book.py book_l2-KXBTC15M-2026-10-25.parquet day.rows
    cargo run --release --bin flow -- day.rows day.ops

The record is Kalshi Eye's sample on Hugging Face,
`KalshiEye/kalshi-order-book-sample` (CC BY-NC 4.0): every change at every
price of seven series on 25 October 2026. A row that is part of a snapshot
says what waits at a price and any other what was added or taken away, so
they are summed here. A bid for NO at 40 cents is an offer of YES at 60, and
is written as that. `flow` then makes orders of the changes and guesses which
were trades, as it does for Polymarket's: every fall at the best price is one.
"""

import argparse

import numpy as np
import pyarrow as pa
import pyarrow.compute as pc
import pyarrow.parquet as pq

ROW = np.dtype([("inst", "<u4"), ("price", "<u2"), ("hint", "u1"), ("pad", "u1"), ("size", "<u8")])


def main():
    p = argparse.ArgumentParser()
    p.add_argument("record")
    p.add_argument("out")
    a = p.parse_args()
    t = pq.read_table(a.record, columns=["ts_recv", "ticker", "seq", "is_snapshot", "side", "price", "size"])
    t = t.filter(pc.is_valid(t["price"]))
    t = t.take(pc.sort_indices(t, sort_keys=[("ts_recv", "ascending"), ("seq", "ascending")]))
    inst = t["ticker"].cast(pa.string()).combine_chunks().dictionary_encode().indices.to_numpy()
    yes = pc.equal(t["side"], "yes").to_numpy(zero_copy_only=False)
    mills = np.rint(t["price"].to_numpy() * 1000).astype(np.int64)
    whole = t["is_snapshot"].to_numpy(zero_copy_only=False)
    size = np.rint(t["size"].to_numpy() * 100).astype(np.int64)
    keep = (mills >= 1) & (mills <= 999)
    inst, yes, mills, whole, size = (x[keep] for x in (inst, yes, mills, whole, size))
    # One level at a time, in the order things happened there. What waits is
    # the sum since the level was last said whole.
    level = inst.astype(np.int64) * 2048 + yes * 1024 + mills
    order = np.argsort(level, kind="stable")
    level, sums = level[order], np.cumsum(size[order])
    begins = whole[order].copy()
    begins[0] = True
    begins[1:] |= level[1:] != level[:-1]
    at = np.flatnonzero(begins)
    before = np.zeros(len(at), np.int64)
    before[1:] = sums[at[1:] - 1]
    waits = np.empty(len(size), np.int64)
    waits[order] = sums - np.repeat(before, np.diff(np.append(at, len(size))))
    print("rows", len(size), "markets", int(inst.max()) + 1, "below nothing", int((waits < 0).sum()))
    rows = np.zeros(len(size), ROW)
    rows["inst"], rows["price"] = inst, np.where(yes, mills, 1000 - mills)
    rows["hint"], rows["size"] = ~yes, np.maximum(waits, 0)
    rows.tofile(a.out)


if __name__ == "__main__":
    main()
