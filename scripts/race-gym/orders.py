"""Makes a file for `laicai gym measure` of a day of CME orders, and with two
hours of the day (UTC) the rows of that time for `laicai gym build`.

    python orders.py day.parquet day.orders [day.rows 14 20]

The day is in the "market by order" shape: one row for every order that is
added (A), changed (M), cancelled (C) or filled (F). README.md says where to
find one. Of all the contracts in it the busiest is taken. Prices become
hundredths.
"""

import sys

import numpy as np
import pyarrow.parquet as parquet

ROW = np.dtype([(name, "<u4") for name in ("order", "price", "quantity", "did")])
ROW = np.dtype([("at", "<u8"), *ROW.descr])
BUY, SELL, WENT, TRADED, CUT = range(5)


def letters(column):
    held = column.combine_chunks().dictionary_encode()
    names = np.array([ord(name) for name in held.dictionary.to_pylist()], np.uint8)
    return names[held.indices.to_numpy(zero_copy_only=False)]


def sizes_only(made, out, opens, closes):
    """What the same venue would say if it only published sizes: how much
    waits at each price from `opens` to `closes`, and who came to trade."""
    midnight = int(made["at"][-1]) // 86_400_000 * 86_400_000
    opens, closes = (midnight + int(hour) * 3_600_000 for hour in (opens, closes))
    waits, sizes, said = {}, {}, []
    columns = [made[name].tolist() for name in ("at", "order", "price", "quantity", "did")]
    opened = False
    for at, order, price, quantity, did in zip(*columns):
        if at >= closes:
            break
        if at >= opens and not opened:
            opened = True
            said += [(opens, 0, price, size, side) for (side, price), size in sizes.items() if size]
        touched = []
        if order in waits:
            place, had = waits.pop(order)
            left = {TRADED: max(had - quantity, 0), CUT: quantity}.get(did, 0)
            sizes[place] -= had - left
            touched.append(place)
            if left:
                waits[order] = place, left
            if did == TRADED and opened:
                said.append((at, 0, place[1], quantity, 4 - place[0]))
        if did in (BUY, SELL):
            place = did, price
            waits[order] = place, quantity
            sizes[place] = sizes.get(place, 0) + quantity
            if place not in touched:
                touched.append(place)
        if opened:
            said += [(at, 0, price, sizes[side, price], side) for side, price in touched]
    with open(out, "wb") as file:
        file.write(b"laicai gym rows1" + (1).to_bytes(4, "little"))
        np.array([1, opens, closes], "<u8").tofile(file)
        names = ("market", "price", "quantity", "says")
        np.array(said, [("at", "<u8")] + [(name, "<u4") for name in names]).tofile(file)


def main(day, out, *more):
    names = ["instrument_id", "action", "side", "price", "size", "order_id", "ts_event"]
    table = parquet.read_table(day, columns=names)
    contract = table["instrument_id"].to_numpy()
    which, rows = np.unique(contract, return_counts=True)
    table = table.filter(contract == which[rows.argmax()])
    action = letters(table["action"])
    # The day begins with the orders that were there already, after a clear.
    clears = np.flatnonzero(action == ord("R"))
    begins = clears[-1] + 1 if len(clears) else 0
    keep = np.flatnonzero(np.isin(action, [ord(a) for a in "AMCF"]))
    keep = keep[keep >= begins]
    action, side = action[keep], letters(table["side"])[keep]
    made = np.zeros(len(keep), ROW)
    made["at"] = table["ts_event"].to_numpy().astype(np.int64)[keep] // 1_000_000
    made["at"] = np.maximum.accumulate(made["at"])
    made["price"] = table["price"].to_numpy()[keep] // 10_000_000
    made["quantity"] = table["size"].to_numpy()[keep]
    made["order"] = np.unique(table["order_id"].to_numpy()[keep], return_inverse=True)[1]
    made["did"] = np.where(side == ord("B"), BUY, SELL)
    made["did"][action == ord("C")] = WENT
    made["did"][action == ord("F")] = TRADED

    # A change to less at the same price keeps the place; any other loses it.
    # A fill is told twice, as a fill and then as what it left: the second
    # must not count again, so what an order still has is followed.
    good = np.ones(len(made), bool)
    waits = {}
    changed = (action == ord("M")).tolist()
    columns = [made[name].tolist() for name in ("order", "price", "quantity", "did")]
    for at, (order, price, quantity, did) in enumerate(zip(*columns)):
        had = waits.get(order)
        if did in (BUY, SELL):
            if changed[at] and had and had[:2] == (did, price) and quantity <= had[2]:
                made["did"][at] = CUT
                good[at] = quantity < had[2]
            waits[order] = (did, price, quantity)
        elif had is None:
            good[at] = False
        elif did == TRADED and quantity < had[2]:
            waits[order] = (*had[:2], had[2] - quantity)
        else:
            del waits[order]
    made = made[good]
    with open(out, "wb") as file:
        file.write(b"laicai gym order")
        made.tofile(file)
    print(f"{len(made)} rows, {int((~good).sum())} said nothing new")
    if more:
        sizes_only(made, *more)


if __name__ == "__main__":
    main(*sys.argv[1:])
