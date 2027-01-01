"""One day of an exchange's record of fills -> the race's file of asks.

    python3 fills.py DAY.parquet day.ops [--most 10000000]

A record of fills says who made, who took, in what, at what price and
for how much. It has no orders, so they are rebuilt, and this is all
that is assumed. Rows that follow one another and are one order of the
taker's are one group. Each maker in it had an order waiting for exactly
what was filled, at the price it was filled at; those are placed first,
and then the taker's one order, for the sum and at the worst of the
prices, takes them all. So every engine must report one trade for every
row that is kept.

Three records name both sides, and are told apart by their columns:

- TimeSeventeen/Polymarket-v1 and -v2 (CC BY-NC 4.0), the layers
  `daily_aligned` and `daily_aligned_multi`. A taker's order is the rows
  that follow one another with one taker, token, direction and block.
- ieshuaganocry/polymarket-onchain-trades (CC BY 4.0). The taker's rows
  of `event_type = trade` are the fills, in the order of the chain; a
  taker's order is the rows of one transaction with one taker, token and
  direction.
- Hydromancer/hyperliquid-reservoir (CC BY 4.0), `fills_perp` and
  `fills_spot`. A trade is two rows under one `trade_id`, the taker's
  with `crossed` set. Whatever is not such a pair is left out:
  settlements, the liquidator vault taking a position over, and
  auto-deleveraging are not orders meeting in a book. A taker's order is
  the rows with its `order_id`.

A fourth names nobody: TrevorJS/kalshi-trades (CC BY 4.0), every trade
on Kalshi with its market, price in cents, count and the side the taker
took. With --day it is read the same way, with invented traders: a
thousand who wait and a hundred who take. Trades of one market, side and
instant are one order of a taker's.

On Polymarket prices are thousandths of a dollar and sizes hundredths of
a share. On Hyperliquid a market's prices are whole numbers under a
million (the venue quotes five figures) and a size is the fill's value in
millionths of a dollar over that price, so that no engine's 64-bit sums
come near their end on the busiest day. A taker's order that met more
than a thousand others is sent as two or more, since laicai's market
stops an order at a thousand. A row with one wallet on both
sides is left out. A wallet becomes a number and its address is not
written. --most keeps the first asks of the day, cut between two orders.
"""
import argparse
import datetime

import numpy as np
import pyarrow as pa
import pyarrow.compute as pc
import pyarrow.parquet as pq

MOST_MET = 1000
OP = np.dtype([("kind", "u1"), ("buy", "u1"), ("inst", "<u2"), ("price", "<u4"), ("size", "<u8"), ("id", "<u8"), ("trader", "<u4"), ("pad", "<u4")])


def codes(*columns, sort=False):
    """Each distinct value of the columns together as a number from 0: in
    the order they first come, or with `sort` in the order of the values."""
    whole = pa.chunked_array([c.combine_chunks() if isinstance(c, pa.ChunkedArray) else c for c in columns])
    coded = pc.dictionary_encode(whole).combine_chunks()
    index = coded.indices.to_numpy(zero_copy_only=False)
    if sort:
        rank = np.empty(len(coded.dictionary), np.int64)
        rank[pc.sort_indices(coded.dictionary).to_numpy()] = np.arange(len(rank))
        index = rank[index]
    n = len(columns[0])
    return [index[i * n : (i + 1) * n] for i in range(len(columns))], int(index.max()) + 1


def text(column):
    return column.cast(pa.large_string())


def polymarket_v1(src):
    t = pq.read_table(src, columns=["asset_id", "block_timestamp", "price", "maker", "taker", "taker_direction", "usdc_amount"])
    (inst,), tokens = codes(text(t["asset_id"]))
    (maker, taker), wallets = codes(text(t["maker"]), text(t["taker"]), sort=True)
    sells = pc.equal(t["taker_direction"], "SELL").to_numpy(zero_copy_only=False)
    price = t["price"].to_numpy()
    block = t["block_timestamp"].to_numpy().astype("i8")
    ticks = np.clip(np.rint(price * 1000), 1, 999).astype(np.int64)
    size = np.maximum(1, np.rint(t["usdc_amount"].to_numpy() / price * 100)).astype(np.int64)
    return inst, maker, taker, sells, (block,), ticks, size, tokens, wallets, 0


