"""Recorded days of Polymarket's 15-minute bitcoin markets, for the gym.

    python -m laicai_gym.data DIRECTORY [2026-03-06 ...]

fetches the two public datasets a day is made of, puts them together and
has `laicai gym build` write DIRECTORY/<date>.day. Nothing is kept but
that file. Needs pyarrow, about 5 GB of memory, and the `laicai` command
(or LAICAI=/path/to/it).

What waits comes from `gregyoung14/openmarket-btc-polymarket` (Apache
2.0): every change to the size at a price, to the millisecond. It does
not say whether size went because somebody traded or because somebody
cancelled, and that matters more than anything else to an agent whose
orders wait. The trades come from `TimeSeventeen/Polymarket-v1` (CC BY-NC
4.0, not for commercial use), the chain's own record of every fill, to
the block. The two are matched here: a fill belongs to a drop at its
price, on the side it hit, that came shortly before its block.
"""

import collections
import json
import os
import pathlib
import subprocess
import sys
import tempfile
import urllib.request

import numpy as np

BOOKS = ("gregyoung14/openmarket-btc-polymarket", "74502466d1a7cef56395bfd8d0b465fbebc849cf")
FILLS = ("TimeSeventeen/Polymarket-v1", "d1e854bcba510064bd97aa758a825685d6eb7182")
LASTS = 900_000  # A market is open for a quarter of an hour.
# A fill is in a block about this long after the drop it made, and within
# these bounds, in milliseconds.
LATER, SOONEST, LATEST = 3_100, -1_000, 12_000
# A market is kept if its record has at least this many changes, begins
# before it opens, and is never silent for longer than this while it is open.
FEWEST, SILENT = 20_000, 20_000

ROW = np.dtype([("at", "<u8"), ("market", "<u4"), ("price", "<u4"), ("size", "<u4"), ("says", "<u4")])


def paths():
    """The largest file of each day in the first dataset."""
    name, revision = BOOKS
    url = f"https://huggingface.co/api/datasets/{name}/tree/{revision}/full/polymarket_ticks_ms?recursive=true&limit=1000"
    best = {}
    for file in json.load(urllib.request.urlopen(url)):
        if file["type"] == "file":
            day = file["path"].split("date=")[1][:10]
            if file["size"] > best.get(day, ("", 0))[1]:
                best[day] = (file["path"], file["size"])
    return {day: path for day, (path, _) in best.items()}


def fetch(dataset, path, to):
    name, revision = dataset
    url = f"https://huggingface.co/datasets/{name}/resolve/{revision}/{path.replace('=', '%3D')}"
    subprocess.run(["curl", "-fsSL", "--retry", "4", "-o", str(to), url], check=True)


def changes(file):
    """The changes to the UP side of each market (DOWN is its mirror)."""
    import pyarrow.compute as pc
    import pyarrow.parquet as pq

    names = ["id", "source_ts_ms", "market_slug", "side_label", "event_type", "price", "best_bid", "best_ask", "size"]
    parts = []
    file = pq.ParquetFile(file)
    for group in range(file.num_row_groups):
        t = file.read_row_group(group, names)
        t = t.filter(pc.and_(pc.equal(t["event_type"], "price_change"), pc.equal(t["side_label"], "UP")))
        price, size = t["price"].to_numpy(), t["size"].to_numpy()
        good = np.isfinite(price) & np.isfinite(size) & (size >= 0) & (size < 2**32 / 100)
        says = np.full(len(price), 2, np.uint32)
        says[price <= t["best_bid"].to_numpy() + 1e-9] = 0
        says[price >= t["best_ask"].to_numpy() - 1e-9] = 1
        market = pc.cast(pc.utf8_slice_codeunits(t["market_slug"].cast("string"), 15), "int64").to_numpy()
        columns = (
            market, t["source_ts_ms"].to_numpy(), t["id"].to_numpy(),
            np.rint(np.where(good, price, 0) * 1000).astype(np.uint32),
            np.rint(np.where(good, size, 0) * 100).astype(np.uint32), says,
        )
        parts.append([c[good] for c in columns])
    market, at, number, price, size, says = (np.concatenate(c) for c in zip(*parts))
    order = np.lexsort((number, at, market))
    return [c[order] for c in (market, at, price, size, says)]


