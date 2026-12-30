#!/usr/bin/env python3
"""Draws the picture at the top of the README from docs/bench/glance.json.

    scripts/glance.py

One row a field: laicai against the fastest of the others raced there. Each
row of glance.json says where its figure comes from. Standard library only.
"""

import json
import math
import pathlib

from logos import mark

HERE = pathlib.Path(__file__).resolve().parent.parent / "docs" / "bench"
INK, MUTED, PAPER, RULE, OURS = "#2B2724", "#6F6A63", "#F6F3EC", "#E2DCCF", "#B8693F"
LEFT, RIGHT, TOP, STEP = 312.0, 624.0, 92.0, 44.0


def main():
    glance = json.loads((HERE / "glance.json").read_text())
    rows = glance["rows"]
    most = math.log(max(row["times"] for row in rows) * 1.05)
    x = lambda times: LEFT + math.log(times) / most * (RIGHT - LEFT)
    bottom = TOP + STEP * len(rows)
    height = bottom + 34
    said = "; ".join(f"{row['what']}, {row['times']:g} times {row['against']}" for row in rows)
    out = [
        f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 720 {height:.0f}" font-family="\'Source Serif 4\', \'Iowan Old Style\', Georgia, serif" role="img" aria-label="{glance["title"]}. {said}.">',
        f'<rect width="720" height="{height:.0f}" rx="6" fill="{PAPER}"/>',
        f'<text x="24" y="32" font-size="18" font-weight="600" fill="{INK}">{glance["title"]}</text>',
        f'<text x="24" y="53" font-size="12.5" fill="{MUTED}">{glance["under"]}</text>',
    ]
    for tick in (1, 2, 5, 10, 20):
        if tick > max(row["times"] for row in rows):
            continue
        out.append(f'<line x1="{x(tick):.1f}" y1="{TOP - 8:.1f}" x2="{x(tick):.1f}" y2="{bottom:.1f}" stroke="{INK if tick == 1 else RULE}" stroke-width="1"/>')
        out.append(f'<text x="{x(tick):.1f}" y="{bottom + 18:.1f}" font-size="12" fill="{MUTED}" text-anchor="middle">{tick}×</text>')
    out.append(f'<text x="{x(1):.1f}" y="{TOP - 15:.1f}" font-size="11.5" font-style="italic" fill="{MUTED}" text-anchor="middle">the other engine</text>')
    for i, row in enumerate(rows):
        y = TOP + STEP * i + STEP / 2
        at = x(row["times"])
        out.append(f'<text x="24" y="{y - 2:.1f}" font-size="14" font-weight="600" fill="{INK}">{row["what"]}</text>')
        # The mark leads its own line. Beside the text it would depend on how wide the reader's font is.
        theirs = mark(row["against"], 24, y + 4.5, 14)
        out.append(theirs)
        out.append(f'<text x="{42 if theirs else 24}" y="{y + 15:.1f}" font-size="11.5" fill="{MUTED}">against {row["against"]}</text>')
        out.append(f'<line x1="{x(1):.1f}" y1="{y:.1f}" x2="{at:.1f}" y2="{y:.1f}" stroke="{OURS}" stroke-width="7" stroke-linecap="butt"/>')
        out.append(f'<circle cx="{at:.1f}" cy="{y:.1f}" r="7" fill="{OURS}" stroke="{PAPER}" stroke-width="2"/>')
        out.append(f'<text x="{max(at, x(1)) + 14:.1f}" y="{y + 5:.1f}" font-size="16" font-weight="600" fill="{INK}" stroke="{PAPER}" stroke-width="5" paint-order="stroke">{row["times"]:g}×</text>')
    out.append("</svg>")
    (HERE / "glance.svg").write_text("\n".join(filter(None, out)) + "\n")


if __name__ == "__main__":
    main()