def polymarket_onchain(src):
    t = pq.read_table(
        src,
        columns=["asset_id", "wallet_address", "counterparty", "operation_type", "size", "price", "tx_hash", "block_number", "log_index"],
        filters=[("event_type", "=", "trade"), ("wallet_role", "=", "taker")],
    )
    t = t.take(pc.sort_indices(t, sort_keys=[("block_number", "ascending"), ("log_index", "ascending")]))
    (inst,), tokens = codes(text(t["asset_id"]))
    (maker, taker), wallets = codes(text(t["counterparty"]), text(t["wallet_address"]), sort=True)
    (tx,), _ = codes(text(t["tx_hash"]))
    sells = pc.equal(t["operation_type"], "sell").to_numpy(zero_copy_only=False)
    price = t["price"].to_numpy()
    ticks = np.clip(np.rint(price * 1000), 1, 999).astype(np.int64)
    size = np.maximum(1, np.rint(t["size"].to_numpy() * 100)).astype(np.int64)
    return inst, maker, taker, sells, (tx,), ticks, size, tokens, wallets, 0


def hyperliquid(src):
    t = pq.read_table(src, columns=["coin", "price", "size", "side", "timestamp", "order_id", "trade_id", "address", "crossed"])
    # On its outcome markets some shares change hands for nothing. An order
    # has a price, so those rows are left out, both sides of them.
    asked = len(t)
    t = t.filter(pc.greater(t["price"].cast(pa.float64()), 0.0))
    for_nothing = (asked - len(t) + 1) // 2
    t = t.take(pc.sort_indices(t, sort_keys=[("trade_id", "ascending"), ("crossed", "descending")]))
    trade = t["trade_id"].to_numpy()
    crossed = t["crossed"].to_numpy(zero_copy_only=False)
    # A pair: two rows of one trade and of no other, the taker's first.
    lone = np.ones(len(trade) + 1, bool)
    lone[1:-1] = trade[1:] != trade[:-1]
    head = np.flatnonzero(lone[:-1] & ~lone[1:])
    head = head[(head + 2 == len(trade)) | lone[np.minimum(head + 2, len(trade))]]
    head = head[crossed[head] & ~crossed[head + 1]]
    left_out = (len(trade) - 2 * len(head) + 1) // 2
    takers, makers = t.take(head), t.take(head + 1)
    # In the order they happened; fills of one moment by the taker's order.
    order = pc.sort_indices(takers, sort_keys=[("timestamp", "ascending"), ("order_id", "ascending"), ("trade_id", "ascending")])
    takers, makers = takers.take(order), makers.take(order)
    (inst,), coins = codes(text(takers["coin"]))
    (maker, taker), wallets = codes(text(makers["address"]), text(takers["address"]), sort=True)
    sells = pc.equal(takers["side"], "sell").to_numpy(zero_copy_only=False)
    price = takers["price"].cast(pa.float64()).to_numpy()
    size = takers["size"].cast(pa.float64()).to_numpy()
    # A market's prices as whole numbers under a million: the power of ten
    # that puts its highest price of the day there.
    top = np.zeros(coins)
    np.maximum.at(top, inst, price)
    scale = 10.0 ** (5 - np.floor(np.log10(top)))
    ticks = np.maximum(1, np.rint(price * scale[inst])).astype(np.int64)
    units = np.maximum(1, np.rint(price * size * 1e6 / ticks)).astype(np.int64)
    when = takers["timestamp"].cast(pa.int64()).to_numpy()
    return inst, maker, taker, sells, (takers["order_id"].to_numpy(), when), ticks, units, coins, wallets, left_out + for_nothing


def kalshi(src, day):
    start = pa.scalar(datetime.datetime.fromisoformat(day).replace(tzinfo=datetime.timezone.utc), pa.timestamp("us", "UTC"))
    end = pa.scalar(start.as_py() + datetime.timedelta(days=1), pa.timestamp("us", "UTC"))
    t = pq.read_table(src, filters=[("created_time", ">=", start), ("created_time", "<", end)])
    t = t.take(pc.sort_indices(t, sort_keys=[("created_time", "ascending"), ("ticker", "ascending"), ("trade_id", "ascending")]))
    (inst,), tickers = codes(text(t["ticker"]))
    # A taker who bought NO sold YES, at the YES price.
    sells = pc.equal(t["taker_side"], "no").to_numpy(zero_copy_only=False)
    ticks = np.clip(t["yes_price"].to_numpy(), 1, 99).astype(np.int64)
    size = np.maximum(1, t["count"].to_numpy()).astype(np.int64)
    when = t["created_time"].cast(pa.int64()).to_numpy()
    # The record names nobody. A thousand who wait, in turn; a hundred who
    # take, one for each order that takes, in turn.
    n = len(ticks)
    first = np.ones(n, bool)
    first[1:] = (inst[1:] != inst[:-1]) | (sells[1:] != sells[:-1]) | (when[1:] != when[:-1])
    maker = np.arange(n) % 1000
    taker = 1000 + (np.cumsum(first) - 1) % 100
    return inst, maker, taker, sells, (when,), ticks, size, tickers, 1100, 0


