"""Hours of real orders -> rows for `replay`, which makes the race's asks.

    python3 orders.py DIR 20251215 day.rows [--hours 6]
    cargo run --release --bin replay -- day.rows day.ops [most asks]

The record is "An Open Book: Level 4 Order Book Data from the Hyperliquid
Exchange" (Albers, Cucuringu, Howison and Shestopaloff; Zenodo
10.5281/zenodo.18184441, CC BY 4.0): every order the exchange accepted
for its bitcoin, ether and solana contracts in December 2025, each event
of its life, and the wallet that sent it. DIR holds its daily folders,
with `btc_HH.data.gz`, `eth_HH.data.gz` and `sol_HH.data.gz` in each.

Two kinds of event are kept, in the order the exchange gave them, the
three contracts merged by time into one venue of three instruments:

- an order arriving (`open`), with its side, limit price, size, wallet
  and whether it may only wait (Alo), waits with what is left (Gtc) or
  takes and leaves (Ioc and the two kinds of market order);
- an order leaving for any reason but being filled: cancelled by its
  trader or by the exchange.

Orders that wait for a trigger are not in the book and are left out
until the exchange opens them. Fills are not read: the engines make
their own. Rejected orders never reached the book and are not in these
files. A wallet becomes a number and its address is not written.
"""
import argparse
import gzip
import pathlib

import numpy as np

EVENT = np.dtype([
    ("ts", "<u8"), ("userId", "<u4"), ("isBuilder", "?"), ("statusId", "<u1"), ("isAsk", "?"),
    ("limitPx", "<u4"), ("sz", "<u4"), ("oid", "<u8"), ("timestampDiff", "<u4"),
    ("triggerCondition", "<i4"), ("triggered", "?"), ("isTrigger", "?"), ("hasChildren", "?"),
    ("isPositionTpsl", "?"), ("reduceOnly", "?"), ("orderTypeId", "<u1"), ("tifId", "<u1"),
    ("triggerPx", "<u4"), ("origSz", "<u4"),
])  # fmt: skip
ROW = np.dtype([("kind", "u1"), ("buy", "u1"), ("tif", "u1"), ("inst", "u1"), ("price", "<u4"), ("size", "<u8"), ("oid", "<u8"), ("user", "<u4"), ("pad", "<u4")])
OPEN = 1
# canceled, reduceOnlyCanceled, scheduledCancel, siblingFilledCanceled,
# selfTradeCanceled, marginCanceled, vaultWithdrawalCanceled, liquidatedCanceled
GONE = [2, 7, 10, 11, 12, 13, 14, 16]
# Alo may only wait; Gtc waits with what is left; the rest take and leave.
TIF = np.array([0, 1, 2, 2, 2, 2], np.uint8)
COINS = ["btc", "eth", "sol"]


def whole(encoded):
    """A packed price or size as a whole number, and the power of ten it
    was multiplied by: the most decimals any of them carries."""
    decimals = (encoded >> 29).astype(np.int64)
    value = (encoded & 0x1FFFFFFF).astype(np.int64)
    most = int(decimals.max())
    return value * 10 ** (most - decimals), most


def main():
    p = argparse.ArgumentParser()
    p.add_argument("dir")
    p.add_argument("day")
    p.add_argument("out")
    p.add_argument("--hours", type=int, default=6)
    a = p.parse_args()
    parts, said = [], []
    for inst, coin in enumerate(COINS):
        raw = b"".join(gzip.open(pathlib.Path(a.dir) / a.day / f"{coin}_{h:02}.data.gz").read() for h in range(a.hours))
        e = np.frombuffer(raw, EVENT)
        assert (np.diff(e["ts"].astype(np.int64)) >= 0).all()
        opens = (e["statusId"] == OPEN) & ~e["isTrigger"]
        e = e[opens | np.isin(e["statusId"], GONE)]
        opens = e["statusId"] == OPEN
        rows = np.zeros(len(e), ROW)
        price, p10 = whole(e["limitPx"][opens])
        size, s10 = whole(e["sz"][opens])
        assert price.max() < 2**31, "a price too long for the file"
        rows["kind"] = ~opens
        rows["buy"] = ~e["isAsk"]
        rows["tif"][opens] = TIF[e["tifId"][opens]]
        rows["inst"], rows["oid"], rows["user"] = inst, e["oid"], e["userId"]
        rows["price"][opens], rows["size"][opens] = price, size
        parts.append((e["ts"], rows))
        said.append(f"{coin}: {int(opens.sum())} orders, {int((~opens).sum())} leaving, prices x 10^{p10}, sizes x 10^{s10}")
    ts = np.concatenate([t for t, _ in parts])
    rows = np.concatenate([r for _, r in parts])
    rows = rows[np.argsort(ts, kind="stable")]
    # Wallets as numbers from 1, in the order they first come.
    _, first, back = np.unique(rows["user"], return_index=True, return_inverse=True)
    rows["user"] = np.argsort(np.argsort(first))[back] + 1
    rows.tofile(a.out)
    print(f"{len(rows)} rows, {len(first)} wallets; " + "; ".join(said))


if __name__ == "__main__":
    main()