def fills(file, markets):
    """Each market's fills on the UP side's scale: block, price, size, whether
    the taker bought UP, and which taker's order it was part of."""
    import pyarrow.dataset as ds

    slugs = [f"btc-updown-15m-{m}" for m in markets]
    names = ["market_slug", "outcome_label", "block_timestamp", "price", "taker", "taker_direction", "usdc_amount"]
    t = ds.dataset(file).to_table(columns=names, filter=ds.field("market_slug").isin(slugs))
    market = np.array([int(s[15:]) for s in t["market_slug"].to_pylist()], np.int64)
    up = np.array([o == "Up" for o in t["outcome_label"].to_pylist()], bool)
    buys = np.array([d == "BUY" for d in t["taker_direction"].to_pylist()], bool)
    price, paid = t["price"].to_numpy(), t["usdc_amount"].to_numpy()
    mills = np.rint(np.where(up, price, 1 - price) * 1000).astype(np.int64)
    # Some fills carry a tenth of a cent of somebody's fee in their price.
    cents = np.rint(mills / 10).astype(np.int64) * 10
    inside = (cents > 40) & (cents < 960)
    mills = np.where(inside, cents, mills)
    each = np.where(up, mills, 1000 - mills) / 1000
    size = np.rint(paid / np.maximum(each, 0.001) * 100).astype(np.int64)
    block = t["block_timestamp"].to_numpy() * 1000
    taker = np.array(t["taker"].to_pylist())
    bought = up == buys
    found = {}
    for m in markets:
        i = np.flatnonzero((market == m) & (size > 0) & (mills > 0) & (mills < 1000))
        order = np.lexsort((mills[i], taker[i], block[i])) if len(i) else i
        i = i[order]
        found[m] = list(zip(block[i].tolist(), mills[i].tolist(), size[i].tolist(), bought[i].tolist(), taker[i].tolist()))
    return found


def place(at, price, size, says, trades, tally):
    """Finds for each trade the change it made. Returns rows to put in: the
    row each goes before, when, price, size, and what it says."""
    before = np.zeros(len(at), np.int64)
    order = np.lexsort((np.arange(len(at)), price))
    same = price[order][1:] == price[order][:-1]
    before[order[1:]] = np.where(same, size[order][:-1].astype(np.int64), 0)
    fell = before - size.astype(np.int64)
    drops = collections.defaultdict(list)
    for i in np.flatnonzero(fell > 0).tolist():
        drops[int(price[i])].append(i)
    drops = {p: (np.array(i), at[i].astype(np.int64)) for p, i in drops.items()}
    levels = {int(p): np.flatnonzero(price == p) for p in np.unique(price)}
    left = fell.copy()
    rows = []

    def nearest(block, mills, bought, fits):
        index, when = drops.get(mills, (np.empty(0, np.int64), np.empty(0, np.int64)))
        a, b = np.searchsorted(when, (block - LATEST, block - SOONEST))
        near = index[a:b]
        # A buyer takes from the offers, a seller from the bids.
        near = near[(says[near] != (0 if bought else 1)) & fits(left[near])]
        return near[np.argmin(np.abs(block - LATER - at[near].astype(np.int64)))] if len(near) else None

    groups = collections.OrderedDict()
    for block, mills, amount, bought, taker in trades:
        groups.setdefault((block, taker, mills, bought), []).append(amount)
    todo = []
    for (block, _, mills, bought), amounts in groups.items():
        total = sum(amounts)
        i = nearest(block, mills, bought, lambda fell: fell == total)
        if i is None and len(amounts) > 1:
            todo += [(block, mills, amount, bought) for amount in amounts]
        elif i is None:
            todo.append((block, mills, total, bought))
        else:
            left[i] -= total
            tally["whole"] += total
            rows.append((i, int(at[i]), mills, total, 3 if bought else 4))
    for block, mills, amount, bought in todo:
        i = nearest(block, mills, bought, lambda fell: fell == amount)
        kind = "whole"
        if i is None:
            i, kind = nearest(block, mills, bought, lambda fell: fell > amount), "part"
        if i is not None:
            left[i] -= amount
            tally[kind] += amount
            rows.append((i, int(at[i]), mills, amount, 3 if bought else 4))
            continue
        # The feed shows no drop: it was made good within the same moment.
        # The trade happened all the same, and the size is put back.
        tally["unseen"] += amount
        when = block - LATER
        i = int(np.searchsorted(at, when))
        known = levels.get(mills, np.empty(0, np.int64))
        last = known[: np.searchsorted(known, i)]
        if i < len(at) and len(last) and size[last[-1]] > 0:
            rows.append((i, int(at[i]), mills, amount, 3 if bought else 4))
            rows.append((i, int(at[i]), mills, int(size[last[-1]]), int(says[last[-1]])))
    rows.sort(key=lambda r: r[0])
    return rows


