#!/usr/bin/env python3
"""The window, day by day: docs/bench/lag-days.csv and lag-window.svg.

    chart.py DIR        after judge.py DIR; with no DIR, draws from the csv
"""
import sys, os
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
OUT = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "..", "docs", "bench")
INK, SOFT, GRID, PAPER, DARK, LIGHT = "#2B2724", "#6F6A63", "#E2DCCF", "#F6F3EC", "#5A2E17", "#B8693F"

def days(D):
    from judge import able, money, pd
    d = pd.read_csv(f"{D}/moves.csv"); d = d[d.kind == "real"]; rows = []
    for day, g in d.groupby("day"):
        after = 110 if day >= "2026-12-19" else 160; x = able(g); c = money(x, after)[0]
        rows.append(dict(day=day, moves=len(g), answer_ms=round(g[g.age < 2000].answer.median()), matched_after_ms=after, orders=len(x), cents_an_order=round(c.mean(), 2)))
    pd.DataFrame(rows).to_csv(f"{OUT}/lag-days.csv", index=False)

def draw():
    import csv
    R = list(csv.DictReader(open(f"{OUT}/lag-days.csv"))); n = len(R); W, H, L, RT = 720, 430, 64, 20; step = (W - L - RT) / n
    x = lambda i: L + step * (i + .5); cut = next(i for i, r in enumerate(R) if r["day"] >= "2026-12-14"); gap = next(i for i, r in enumerate(R) if r["day"] >= "2026-12-10")
    title = "A window that closed"; sub = "Polymarket's five-minute Bitcoin markets, each recorded day from 17 October to 28 December 2026"
    alt = f"{title}. Until 13 December the quotes answered a move of Bitcoin after a median of 272 ms and an order sent at each move was 5.1 cents a share ahead after fees. Since 18 December they answer after 39 ms and the same order is 0.3 cents behind."
    s = [f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {W} {H}" font-family="\'Source Serif 4\', \'Iowan Old Style\', Georgia, serif" role="img" aria-label="{alt}">',
         f'<rect width="{W}" height="{H}" rx="6" fill="{PAPER}"/>', f'<text x="24" y="32" font-size="18" font-weight="600" fill="{INK}">{title}</text>', f'<text x="24" y="52" font-size="12.5" fill="{SOFT}">{sub}</text>']
    def panel(top, height, key, lo, hi, ticks, label, unit, bars):
        y = lambda v: top + height * (1 - (min(max(float(v), lo), hi) - lo) / (hi - lo))
        s.append(f'<text x="24" y="{top - 10}" font-size="12.5" fill="{INK}">{label}</text>')
        for t in ticks:
            s.append(f'<line x1="{L}" y1="{y(t):.1f}" x2="{W - RT}" y2="{y(t):.1f}" stroke="{INK if t == 0 and bars else GRID}" stroke-width="1"/>')
            s.append(f'<text x="{L - 8}" y="{y(t) + 4:.1f}" font-size="11.5" fill="{SOFT}" text-anchor="end">{t}{unit}</text>')
        for i, r in enumerate(R):
            v = float(r[key])
            if bars: a, b = sorted((y(0), y(v))); s.append(f'<rect x="{x(i) - step * .36:.1f}" y="{a:.1f}" width="{step * .72:.1f}" height="{max(b - a, .8):.1f}" fill="{DARK if v > 0 else LIGHT}"/>')
            else: s.append(f'<circle cx="{x(i):.1f}" cy="{y(v):.1f}" r="3.4" fill="{DARK if i < cut else LIGHT}"/>')
        return y
    panel(100, 110, "answer_ms", 0, 700, (0, 200, 400, 600), "How long the quotes took to answer a move of Bitcoin, the median of each day", " ms", False)
    panel(262, 120, "cents_an_order", -4, 28, (0, 8, 16, 24), "What an order sent at each move made, in cents a share after the fee, 30 s later", "", True)
    xc = L + step * cut; xg = L + step * gap
    s.append(f'<line x1="{xc:.1f}" y1="84" x2="{xc:.1f}" y2="388" stroke="{INK}" stroke-width="1" stroke-dasharray="3 3"/>')
    s.append(f'<text x="{xc + 6:.1f}" y="96" font-size="11.5" fill="{INK}">14 December: a new engine</text>')
    s.append(f'<line x1="{xg:.1f}" y1="212" x2="{xg:.1f}" y2="388" stroke="{GRID}" stroke-width="1"/>')
    for i, text in ((0, "17 Oct"), (gap - 1, "8 Nov"), (gap, "10 Dec"), (n - 1, "28 Dec")):
        s.append(f'<text x="{x(i):.1f}" y="402" font-size="11.5" fill="{SOFT}" text-anchor="{"end" if i in (gap - 1, n - 1) else "start"}">{text}</text>')
    s.append(f'<text x="{W - RT}" y="420" font-size="11.5" fill="{SOFT}" text-anchor="end">a replay of recorded days; no order was sent, and nothing was recorded from 9 November to 9 December</text>')
    open(f"{OUT}/lag-window.svg", "w").write("\n".join(s + ["</svg>"]) + "\n")

if __name__ == "__main__":
    if len(sys.argv) > 1: days(sys.argv[1])
    draw()
