#!/usr/bin/env python3
"""Turns three CSV files into an office file for `laicai check-office`.

The tables are CSV with a first line naming the columns:

clients.csv
    cell, name, base; optionally cash, sensitive.
    `cash` is one amount in `base`, and `sensitive` one string; either
    may be left empty.

instruments.csv
    id, isin, name, currency, price, issuer, issuer_name; optionally
    withholding, issuer_country, issuer_sector.

holdings.csv
    cell, isin, units, cost.
    One line per instrument a client holds in the house account.

Each instrument is a security issued by one issuer. Funds that hold
other instruments, private holdings, custody accounts, dated prices and
guidelines are not made from these three tables: write them in the
office file or extend the script when they are needed.

    scripts/office_from_csv.py --as-of 2025-01-02 --fx USD=EUR:0.92 \\
        examples/spreadsheet/clients.csv \\
        examples/spreadsheet/instruments.csv \\
        examples/spreadsheet/holdings.csv > my-office.json
    laicai check-office my-office.json
"""

import argparse
import csv
import datetime
import json
import re
import sys


class Refused(Exception):
    """What is wrong with the tables, and where."""


def date_arg(text):
    parts = text.split("-")
    if (
        len(parts) != 3
        or tuple(map(len, parts)) != (4, 2, 2)
        or not all(part.isdigit() for part in parts)
    ):
        raise argparse.ArgumentTypeError("expected a date as yyyy-mm-dd")
    try:
        datetime.date(*(int(part) for part in parts))
    except ValueError as why:
        raise argparse.ArgumentTypeError(str(why)) from why
    return text


RATE = re.compile(r"[0-9]+(?:\.[0-9]+)?")


def fx_arg(text):
    left, colon, rate = text.partition(":")
    source, equals, target = left.partition("=")
    codes = (source, target)
    if (
        not colon
        or not equals
        or not all(
            len(code) == 3 and code.isascii() and code.isalpha() and code.isupper()
            for code in codes
        )
        or source == target
        or not RATE.fullmatch(rate)
        or not any(digit in "123456789" for digit in rate)
    ):
        raise argparse.ArgumentTypeError(
            "expected CURRENCY=CURRENCY:RATE, as in USD=EUR:0.92"
        )
    return source, target, rate


def read_rows(path, required, optional=()):
    try:
        return read_utf8_rows(path, required, optional)
    except UnicodeDecodeError:
        raise Refused(f"{path}: not UTF-8; save it as CSV UTF-8") from None


def read_utf8_rows(path, required, optional=()):
    with open(path, newline="", encoding="utf-8-sig") as file:
        head_line = file.readline()
        file.seek(0)
        delimiter = ";" if head_line.count(";") > head_line.count(",") else ","
        reader = csv.reader(file, delimiter=delimiter)
        try:
            head = next(reader)
        except StopIteration:
            raise Refused(f"{path}: empty; expected columns {', '.join(required)}") from None
        columns = [name.strip() for name in head]
        if any(not column for column in columns):
            raise Refused(f"{path}: a column has no name")
        if len(set(columns)) != len(columns):
            raise Refused(f"{path}: a column is named twice")
        missing = [column for column in required if column not in columns]
        if missing:
            raise Refused(f"{path}: missing column(s) {', '.join(missing)}")
        extra = [column for column in columns if column not in required and column not in optional]
        if extra:
            raise Refused(f"{path}: unknown column(s) {', '.join(extra)}")
        rows = []
        for line, fields in enumerate(reader, start=2):
            if not any(field.strip() for field in fields):
                continue
            if len(fields) != len(columns):
                raise Refused(f"{path}:{line}: expected {len(columns)} columns, got {len(fields)}")
            rows.append((line, {column: field.strip() for column, field in zip(columns, fields)}))
    return rows


def need(row, key, where):
    value = row.get(key, "")
    if not value:
        raise Refused(f"{where}.{key}: missing")
    return value


def positive(value, where):
    if not value.isdigit() or int(value) == 0:
        raise Refused(f"{where}: expected a whole number above zero")
    return int(value)


def read_clients(path):
    clients = {}
    for line, row in read_rows(path, ("cell", "name", "base"), ("cash", "sensitive")):
        where = f"{path}:{line}"
        cell = positive(need(row, "cell", where), f"{where}.cell")
        if cell in clients:
            raise Refused(f"{where}.cell: this cell is used twice")
        client = {
            "cell": cell,
            "name": need(row, "name", where),
            "base": need(row, "base", where),
        }
        if row.get("sensitive"):
            client["sensitive"] = [row["sensitive"]]
        if row.get("cash"):
            client["cash"] = {client["base"]: row["cash"]}
        clients[cell] = client
    if not clients:
        raise Refused(f"{path}: an office has at least one client")
    return clients


