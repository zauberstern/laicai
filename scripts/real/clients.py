#!/usr/bin/env python3
"""Draws the client portfolios the engines are asked about.

The funds are real; the clients are not. A thousand of them, each holding
between five and forty funds for between ten thousand and five million
dollars apiece, from a fixed seed so that every machine draws the same
thousand.

    scripts/real/clients.py <prepared-dir>
"""

import pathlib
import random
import sys

CLIENTS = 1_000
SEED = 20_250_630


def main(directory):
    funds = sum(1 for _ in open(directory / "funds.tsv", encoding="utf-8"))
    held = {int(line.split("\t", 1)[0]) for line in open(directory / "edges.tsv", encoding="utf-8")}
    funds = sorted(fund for fund in range(funds) if fund in held)
    draw = random.Random(SEED)
    with open(directory / "clients.tsv", "w", encoding="utf-8") as out:
        for client in range(CLIENTS):
            for fund in sorted(draw.sample(funds, draw.randint(5, 40))):
                cents = draw.randint(10_000_00, 5_000_000_00)
                out.write(f"{client}\t{fund}\t{cents}\n")


if __name__ == "__main__":
    main(pathlib.Path(sys.argv[1]))
