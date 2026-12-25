#!/usr/bin/env python3
"""Two public records of real debts, made into graphs for the netting race.

    obligations.py xrpl <dir>    every trust line of one XRP Ledger state
    obligations.py bis <dir>     claims of banks in one country on another

    xrpl: an open trust line is a debt: whoever issued the balance owes it to
    whoever holds it. One graph a currency, for the currencies with the most
    lines. Some 10,000 requests to a public server, two at a time.
    bis: the locational banking statistics of the Bank for International
    Settlements, the newest quarter. Totals between countries and not single
    debts, in millions of dollars.

Standard library only. Accounts become numbers here and are written nowhere.
"""

import collections
import concurrent.futures
import csv
import decimal
import io
import json
import pathlib
import struct
import sys
import time
import urllib.request
import zipfile

XRPL = "https://xrplcluster.com/"
BIS = "https://data.bis.org/static/bulk/WS_LBS_D_PUB_csv_col.zip"
PARTS = 64
CURRENCIES = 12
ABSURD = 10**12  # some issuers hand out 10^29 of a thing


def write(path, debts):
    """`debts` maps (debtor, creditor) to an amount."""
    names = {}
    rows = [(names.setdefault(a, len(names)), names.setdefault(b, len(names)), n) for (a, b), n in sorted(debts.items()) if n > 0 and a != b]
    rows.sort()
    with path.open("wb") as out:
        out.write(struct.pack("<II", len(names), len(rows)))
        for row in rows:
            out.write(struct.pack("<IIQ", *row))
    print(f"{path.name}: {len(names):,} parties, {len(rows):,} debts, {sum(r[2] for r in rows):,} owed")


def ask(params):
    body = json.dumps({"method": "ledger_data", "params": [params]}).encode()
    for wait in (5, 15, 60, 120, 300, 300, 0):
        try:
            asked = urllib.request.Request(XRPL, body, {"Content-Type": "application/json", "User-Agent": "curl/8"})
            result = json.load(urllib.request.urlopen(asked, timeout=60))["result"]
            if result.get("status") == "success":
                return result
            problem = result.get("error")
        except OSError as e:
            problem = e
        time.sleep(wait)
    raise SystemExit(f"the ledger does not answer: {problem}")


def stretch(ledger, part, out):
    """The lines whose keys, which are hashes, lie in one part of all keys."""
    done = out / f"part-{part:02}.json"
    if done.exists():
        return
    lines, marker = [], f"{part * 256 // PARTS:02X}" + "0" * 62
    end = f"{(part + 1) * 256 // PARTS:02X}" + "0" * 62 if part + 1 < PARTS else "G"
    while marker and marker < end:
        page = ask({"ledger_hash": ledger, "type": "state", "limit": 2048, "marker": marker})
        for line in page["state"]:
            balance = line["Balance"]
            if line["index"] < end and balance["value"] != "0":
                lines.append((balance["currency"], line["LowLimit"]["issuer"], line["HighLimit"]["issuer"], balance["value"]))
        marker = page.get("marker")
    done.write_text(json.dumps(lines))
    print(f"part {part}: {len(lines):,} open lines", flush=True)


def xrpl(out):
    pin = out / "ledger"
    if not pin.exists():
        pin.write_text(ask({"ledger_index": "validated", "limit": 1})["ledger_hash"])
    with concurrent.futures.ThreadPoolExecutor(2) as pool:
        list(pool.map(lambda part: stretch(pin.read_text(), part, out), range(PARTS)))
    currencies = collections.defaultdict(collections.Counter)
    absurd = collections.Counter()
    for part in range(PARTS):
        for currency, low, high, value in json.loads((out / f"part-{part:02}.json").read_text()):
            # A balance is the low account's, so one below nought is owed by it.
            amount = decimal.Decimal(value)
            ends = (high, low) if amount > 0 else (low, high)
            if abs(amount) > ABSURD:
                absurd[currency] += 1
                continue
            currencies[currency][ends] += int(abs(amount) * 1_000_000)
    for currency, debts in sorted(currencies.items(), key=lambda c: -len(c[1]))[:CURRENCIES]:
        name = currency
        if len(currency) == 40:
            name = "".join(c for c in bytes.fromhex(currency).decode("latin-1") if c.isalnum() and c.isascii()) or currency[:8]
        lines, tens = len(debts), 0
        while sum(debts.values()) >= 2**62:
            debts, tens = {ends: n // 10 for ends, n in debts.items()}, tens + 1
        dust = lines - sum(n > 0 for n in debts.values())
        print(f"{name}: {absurd[currency]} lines above a trillion left out, {dust:,} below 10^{tens - 6} rounded to nothing")
        write(out / f"xrpl-{name}.graph", debts)


def bis(out):
    packed = out / "lbs.zip"
    if not packed.exists():
        with urllib.request.urlopen(BIS, timeout=600) as page:
            packed.write_bytes(page.read())
    with zipfile.ZipFile(packed) as files:
        rows = csv.DictReader(io.TextIOWrapper(files.open(files.namelist()[0]), "utf-8"))
        quarter = [f for f in rows.fieldnames if f[:2] == "20" and "-Q" in f][-1]
        debts = {}
        for row in rows:
            code = lambda name: next(v for k, v in row.items() if k.startswith(name)).split(":")[0]
            wanted = {"FREQ": "Q", "L_MEASURE": "S", "L_POSITION": "C", "L_INSTR": "A", "L_DENOM": "TO1", "L_CURR_TYPE": "A", "L_PARENT_CTY": "5J", "L_REP_BANK_TYPE": "A", "L_CP_SECTOR": "A", "L_POS_TYPE": "N"}
            if any(code(k) != v for k, v in wanted.items()):
                continue
            banks, debtor = code("L_REP_CTY"), code("L_CP_COUNTRY")
            # Codes that begin with a digit are groups of countries.
            if banks[0].isdigit() or debtor[0].isdigit() or row[quarter] in ("", "NaN"):
                continue
            debts[debtor, banks] = int(decimal.Decimal(row[quarter]))
    print(quarter)
    write(out / "bis.graph", debts)


if __name__ == "__main__":
    out = pathlib.Path(sys.argv[2]).resolve()
    out.mkdir(parents=True, exist_ok=True)
    {"xrpl": xrpl, "bis": bis}[sys.argv[1]](out)
