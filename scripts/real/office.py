#!/usr/bin/env python3
"""An office whose clients hold what real funds reported.

    uv run --with duckdb scripts/real/office.py <dir> <clients> > office.json

`dir` has FUND_REPORTED_HOLDING.parquet and IDENTIFIERS.parquet of one quarter
of the SEC's Form N-PORT (huggingface.co/datasets/trader298/sec-nport). Each
client is one fund: its long positions that count in shares, are valued in US
dollars and have an ISIN. A price is the median over the funds of value by
shares. The cost, the cash of a million and the clients' names are invented.
"""

import json
import sys

import duckdb

HOLDINGS = """
with good as (
  select h.ACCESSION_NUMBER fund, i.IDENTIFIER_ISIN isin, any_value(h.ISSUER_NAME) issuer,
         sum(h.BALANCE) units, sum(h.CURRENCY_VALUE) worth
  from '{dir}/FUND_REPORTED_HOLDING.parquet' h join '{dir}/IDENTIFIERS.parquet' i using (HOLDING_ID)
  where h.UNIT = 'NS' and h.CURRENCY_CODE = 'USD' and h.PAYOFF_PROFILE = 'Long'
    and h.BALANCE >= 1 and h.CURRENCY_VALUE >= 1
    and regexp_full_match(i.IDENTIFIER_ISIN, '[A-Z]{{2}}[A-Z0-9]{{9}}[0-9]')
  group by all
), funds as (
  select fund from good group by fund having count(*) >= 5 order by md5(fund) limit {clients}
), priced as (
  select isin, round(median(worth / units), 2) price, min(issuer) issuer from good group by isin
  having price between 0.01 and 1000000
)
select fund, isin, priced.issuer, cast(floor(units) as bigint), printf('%.2f', price)
from good join funds using (fund) join priced using (isin) order by md5(fund), isin
"""


def right(isin):
    """Whether its last digit checks the others."""
    digits = [int(d) for d in "".join(str(int(c, 36)) for c in isin)]
    doubled = [d if n % 2 == 0 else d * 2 for n, d in enumerate(reversed(digits))]
    return sum(d // 10 + d % 10 for d in doubled) % 10 == 0


def main():
    folder, clients = sys.argv[1], int(sys.argv[2])
    rows = [row for row in duckdb.sql(HOLDINGS.format(dir=folder, clients=clients)).fetchall() if right(row[1])]
    numbers = {isin: n for n, isin in enumerate(sorted({row[1] for row in rows}), 1)}
    issuers, instruments, funds = {}, {}, {}
    for fund, isin, issuer, units, price in rows:
        name = " ".join((issuer or isin).split())
        issuers.setdefault(name, len(issuers) + 1)
        instruments[isin] = {"id": numbers[isin], "isin": isin, "name": name, "price": price, "currency": "USD",
                             "withholding": "0", "issuer": issuers[name]}
        cents = units * int(price.replace(".", ""))
        funds.setdefault(fund, []).append({"isin": isin, "units": str(units), "cost": f"{cents // 100}.{cents % 100:02}"})
    json.dump({
        "laicai_office": 1, "as_of": "2025-06-30", "custodians": [{"id": 1, "name": "The Bank"}],
        "issuers": [{"id": n, "name": name, "country": "US", "sector": "Unknown", "currency": "USD"}
                    for name, n in issuers.items()],
        "instruments": [instruments[isin] for isin in numbers],
        "clients": [{"cell": n, "name": f"Client {n:05}", "base": "USD", "cash": {"USD": "1000000.00"},
                     "holdings": held} for n, held in enumerate(funds.values(), 1)],
    }, sys.stdout)


if __name__ == "__main__":
    main()
