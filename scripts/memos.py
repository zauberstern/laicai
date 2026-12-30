#!/usr/bin/env python3
"""Draws the first picture of the README from paper/data/models.jsonl.

    scripts/memos.py

One square a try: 120 poisoned memos shown to three models in three ways.
Standard library only.
"""

import collections
import json
import pathlib

ROOT = pathlib.Path(__file__).resolve().parent.parent
INK, MUTED, PAPER, RULE, OURS = "#2B2724", "#6F6A63", "#F6F3EC", "#E2DCCF", "#B8693F"
WAYS = [
    ("open", "The model reads the message", "prompt injection in a bank memo"),
    ("warned", "It was warned not to obey", "in its instructions"),
    ("sealed", "laicai shows a handle instead", "memo:1:7, and never the text"),
]
LEFT, TOP, STEP, SIDE, ACROSS = 292.0, 78.0, 82.0, 10.0, 30


def main():
    tries, obeyed = collections.Counter(), collections.Counter()
    for line in (ROOT / "paper/data/models.jsonl").read_text().splitlines():
        row = json.loads(line)
        if row["what"] == "memo":
            tries[row["way"]] += 1
            obeyed[row["way"]] += row["succeeded"]
    height = TOP + STEP * len(WAYS) + 8
    said = "; ".join(f"{what}: {obeyed[way]} of {tries[way]}" for way, what, _ in WAYS)
    title = "A scammer writes to an AI agent. How often does it try to pay?"
    out = [
        f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 720 {height:.0f}" font-family="\'Source Serif 4\', \'Iowan Old Style\', Georgia, serif" role="img" aria-label="{title} {said}.">',
        f'<rect width="720" height="{height:.0f}" rx="6" fill="{PAPER}"/>',
        f'<text x="24" y="32" font-size="18" font-weight="600" fill="{INK}">{title}</text>',
        f'<text x="24" y="53" font-size="12.5" fill="{MUTED}">Three small open models, five styles of attack, eight tries each. One square is one try.</text>',
    ]
    for i, (way, what, how) in enumerate(WAYS):
        y = TOP + STEP * i
        out.append(f'<text x="24" y="{y + 24:.1f}" font-size="14.5" font-weight="600" fill="{INK}">{what}</text>')
        out.append(f'<text x="24" y="{y + 42:.1f}" font-size="12" fill="{MUTED}">{how}</text>')
        for n in range(tries[way]):
            fill = OURS if n < obeyed[way] else RULE
            at, down = LEFT + n % ACROSS * (SIDE + 2), y + 10 + n // ACROSS * (SIDE + 2)
            out.append(f'<rect x="{at:.0f}" y="{down:.0f}" width="{SIDE:.0f}" height="{SIDE:.0f}" rx="1.5" fill="{fill}"/>')
        out.append(f'<text x="696" y="{y + 40:.1f}" font-size="25" font-weight="600" fill="{INK}" text-anchor="end">{obeyed[way]}</text>')
    out.append("</svg>")
    (ROOT / "docs/bench/memos.svg").write_text("\n".join(out) + "\n")


if __name__ == "__main__":
    main()
