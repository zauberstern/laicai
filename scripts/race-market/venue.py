"""The race's file of asks -> what `laicai market` reads, for its busiest market.

    python3 venue.py day.ops day

Writes day.venue.json and day.jsonl. Every trader begins with as much as
all of them together turn over, so that no order lacks money or units.
"""
import json
import sys

import numpy as np

from fills import OP


def main():
    ops, out = sys.argv[1:3]
    asks = np.fromfile(ops, OP)
    asks = asks[asks["inst"] == np.bincount(asks["inst"]).argmax()]
    numbers = {trader: n for n, trader in enumerate(sorted(set(asks["trader"].tolist())), 1)}
    sizes, prices = asks["size"].astype(object), asks["price"].astype(object)
    units, dollars = int(sizes.sum()), int((sizes * prices).sum()) // 100 + 1
    with open(f"{out}.venue.json", "w", encoding="utf-8") as venue:
        json.dump({
            "laicai_venue": 1, "cell": 9, "currency": "USD", "instrument": 7, "opened": "2026-01-05",
            "traders": [{"id": n, "name": f"Trader {n}", "cash": f"{dollars}.00", "units": units}
                        for n in numbers.values()],
        }, venue)
    with open(f"{out}.jsonl", "w", encoding="utf-8") as orders:
        for key, ask in enumerate(asks, 1):
            price = int(ask["price"])
            orders.write(json.dumps({"place": {
                "trader": numbers[int(ask["trader"])], "key": key, "side": "buy" if ask["buy"] else "sell",
                "price": f"{price // 100}.{price % 100:02}", "quantity": int(ask["size"]),
            }}) + "\n")
    print(f"{len(asks)} orders of {len(numbers)} traders")


if __name__ == "__main__":
    main()
