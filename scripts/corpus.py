#!/usr/bin/env python3
"""Writes a large, entirely synthetic office file to stdout.

The demo office has three clients and eight instruments, which is the
right size for a tour and the wrong size for a benchmark. This makes an
office of any size from a seed: issuers with one share each, funds that
hold shares, funds that hold funds, and clients who hold some of each in
several currencies. Nothing in it is real, and the names make sure nobody
could think so: ISINs begin with XX, which is no country's prefix.

    scripts/corpus.py --clients 1000 > target/corpus.json
    laicai check-office target/corpus.json

The same arguments give the same bytes.
"""

import argparse
import json
import random

COUNTRIES = ("DE", "FR", "NL", "CH", "GB", "US", "JP", "SE")
SECTORS = ("Industrials", "Financials", "Utilities", "Technology", "Health Care", "Consumer", "Energy", "Materials")
# Units of EUR per unit of each currency shares are priced in.
FX = {"EUR": None, "USD": "0.92", "CHF": "1.04", "GBP": "1.17"}


def cents(n):
    return f"{n // 100}.{n % 100:02d}"


def weights(rng, count, total_ppm):
    """`count` weights, as decimal strings, that add up to `total_ppm` millionths."""
    cuts = sorted(rng.sample(range(1, total_ppm), count - 1))
    parts = [b - a for a, b in zip([0, *cuts], [*cuts, total_ppm])]
    return [f"0.{p:06d}" for p in parts]


def build(args):
    rng = random.Random(args.seed)
    issuers, instruments, price_of, currency_of = [], [], {}, {}

    def add(number, name, currency, price, **rest):
        isin = f"XX{number:010d}"
        instruments.append({"id": number, "isin": isin, "name": name, "price": cents(price), "currency": currency, **rest})
        price_of[isin], currency_of[isin] = price, currency
        return isin

    shares = []
    for n in range(1, args.issuers + 1):
        currency = rng.choice(list(FX))
        issuers.append({
            "id": n, "name": f"Synthetic Issuer {n:05d}",
            "country": rng.choice(COUNTRIES), "sector": rng.choice(SECTORS), "currency": currency,
        })
        shares.append(add(n, f"Synthetic Issuer {n:05d}", currency, rng.randrange(500, 50_000), withholding="0.25", issuer=n))

    def fund(number, name, pool, size):
        held = rng.sample(pool, size)
        # Three to twelve per cent of a fund is left unpublished, as cash
        # and whatever else the fact sheet does not break down.
        shown = weights(rng, size, rng.randrange(880_000, 970_000))
        return add(number, name, "EUR", rng.randrange(2_000, 30_000),
                   holds=[{"isin": i, "weight": w} for i, w in zip(held, shown)])

    plain = [fund(args.issuers + n, f"Synthetic Fund {n:04d}", shares, rng.randrange(30, 120))
             for n in range(1, args.funds + 1)]
    layered = [fund(args.issuers + args.funds + n, f"Synthetic Fund of Funds {n:04d}",
                    rng.sample(plain, 12) + rng.sample(shares, 40), rng.randrange(10, 30))
               for n in range(1, args.funds // 4 + 1)]

    clients = []
    for cell in range(1, args.clients + 1):
        picked = rng.sample(shares, rng.randrange(5, 30)) + rng.sample(plain, rng.randrange(2, 8)) + rng.sample(layered, rng.randrange(1, 4))
        holdings, held_in = [], {"EUR"}
        for isin in picked:
            units = rng.randrange(10, 5_000)
            holdings.append({"isin": isin, "units": str(units), "cost": cents(units * price_of[isin])})
            held_in.add(currency_of[isin])
        clients.append({
            "cell": cell, "name": f"Synthetic Mandate {cell:05d}", "base": "EUR",
            "sensitive": [f"XX{cell:020d}"],
            "cash": {c: cents(rng.randrange(1_000_00, 500_000_00)) for c in sorted(held_in)},
            "holdings": holdings,
            "guidelines": [
                {"name": "No more than 20% in any one issuer", "each_issuer_at_most": "0.20"},
                {"name": "At most 15% that cannot be looked through", "unplaced_at_most": "0.15"},
            ],
        })

    return {
        "laicai_office": 1,
        "as_of": "2025-01-02",
        "issuers": issuers,
        "instruments": instruments,
        "fx": [{"from": c, "to": "EUR", "rate": r} for c, r in FX.items() if r],
        "clients": clients,
    }


def main():
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--clients", type=int, default=1000)
    parser.add_argument("--issuers", type=int, default=4000)
    parser.add_argument("--funds", type=int, default=200)
    parser.add_argument("--seed", type=int, default=1)
    print(json.dumps(build(parser.parse_args()), indent=1, ensure_ascii=False))


if __name__ == "__main__":
    main()
