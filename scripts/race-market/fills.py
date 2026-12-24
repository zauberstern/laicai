"""One day of Polymarket-v1 fills -> the race's file of asks.

    python3 fills.py daily_aligned/2026_03_09.parquet day.ops

The dataset (TimeSeventeen/Polymarket-v1, CC BY-NC 4.0, arXiv 2606.04217)
is the chain's record of every fill: who made, who took, which token,
at what price, for how much. It has no orders, so they are rebuilt, and
this is all that is assumed. Rows that follow one another with the same
taker, token, direction and block are one order of the taker's. Each
maker in it had an order waiting for exactly what was filled, at the
price it was filled at; those are placed first, and then the taker's one
order, for the sum and at the worst of the prices, takes them all. So
every engine must report one trade for every row of the day.

Prices are rounded to a thousandth of a dollar and sizes to a hundredth
of a share. A row with one wallet on both sides is left out. A wallet becomes a number and its address is not written.
"""
import sys

import numpy as np
import pyarrow.parquet as pq

src, out = sys.argv[1:3]
t = pq.read_table(src, columns=["asset_id", "block_timestamp", "price", "maker", "taker", "taker_direction", "usdc_amount"])
asset = t["asset_id"].combine_chunks().dictionary_encode()
inst = asset.indices.to_numpy()
wallets = np.unique(np.concatenate([t["maker"].to_numpy(zero_copy_only=False), t["taker"].to_numpy(zero_copy_only=False)]).astype(str))
maker = np.searchsorted(wallets, t["maker"].to_numpy(zero_copy_only=False).astype(str)) + 1
taker = np.searchsorted(wallets, t["taker"].to_numpy(zero_copy_only=False).astype(str)) + 1
sells = t["taker_direction"].to_numpy(zero_copy_only=False).astype(str) == "SELL"
price = t["price"].to_numpy()
block = t["block_timestamp"].to_numpy()
mills = np.clip(np.rint(price * 1000), 1, 999).astype(np.int64)
size = np.maximum(1, np.rint(t["usdc_amount"].to_numpy() / price * 100)).astype(np.int64)
# A few early rows have one wallet on both sides. No market lets a trader
# meet their own order, so those are left out and counted.
own = maker == taker
if own.any():
    keep = ~own
    inst, maker, taker, sells, block, mills, size = (a[keep] for a in (inst, maker, taker, sells, block, mills, size))
n = len(mills)
assert len(asset.dictionary) < 2**16 and len(wallets) < 2**32 and n > 0

first = np.ones(n, bool)
first[1:] = (taker[1:] != taker[:-1]) | (inst[1:] != inst[:-1]) | (sells[1:] != sells[:-1]) | (block[1:] != block[:-1])
group = np.cumsum(first) - 1
groups = group[-1] + 1
starts = np.flatnonzero(first)
total = np.add.reduceat(size, starts)
# The worst price the taker met: the lowest it sold at, the highest it bought at.
worst = np.where(sells[starts], np.minimum.reduceat(mills, starts), np.maximum.reduceat(mills, starts))

op = np.dtype([("kind", "u1"), ("buy", "u1"), ("inst", "<u2"), ("price", "<u4"), ("size", "<u8"), ("id", "<u8"), ("trader", "<u4"), ("pad", "<u4")])
ops = np.zeros(n + groups, op)
# A maker's order goes where its row is, pushed along by the takers before it;
# a taker's goes after the last maker of its group.
at_maker = np.arange(n) + group
at_taker = np.append(starts[1:], n) + np.arange(groups)
m, k = ops[at_maker], ops[at_taker]
m["kind"], m["buy"], m["inst"], m["price"], m["size"], m["trader"] = 0, sells, inst, mills, size, maker
k["kind"], k["buy"], k["inst"], k["price"], k["size"], k["trader"] = 1, ~sells[starts], inst[starts], worst, total, taker[starts]
ops[at_maker], ops[at_taker] = m, k
ops["id"] = np.arange(1, len(ops) + 1)
ops.tofile(out)
print(f"{n} fills, {int(own.sum())} left out, {groups} taking orders, {len(ops)} asks, {len(asset.dictionary)} tokens, {len(wallets)} wallets, {int(size.sum())} hundredths traded")