def main():
    p = argparse.ArgumentParser()
    p.add_argument("src")
    p.add_argument("out")
    p.add_argument("--day", help="for a record that is not one file a day: the day to take, as 2025-12-25")
    p.add_argument("--most", type=int, default=0, help="keep the first asks of the day, cut between two orders")
    a = p.parse_args()
    if a.day:
        got = kalshi(a.src, a.day)
    else:
        names = set(pq.read_schema(a.src).names)
        read = hyperliquid if "crossed" in names else polymarket_onchain if "wallet_role" in names else polymarket_v1
        got = read(a.src)
    inst, maker, taker, sells, same, ticks, size, instruments, wallets, left_out = got
    maker, taker = maker + 1, taker + 1
    # No market lets a trader meet their own order, so those rows are left
    # out and counted.
    own = maker == taker
    if own.any():
        keep = ~own
        inst, maker, taker, sells, ticks, size = (x[keep] for x in (inst, maker, taker, sells, ticks, size))
        same = tuple(x[keep] for x in same)
    # The file numbers an instrument in sixteen bits. A day with more keeps
    # its busiest 65,535, and says how many rows that left out.
    crowded = 0
    if instruments >= 2**16:
        count = np.bincount(inst, minlength=instruments)
        kept = np.argsort(-count, kind="stable")[: 2**16 - 1]
        new = np.full(instruments, -1, np.int64)
        new[np.sort(kept)] = np.arange(len(kept))
        keep = new[inst] >= 0
        crowded = int((~keep).sum())
        inst, maker, taker, sells, ticks, size = (x[keep] for x in (inst, maker, taker, sells, ticks, size))
        same = tuple(x[keep] for x in same)
        inst, instruments = new[inst], len(kept)
    n = len(ticks)
    assert instruments < 2**16 and wallets < 2**32 and n > 0

    first = np.ones(n, bool)
    first[1:] = (taker[1:] != taker[:-1]) | (inst[1:] != inst[:-1]) | (sells[1:] != sells[:-1])
    for column in same:
        first[1:] |= column[1:] != column[:-1]
    # laicai's market lets one order meet a thousand others and stops it
    # there, so a taker's order that met more goes in as two or more, to
    # every engine, and is counted.
    run = np.arange(n) - np.maximum.accumulate(np.where(first, np.arange(n), 0))
    more = (run > 0) & (run % MOST_MET == 0)
    first |= more
    group = np.cumsum(first) - 1
    groups = group[-1] + 1
    starts = np.flatnonzero(first)
    total = np.add.reduceat(size, starts)
    # The worst price the taker met: the lowest it sold at, the highest it bought at.
    worst = np.where(sells[starts], np.minimum.reduceat(ticks, starts), np.maximum.reduceat(ticks, starts))

    ops = np.zeros(n + groups, OP)
    # A maker's order goes where its row is, pushed along by the takers before it;
    # a taker's goes after the last maker of its group.
    at_maker = np.arange(n) + group
    at_taker = np.append(starts[1:], n) + np.arange(groups)
    m, k = ops[at_maker], ops[at_taker]
    m["kind"], m["buy"], m["inst"], m["price"], m["size"], m["trader"] = 0, sells, inst, ticks, size, maker
    k["kind"], k["buy"], k["inst"], k["price"], k["size"], k["trader"] = 1, ~sells[starts], inst[starts], worst, total, taker[starts]
    ops[at_maker], ops[at_taker] = m, k
    ops["id"] = np.arange(1, len(ops) + 1)
    cut = ""
    if a.most and len(ops) > a.most:
        # The last taker's order that ends within the limit.
        last = np.searchsorted(at_taker, a.most, side="left") - 1
        ops = ops[: at_taker[last] + 1]
        fills = int((ops["kind"] == 0).sum())
        cut = f", cut from {n} fills"
        n, groups = fills, last + 1
    # The sums an engine with 64-bit balances keeps must stay far inside them.
    assert float(np.sum(ops["price"].astype(np.float64) * ops["size"])) < 4e17, "too much money for a 64-bit balance"
    ops.tofile(a.out)
    makers = ops[ops["kind"] == 0]
    print(
        f"{n} fills{cut}, {int(own.sum()) + left_out + crowded} left out, {groups} taking orders, {int(more.sum())} of them the rest of one that met over {MOST_MET}, {len(ops)} asks, "
        f"{len(np.unique(ops['inst']))} instruments, {len(np.unique(ops['trader']))} wallets, {int(makers['size'].sum())} units traded"
    )


if __name__ == "__main__":
    main()
