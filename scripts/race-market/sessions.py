#!/usr/bin/env python3
"""Fetches the 75 sessions of "Seventy-five sessions nobody had raced".

    python3 -I sessions.py DIR [names or beginnings of names ...]

Leaves DIR/<session>.ops for run.py and holds each to the number of asks it
was raced with. The records and their licences are in README.md: they stay
in DIR, and none of them belongs in this repository. A record is deleted
once its sessions are made, so 20 GB of disk are enough. Needs numpy, pyarrow
and, for Polymarket's second exchange, a Hugging Face token that has its
terms accepted (HF_TOKEN).
"""

import json
import os
import pathlib
import subprocess
import sys
import urllib.request

import pyarrow as pa
import pyarrow.compute as pc
import pyarrow.parquet as pq

HERE = pathlib.Path(__file__).resolve().parent
PUBLISHED = HERE.parents[1] / "docs/bench/race-market-fresh.jsonl"
CME = {
    "es": ("cme-es-futures-order-book-mbo-tick-data-1-day", "b3340f386d78dd020bffefbfb78f0d18cba679d7"),
    "gc": ("cme-gold-gc-futures-order-book-mbo-tick-data-1-day", "22e6545a2a1f2a5977f130b296bc4984921eef8a"),
    "mgc": ("cme-micro-gold-mgc-futures-order-book-mbo-tick-data-1-day", "f7a93f5f1b40ae047921cf94b6b257d19246285d"),
    "mnq": ("cme-mnq-futures-order-book-mbo-tick-data-1-day", "9d28081629b7ff367388b58aecc20a803aa034f6"),
}
# Rows passed over before the first session, as when they were first raced.
STARTS = {"es": 5_500_000, "gc": 2_000_000, "mgc": 2_100_000, "mnq": 0}
HYPER = "Hydromancer/hyperliquid-reservoir", "07a48ec02af27c28c2927c880fed2dde40cf29c9"
KALSHI = "KalshiEye/kalshi-order-book-sample", "7ac9308d3f67a6ec62a5d7b7737bfa7ead53b3bb"
POLY = {
    "v1": ("TimeSeventeen/Polymarket-v1", "d1e854bcba510064bd97aa758a825685d6eb7182"),
    "v2": ("TimeSeventeen/Polymarket-v2", "726625334dbbb94410dda5bbae90195f8bee4659"),
}


def fetch(room, record, path):
    repo, revision = record
    to = room / path.replace("/", "_")
    if not to.exists():
        ask = urllib.request.Request(f"https://huggingface.co/datasets/{repo}/resolve/{revision}/{path}")
        if token := os.environ.get("HF_TOKEN"):
            ask.add_unredirected_header("Authorization", f"Bearer {token}")
        half = to.with_suffix(".half")
        with urllib.request.urlopen(ask, timeout=120) as got, half.open("wb") as out:
            while piece := got.read(1 << 22):
                out.write(piece)
        half.rename(to)
    return to


def tool(name, *args):
    """Runs one of the scripts here, or of the Rust programs, and gives back what it said."""
    program = [sys.executable, "-I", HERE / name] if name.endswith(".py") else [HERE / "target/release" / name]
    return subprocess.run([*map(str, program), *map(str, args)], check=True, capture_output=True, text=True).stdout


def futures(room, kind, _parts):
    record = CME[kind]
    raw = fetch(room, (f"ticksstart/{record[0]}", record[1]), f"{kind}-mbo-2026-11-09.parquet")
    rows = room / f"{kind}.rows"
    tool("cme.py", raw, rows)
    raw.unlink()
    passed = STARTS[kind]
    # All of them: where one starts is where the one before it ended.
    for part in range(1, 3 if kind.endswith("gc") else 4):
        passed += int(tool("replay", rows, room / f"{kind}-{part}.ops", 5_000_000, passed).split()[0])
    rows.unlink()


def fills(room, kind, days):
    for day in days:
        path = f"fills_perp/{venue}/fills_perp_{venue}_{day}" if (venue := {"hl": "hyperliquid", "xyz": "xyz"}.get(kind)) else f"fills_spot/fills_spot_{day}"
        raw = fetch(room, HYPER, f"{path}.parquet")
        tool("fills.py", raw, room / f"{kind}-{day}.ops")
        raw.unlink()


def outcomes(room, kind, days):
    raw = fetch(room, HYPER, "hip4_fills/hip4_fills_2026-12.parquet")
    wanted = ["coin", "price", "size", "side", "timestamp", "order_id", "trade_id", "address", "crossed"]
    kept = {day: [] for day in days}
    for batch in pq.ParquetFile(raw).iter_batches(columns=wanted):
        on = pc.strftime(batch["timestamp"], "%Y-%m-%d")
        for day in pc.unique(on).to_pylist():
            if day in kept:
                kept[day].append(batch.filter(pc.equal(on, day)))
    for day in days:
        one = room / f"{kind}-{day}.parquet"
        pq.write_table(pa.Table.from_batches(kept.pop(day)), one)
        tool("fills.py", one, room / f"{kind}-{day}.ops")
        one.unlink()
    raw.unlink()


def books(room, kind, series):
    for name in series:
        plain = name.split("-")[0]
        raw = fetch(room, KALSHI, f"kalshieye-data/book_l2/date=2026-10-25/series={plain}/book_l2-{plain}-2026-10-25.parquet")
        rows = room / f"{plain}.rows"
        tool("kalshi_book.py", raw, rows)
        raw.unlink()
        tool("flow", rows, room / f"{kind}-{name}.ops")
        rows.unlink()
        if name.endswith("-15M"):
            os.truncate(room / f"{kind}-{name}.ops", 15_000_000 * ASK)


def polymarket(room, kind, days):
    for day in days:
        raw = fetch(room, POLY[kind], f"daily_aligned/{day}.parquet")
        tool("fills.py", raw, room / f"{kind}-{day}.ops", "--most", 10_000_000)
        raw.unlink()


# Bytes of one ask in a file of them.
ASK = 32

KINDS = {**dict.fromkeys(CME, futures), "hl": fills, "xyz": fills, "spot": fills, "hip4": outcomes, "l2": books, "v1": polymarket, "v2": polymarket}


def main():
    room = pathlib.Path(sys.argv[1]).resolve()
    room.mkdir(parents=True, exist_ok=True)
    asked = tuple(sys.argv[2:]) or ("",)
    asks = {row["day"]: row["ops"] for row in map(json.loads, PUBLISHED.read_text().splitlines()) if "ops" in row}
    wanted = {}
    for name in asks:
        there = room / f"{name}.ops"
        if name.startswith(asked) and not (there.exists() and there.stat().st_size == ASK * asks[name]):
            kind, day = name.split("-", 1)
            wanted.setdefault(kind, []).append(day)
    subprocess.run(["cargo", "build", "--release", "--quiet"], cwd=HERE, check=True)
    wrong = 0
    for kind, days in wanted.items():
        KINDS[kind](room, kind, days)
        for day in days:
            made = (room / f"{kind}-{day}.ops").stat().st_size // ASK
            right = made == asks[f"{kind}-{day}"]
            wrong += not right
            print(f"{kind}-{day}: {made:,} asks" + ("" if right else f", raced with {asks[f'{kind}-{day}']:,}"), flush=True)
    sys.exit(wrong > 0)


if __name__ == "__main__":
    main()
