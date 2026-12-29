#!/usr/bin/env python3
"""What the agents of the slow market made: docs/bench/gym-lag.svg, from docs/bench/gym-lag.csv."""
import csv, os
OUT = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "..", "docs", "bench")
INK, SOFT, GRID, PAPER, DARK, LIGHT = "#2B2724", "#6F6A63", "#E2DCCF", "#F6F3EC", "#5A2E17", "#B8693F"
NAMES = {"old": "The old engine: trained on 17 October to 1 November, judged on 10 to 13 December", "new": "The new engine: trained on 14 to 20 December, judged on 23 to 28 December"}

def draw():
    R = [r for r in csv.DictReader(open(f"{OUT}/gym-lag.csv")) if "gate" not in r["agent"]]; W, L, RT = 720, 250, 28
    lo = min(-0.1, min(float(r["lo"] if r["lo"] != "nan" else r["a_move"]) for r in R)); hi = max(0.1, max(float(r["hi"] if r["hi"] != "nan" else r["a_move"]) for r in R)); pad = (hi - lo) * .06; lo, hi = lo - pad, hi + pad
    x = lambda v: L + (W - L - RT) * (float(v) - lo) / (hi - lo); H = 96 + 34 * len(R) + 62 * 2
    title = "Agents in a slow market"; sub = "Dollars a game of 20 shares after fees, on days no agent had seen, where Bitcoin had just moved"
    say = "; ".join(f"{r['engine']} engine, {r['agent']}: {float(r['a_move']):+.2f}" for r in R)
    s = [f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {W} {H}" font-family="\'Source Serif 4\', \'Iowan Old Style\', Georgia, serif" role="img" aria-label="{title}. {say}.">',
         f'<rect width="{W}" height="{H}" rx="6" fill="{PAPER}"/>', f'<text x="24" y="32" font-size="18" font-weight="600" fill="{INK}">{title}</text>', f'<text x="24" y="52" font-size="12.5" fill="{SOFT}">{sub}</text>']
    y = 84
    for engine in ("old", "new"):
        rows = [r for r in R if r["engine"] == engine]
        if not rows: continue
        s.append(f'<text x="24" y="{y}" font-size="12.5" fill="{INK}">{NAMES[engine]}</text>'); top = y + 10
        s.append(f'<line x1="{x(0):.1f}" y1="{top}" x2="{x(0):.1f}" y2="{top + 34 * len(rows)}" stroke="{INK}" stroke-width="1"/>')
        for i, r in enumerate(rows):
            yy = top + 34 * i + 18; col = LIGHT if r["agent"] == "the rule" else DARK
            s.append(f'<text x="24" y="{yy + 4}" font-size="12" fill="{INK}">{r["agent"]}</text>')
            if r["lo"] != "nan": s.append(f'<line x1="{x(r["lo"]):.1f}" y1="{yy}" x2="{x(r["hi"]):.1f}" y2="{yy}" stroke="{col}" stroke-width="2"/>')
            s.append(f'<circle cx="{x(r["a_move"]):.1f}" cy="{yy}" r="4.5" fill="{col}"/>')
            s.append(f'<text x="{x(r["hi"] if r["hi"] != "nan" else r["a_move"]) + 8:.1f}" y="{yy + 4}" font-size="11.5" fill="{SOFT}">{float(r["a_move"]):+.2f}</text>')
        y = top + 34 * len(rows) + 40
    s.append(f'<text x="{W - RT}" y="{H - 12}" font-size="11.5" fill="{SOFT}" text-anchor="end">zero is doing nothing; lines are 95% ranges over days and networks; a replay, no order was sent</text>')
    open(f"{OUT}/gym-lag.svg", "w").write("\n".join(s + ["</svg>"]) + "\n")

if __name__ == "__main__": draw()