def rows(books, trades, out):
    """Writes one day's file of rows and says what went into it."""
    market, at, price, size, says = changes(books)
    names, starts, counts = np.unique(market, return_index=True, return_counts=True)
    kept, tally = [], collections.Counter()
    for name, start, count in zip(names.tolist(), starts.tolist(), counts.tolist()):
        opens, closes = name * 1000, name * 1000 + LASTS
        own = slice(start, start + count)
        end = start + int(np.searchsorted(at[own], closes))
        begin = start + int(np.searchsorted(at[own], opens))
        open_ = np.concatenate([[opens], at[begin:end].astype(np.int64), [closes]])
        if end - start < FEWEST or begin == start or np.diff(open_).max() > SILENT:
            tally["markets left out"] += 1
            continue
        kept.append((name, opens, closes, slice(start, end)))
    traded = fills(trades, [k[0] for k in kept])
    parts, table = [], []
    for number, (name, opens, closes, own) in enumerate(kept):
        first = int(at[own][0])
        mine = [t for t in traded[name] if first + LATER <= t[0] < closes + LATER]
        put = place(at[own], price[own], size[own], says[own], mine, tally)
        part = np.zeros(own.stop - own.start, ROW)
        part["at"], part["market"], part["price"], part["size"], part["says"] = at[own], number, price[own], size[own], says[own]
        if put:
            where, extra = [r[0] for r in put], np.zeros(len(put), ROW)
            for column, values in zip(("at", "price", "size", "says"), list(zip(*put))[1:]):
                extra[column] = values
            extra["market"] = number
            part = np.insert(part, where, extra)
        parts.append(part)
        table.append((name, opens, closes))
        tally["fills"] += len(mine)
    with open(out, "wb") as file:
        file.write(b"laicai gym rows1" + np.uint32(len(table)).tobytes() + np.array(table, "<u8").tobytes())
        for part in parts:
            part.tofile(file)
    return {"markets": len(table), "changes": int(sum(map(len, parts))), **tally}


def make(day, directory, found=None, keep=None):
    """Makes one day. `keep` is a directory for what was downloaded."""
    from .client import command

    directory = pathlib.Path(directory)
    directory.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=directory) as scratch:
        scratch = pathlib.Path(scratch)
        store = pathlib.Path(keep) if keep else scratch
        books, trades = store / f"{day}.parquet", store / f"fills-{day}.parquet"
        if not books.exists():
            fetch(BOOKS, (found or paths())[day], books)
        if not trades.exists():
            fetch(FILLS, f"daily_aligned/{day.replace('-', '_')}.parquet", trades)
        said = rows(books, trades, scratch / "rows")
        out = directory / f"{day}.day"
        build = [command(), "gym", "build", "--rows", str(scratch / "rows"), "--out", str(out), "--cap", "1000", "--tick", "10"]
        built = subprocess.run(build, check=True, capture_output=True, text=True).stdout
    return {"day": day, "source": said, "built": json.loads(built)}


def main():
    if len(sys.argv) < 2 or sys.argv[1].startswith("-"):
        sys.exit(__doc__)
    from .benchmark import SPLITS

    wanted = sys.argv[2:] or [day for days in SPLITS.values() for day in days]
    found = None if os.environ.get("LAICAI_GYM_RAW") else paths()
    for day in wanted:
        print(json.dumps(make(day, sys.argv[1], found, os.environ.get("LAICAI_GYM_RAW"))), flush=True)


if __name__ == "__main__":
    main()
