#!/usr/bin/env python3
"""Puts the marks in assets/logos where pictures need them.

    scripts/logos.py

draws docs/bench/company.svg: who laicai was raced against, and whose data
it was raced on. The other pictures take a mark with `mark`. A name without
a file in assets/logos is set in type: its owner asks that the mark not be
used without permission, or has none (assets/logos/README.md says which).
Standard library only.
"""

import pathlib
import re

ROOT = pathlib.Path(__file__).resolve().parent.parent
INK, MUTED, PAPER, RULE = "#2B2724", "#6F6A63", "#F6F3EC", "#E2DCCF"
SERIF = "'Source Serif 4', 'Iowan Old Style', Georgia, serif"

# Four to a row, and in each column either every name has a mark or none has;
# an empty name leaves its place empty.
RACED = ["TigerBeetle", "PostgreSQL", "exchange-core", "lobster",
         "SQLite", "DuckDB", "OR-tools", "orderbook-rs",
         "SciPy", "LEMON", "Snap ML", "JaxMARL-HFT",
         "vectorbt", "NautilusTrader", "bt", "backtrader",
         "", "tidelock", "unjam", "gridlock",
         "", "CppTrader", "Liquibook", "matchcore",
         "", "CoralME", "orderbook in Go"]
# Marks that are a word say the name themselves: (file, the part of its box that is drawn, its shape).
WORDS = {"Zenodo": ("zenodo", "0 7.8 24 8.4", 24 / 8.4)}
DATA = ["Polymarket", "Ethereum", "Kalshi", "AWS Open Data",
        "Hyperliquid", "XRP Ledger", "SEC filings", "IBM AMLworld",
        "Hugging Face", "Zenodo", "BIS", "Elliptic",
        "Binance", "CME futures"]
FILES = {"TigerBeetle": "tigerbeetle", "SQLite": "sqlite", "SciPy": "scipy", "Polymarket": "polymarket",
         "Hyperliquid": "hyperliquid", "Ethereum": "ethereum", "XRP Ledger": "xrp", "Hugging Face": "huggingface",
         "vectorbt": "vectorbt", "Binance": "binance"}


# Its owner asks for the sign wherever the mark is shown.
SIGNED = {"Hyperliquid": "Hyperliquid™"}


def mark(name, x, y, size):
    """The mark of `name`, `size` across with its corner at x, y; nothing where there is none."""
    if name not in FILES:
        return ""
    file = FILES[name]
    svg = (ROOT / "assets" / "logos" / f"{file}.svg").read_text()
    opening, inside = re.search(r"<svg([^>]*)>(.*)</svg>", svg, re.S).groups()
    box = re.search(r'viewBox="([^"]*)"', opening)[1]
    fill = re.search(r'fill="([^"]*)"', opening)
    # Several marks share one picture, so what one calls "a" must not be another's.
    inside = re.sub(r'id="([^"]*)"', rf'id="{file}-\1"', inside)
    inside = re.sub(r"url\(#([^)]*)\)", rf"url(#{file}-\1)", inside)
    inside = re.sub(r'href="#([^"]*)"', rf'href="#{file}-\1"', inside)
    painted = f' fill="{fill[1]}"' if fill else ""
    return f'<svg x="{x:.1f}" y="{y:.1f}" width="{size}" height="{size}" viewBox="{box}"{painted}>{inside.strip()}</svg>'


def word(name, x, y, height):
    file, box, shape = WORDS[name]
    drawn = (ROOT / "assets" / "logos" / f"{file}.svg").read_text()
    path, fill = re.search(r"<path.*?/>", drawn)[0], re.search(r'fill="([^"]*)"', drawn)[1]
    return f'<svg x="{x}" y="{y}" width="{height * shape:.1f}" height="{height}" viewBox="{box}" fill="{fill}">{path}</svg>'


def main():
    columns, step, size = 4, 44, 24
    out, y = [], 0
    for title, names in (("Raced against", RACED), ("On data from", DATA)):
        out.append(f'<text x="28" y="{y + 38}" font-size="15" font-style="italic" fill="{MUTED}">{title}</text>')
        for i, name in enumerate(names):
            if not name:
                continue
            left, top = 28 + 168 * (i % columns), y + 54 + step * (i // columns)
            if name in WORDS:
                out.append(word(name, left, top + 2, 20))
                continue
            out.append(mark(name, left, top, size))
            at = left + size + 9 if name in FILES else left
            out.append(f'<text x="{at}" y="{top + 18}" font-size="17.5" fill="{INK}">{SIGNED.get(name, name)}</text>')
        y += 54 + step * -(-len(names) // columns)
        if names is RACED:
            out.append(f'<line x1="28" y1="{y + 6}" x2="692" y2="{y + 6}" stroke="{RULE}"/>')
            y += 6
    height = y + 10
    said = f"Raced against {', '.join(filter(None, RACED))}. On data from {', '.join(DATA)}."
    head = f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 720 {height}" font-family="{SERIF}" role="img" aria-label="{said}">'
    paper = f'<rect width="720" height="{height}" rx="6" fill="{PAPER}"/>'
    (ROOT / "docs" / "bench" / "company.svg").write_text("\n".join([head, paper, *filter(None, out), "</svg>"]) + "\n")


if __name__ == "__main__":
    main()
