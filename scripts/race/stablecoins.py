#!/usr/bin/env python3
"""Real transfers for the race: every USDT and USDC payment on Ethereum.

    scripts/race/stablecoins.py <dir> [--from 2025-06-01] [--days 30]

    needs the duckdb and pandas packages for Python, and about 300 MB of download a day

They come from the AWS Public Blockchain dataset, one Parquet file a day.
An account is an address in one of the two coins, numbered in the order it
first appears, and an amount is in millionths of a dollar, which is what
the coins count in. Amounts are published as doubles; those from 2^53 up,
which a double may have rounded, are left out and counted, as are payments
of nothing and to oneself, which no ledger here takes.

Writes <dir>/stablecoins.moves, 16 bytes a transfer in the order they
happened (debit u32, credit u32, amount u64, little-endian), and
stablecoins.json, which says what is in it. Addresses belong to people:
neither they nor the transfers go into the repository.
"""

import argparse
import concurrent.futures
import datetime
import json
import pathlib
import re
import urllib.request

import duckdb

BUCKET = "https://aws-public-blockchain.s3.us-east-2.amazonaws.com"
COINS = {
    "0xdac17f958d2ee523a2206206994597c13d831ec7": 0,  # USDT
    "0xa0b86991c6218b36c1d19d4a2e9eb0ce3606eb48": 1,  # USDC
}


def fetch(day, directory):
    """One day's payments in the two coins, everything else dropped."""
    out = directory / f"{day}.parquet"
    if out.exists():
        return out
    prefix = f"v1.0/eth/token_transfers/date={day}/"
    with urllib.request.urlopen(f"{BUCKET}/?list-type=2&prefix={prefix}") as listing:
        keys = re.findall(r"<Key>([^<]*\.parquet)</Key>", listing.read().decode())
    raws = []
    for n, key in enumerate(keys):
        raws.append(directory / f"{day}.{n}.raw")
        urllib.request.urlretrieve(f"{BUCKET}/{key}", raws[-1])
    names = [str(raw) for raw in raws]
    coins = ", ".join(f"'{coin}'" for coin in COINS)
    duckdb.connect(config={"threads": 1}).execute(
        f"""copy (select block_number as block, log_index as log,
                    token_address = '{list(COINS)[1]}' as usdc,
                    unhex(right(from_address, 40)) as debit, unhex(right(to_address, 40)) as credit, value
             from read_parquet({names}) where token_address in ({coins}))
            to '{out}.part' (format parquet, compression zstd)"""
    )
    for raw in raws:
        raw.unlink()
    pathlib.Path(f"{out}.part").rename(out)
    return out


def main():
    args = argparse.ArgumentParser()
    args.add_argument("dir", type=pathlib.Path)
    args.add_argument("--from", dest="first", type=datetime.date.fromisoformat, default=datetime.date(2025, 6, 1))
    args.add_argument("--days", type=int, default=30)
    args = args.parse_args()
    directory = args.dir.resolve() / "days"
    directory.mkdir(parents=True, exist_ok=True)
    days = [args.first + datetime.timedelta(n) for n in range(args.days)]
    with concurrent.futures.ThreadPoolExecutor(4) as pool:
        files = [str(f) for f in pool.map(lambda day: fetch(day, directory), days)]
    db = duckdb.connect(str(args.dir / "scratch.duckdb"))
    db.execute("set preserve_insertion_order = false")
    # The same event is listed once, whatever the files say.
    db.execute(
        f"""create or replace table raw as
            select distinct block * 100000 + log as seq, usdc, debit, credit, value from read_parquet({files})"""
    )
    published = db.execute("select count(*) from raw").fetchone()[0]
    too_large = db.execute("select count(*) from raw where value >= 9007199254740992").fetchone()[0]
    db.execute("delete from raw where value >= 9007199254740992 or value < 1 or debit = credit")
    db.execute(
        """create or replace table account as
           select usdc, address, row_number() over (order by min(seq)) as id
           from (select usdc, debit as address, seq * 2 as seq from raw
                 union all select usdc, credit, seq * 2 + 1 from raw)
           group by usdc, address"""
    )
    moves = db.execute(
        """select d.id::uinteger as debit, c.id::uinteger as credit, value::ubigint as amount
           from raw join account d on d.usdc = raw.usdc and d.address = raw.debit
                    join account c on c.usdc = raw.usdc and c.address = raw.credit
           order by seq"""
    )
    count = 0
    with open(args.dir / "stablecoins.moves", "wb") as out:
        while len(some := moves.fetch_df_chunk(100)) > 0:
            rows = some.to_records(index=False).astype([("debit", "<u4"), ("credit", "<u4"), ("amount", "<u8")])
            out.write(rows.tobytes())
            count += len(rows)
    accounts = db.execute("select count(*) from account").fetchone()[0]
    (args.dir / "stablecoins.json").write_text(
        json.dumps(
            {
                "source": f"{BUCKET}/v1.0/eth/token_transfers",
                "from": str(days[0]),
                "to": str(days[-1]),
                "published": published,
                "too_large": too_large,
                "transfers": count,
                "accounts": accounts,
            },
            indent=1,
        )
    )
    db.close()
    (args.dir / "scratch.duckdb").unlink()


if __name__ == "__main__":
    main()