def read_instruments(path):
    instruments = {}
    issuers = {}
    isins = set()
    required = ("id", "isin", "name", "currency", "price", "issuer", "issuer_name")
    optional = ("withholding", "issuer_country", "issuer_sector")
    for line, row in read_rows(path, required, optional):
        where = f"{path}:{line}"
        ident = positive(need(row, "id", where), f"{where}.id")
        if ident in instruments:
            raise Refused(f"{where}.id: this id is used twice")
        isin = need(row, "isin", where)
        if isin in isins:
            raise Refused(f"{where}.isin: this ISIN is listed twice")
        issuer_id = positive(need(row, "issuer", where), f"{where}.issuer")
        issuer = {"id": issuer_id, "name": need(row, "issuer_name", where)}
        for column, key in (("issuer_country", "country"), ("issuer_sector", "sector")):
            if row.get(column):
                issuer[key] = row[column]
        if issuer_id in issuers and issuers[issuer_id] != issuer:
            raise Refused(f"{where}.issuer: issuer {issuer_id} differs from its first line")
        issuers[issuer_id] = issuer
        instrument = {
            "id": ident,
            "isin": isin,
            "name": need(row, "name", where),
            "price": need(row, "price", where),
            "currency": need(row, "currency", where),
        }
        if row.get("withholding"):
            instrument["withholding"] = row["withholding"]
        instrument["issuer"] = issuer_id
        instruments[ident] = instrument
        isins.add(isin)
    return instruments, issuers


def read_holdings(path, clients, instruments):
    by_isin = {instrument["isin"]: ident for ident, instrument in instruments.items()}
    holdings = {cell: [] for cell in clients}
    seen = set()
    for line, row in read_rows(path, ("cell", "isin", "units", "cost")):
        where = f"{path}:{line}"
        cell = positive(need(row, "cell", where), f"{where}.cell")
        if cell not in clients:
            raise Refused(f"{where}.cell: not a client in the clients file")
        isin = need(row, "isin", where)
        if isin not in by_isin:
            raise Refused(f"{where}.isin: not an instrument in the instruments file")
        if (cell, isin) in seen:
            raise Refused(f"{where}.isin: held twice for this client")
        seen.add((cell, isin))
        holdings[cell].append(
            {
                "isin": isin,
                "units": need(row, "units", where),
                "cost": need(row, "cost", where),
            }
        )
    return holdings


def read_fx(pairs):
    rates = []
    seen = set()
    for source, target, rate in pairs:
        if (source, target) in seen:
            raise Refused(f"--fx {source}={target}: this pair has a rate already")
        seen.add((source, target))
        rates.append({"from": source, "to": target, "rate": rate})
    return rates


def build(args):
    clients = read_clients(args.clients)
    instruments, issuers = read_instruments(args.instruments)
    holdings = read_holdings(args.holdings, clients, instruments)
    for cell, lines in holdings.items():
        if lines:
            clients[cell]["holdings"] = lines
    return {
        "laicai_office": 1,
        "as_of": args.as_of,
        "fx": read_fx(args.fx),
        "issuers": [issuers[ident] for ident in sorted(issuers)],
        "instruments": [instruments[ident] for ident in sorted(instruments)],
        "clients": [clients[cell] for cell in sorted(clients)],
    }


def main():
    parser = argparse.ArgumentParser(
        description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter
    )
    parser.add_argument(
        "--as-of",
        required=True,
        type=date_arg,
        help="the day the office opens and its prices are for (yyyy-mm-dd)",
    )
    parser.add_argument(
        "--fx",
        action="append",
        default=[],
        type=fx_arg,
        metavar="CURRENCY=CURRENCY:RATE",
        help="an exchange rate between two currencies, one option for each pair (e.g. USD=EUR:0.92)",
    )
    parser.add_argument("-o", "--output", help="write the office here instead of standard output")
    parser.add_argument("clients", help="clients CSV")
    parser.add_argument("instruments", help="instruments CSV")
    parser.add_argument("holdings", help="holdings CSV")
    args = parser.parse_args()
    try:
        office = build(args)
        text = json.dumps(office, indent=1, ensure_ascii=False) + "\n"
        if args.output:
            with open(args.output, "w", encoding="utf-8", newline="\n") as file:
                file.write(text)
        else:
            sys.stdout.write(text)
    except (Refused, OSError) as why:
        parser.exit(1, f"{parser.prog}: {why}\n")


if __name__ == "__main__":
    main()
