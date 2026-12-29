#!/usr/bin/env python3
"""How fair the prices are, and what the frozen rules made: docs/bench/odds-fair.svg.

    chart.py        draws from docs/bench/odds-prices.csv and odds.txt
"""
import csv, os, re
OUT = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "..", "docs", "bench")
INK, SOFT, GRID, PAPER, DARK, LIGHT = "#2B2724", "#6F6A63", "#E2DCCF", "#F6F3EC", "#5A2E17", "#B8693F"

def rules():
    part, got = None, {}
    for l in open(f"{OUT}/odds.txt"):
        if l.startswith("design"): part = "design"
        elif l.startswith("HELD OUT"): part = "held"
        elif l.startswith("December"): part = None
        m = re.match(r"(.+?)\s+fills\s+\d+ markets\s+\d+\s+(-?[\d.]+) c/share \[\s*(-?[\d.]+),\s*(-?[\d.]+)\]", l)
        if m and part: got.setdefault(m[1].strip(), {})[part] = tuple(float(m[i]) for i in (2, 3, 4))
    return got

def draw():
    R = list(csv.DictReader(open(f"{OUT}/odds-prices.csv"))); W, H, L, RT = 720, 580, 64, 20
    title = "Prices that are fair"; sub = "Polymarket, every resolved market: 395 million trades from 3 April to 30 September 2026"
    alt = f"{title}. At every price from 1 to 99 cents, people who bought at the price shown were within a cent and a half a share of even. Five rules chosen on those months made 0.9 to 2.3 cents a share there, and on October and November none can be told from nothing."
    s = [f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {W} {H}" font-family="\'Source Serif 4\', \'Iowan Old Style\', Georgia, serif" role="img" aria-label="{alt}">',
         f'<rect width="{W}" height="{H}" rx="6" fill="{PAPER}"/>', f'<text x="24" y="32" font-size="18" font-weight="600" fill="{INK}">{title}</text>', f'<text x="24" y="52" font-size="12.5" fill="{SOFT}">{sub}</text>']
    top, height, lo, hi = 96, 150, -4, 4
    y = lambda v: top + height * (1 - (min(max(v, lo), hi) - lo) / (hi - lo)); x = lambda c: L + (W - L - RT) * (c - .5) / 99
    s.append(f'<text x="24" y="{top - 12}" font-size="12.5" fill="{INK}">What the buyer of a share made, in cents a share before fees, by the price paid</text>')
    for t in (-4, -2, 0, 2, 4):
        s.append(f'<line x1="{L}" y1="{y(t):.1f}" x2="{W - RT}" y2="{y(t):.1f}" stroke="{INK if t == 0 else GRID}" stroke-width="1"/>')
        s.append(f'<text x="{L - 8}" y="{y(t) + 4:.1f}" font-size="11.5" fill="{SOFT}" text-anchor="end">{t:+d}</text>'.replace("+0", "0"))
    for r in R: s.append(f'<circle cx="{x(int(r["cents"])):.1f}" cy="{y(float(r["before"])):.1f}" r="2.6" fill="{DARK}"/>')
    for c in (1, 25, 50, 75, 99): s.append(f'<text x="{x(c):.1f}" y="{top + height + 16}" font-size="11.5" fill="{SOFT}" text-anchor="middle">{c} c</text>')
    G = rules(); top2 = 318; lo, hi = -20, 8; xr = lambda v: 300 + (W - RT - 300) * (min(max(v, lo), hi) - lo) / (hi - lo)
    s.append(f'<text x="24" y="{top2 - 20}" font-size="12.5" fill="{INK}">Five rules chosen on those months: cents a share where they were chosen, and on October and November</text>')
    for t in (-20, -10, 0):
        s.append(f'<line x1="{xr(t):.1f}" y1="{top2 - 8}" x2="{xr(t):.1f}" y2="{top2 + 38 * len(G) - 6}" stroke="{INK if t == 0 else GRID}" stroke-width="1"/>')
        s.append(f'<text x="{xr(t):.1f}" y="{top2 + 38 * len(G) + 10}" font-size="11.5" fill="{SOFT}" text-anchor="middle">{t}</text>')
    for i, (name, g) in enumerate(G.items()):
        yy = top2 + 38 * i + 8; words = name.replace("take 90-98", "Buy at 90 to 98 cents").replace("rest against buyers of 2-10", "Sell at 2 to 10 cents").split(", ")
        s.append(f'<text x="24" y="{yy + 2}" font-size="12" fill="{INK}">{words[0]},</text><text x="24" y="{yy + 16}" font-size="12" fill="{SOFT}">{words[1]}</text>')
        for k, (part, col) in enumerate((("design", DARK), ("held", LIGHT))):
            m, a, b = g[part]; yb = yy - 2 + 13 * k
            s.append(f'<line x1="{xr(a):.1f}" y1="{yb}" x2="{xr(b):.1f}" y2="{yb}" stroke="{col}" stroke-width="2"/><circle cx="{xr(m):.1f}" cy="{yb}" r="4" fill="{col}"/>')
    s.append(f'<circle cx="304" cy="{H - 34}" r="4" fill="{DARK}"/><text x="314" y="{H - 30}" font-size="11.5" fill="{SOFT}">April to September, where chosen</text><circle cx="520" cy="{H - 34}" r="4" fill="{LIGHT}"/><text x="530" y="{H - 30}" font-size="11.5" fill="{SOFT}">October and November</text>')
    s.append(f'<text x="{W - RT}" y="{H - 10}" font-size="11.5" fill="{SOFT}" text-anchor="end">the lines are the range that 99 of 100 redrawings of the markets give; fills counted up to 100 shares; no order was sent</text>')
    open(f"{OUT}/odds-fair.svg", "w").write("\n".join(s + ["</svg>"]) + "\n")

if __name__ == "__main__": draw()
