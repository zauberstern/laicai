#!/usr/bin/env python3
"""The two pictures, from docs/bench/strategies: strategies-kept.svg and strategies-ruin.svg."""
import csv, json, math, os
from datetime import date
from statistics import NormalDist
OUT = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "..", "docs", "bench"); IN = f"{OUT}/strategies"
INK, SOFT, GRID, PAPER, DARK, LIGHT = "#2B2724", "#6F6A63", "#E2DCCF", "#F6F3EC", "#5A2E17", "#B8693F"
T = lambda x, y, s, size=11.5, fill=SOFT, more="": f'<text x="{x:.1f}" y="{y:.1f}" font-size="{size}" fill="{fill}" {more}>{s}</text>'
L = lambda x1, y1, x2, y2, c=GRID, w=1, more="": f'<line x1="{x1:.1f}" y1="{y1:.1f}" x2="{x2:.1f}" y2="{y2:.1f}" stroke="{c}" stroke-width="{w}" {more}/>'
def page(W, H, title, sub, alt):
    return [f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {W} {H}" font-family="\'Source Serif 4\', \'Iowan Old Style\', Georgia, serif" role="img" aria-label="{title}. {alt}">', f'<rect width="{W}" height="{H}" rx="6" fill="{PAPER}"/>', T(24, 32, title, 18, INK, 'font-weight="600"'), T(24, 52, sub, 12.5)]
def save(name, s): open(f"{OUT}/{name}", "w").write("\n".join(s + ["</svg>"]) + "\n")

def kept():
    a, b = (json.load(open(f"{IN}/{n}.json"))["rules"] for n in ("design", "held-out")); W, top, row = 720, 112, 19; H = top + row * len(b) + 62
    sure = lambda o: max(-4.4, min(4.6, NormalDist().inv_cdf(min(max(1 - o["p"], 1e-9), 1 - 1e-9)))); x = lambda v: 300 + (v + 4.5) * 43.5; bar = NormalDist().inv_cdf(1 - .05 / 26)
    s = page(W, H, "What twenty-five strategies kept", "How far each gain beyond its market was from luck, in standard errors: when it was chosen, and on days kept back", "Of 26 judged on days nobody had looked at, two are past the line that allows for 26 tries: coins that rose for four weeks, and going with whoever is taking. Four others that were past it on the design years are not there any more.")
    s += [f'<rect x="{x(bar):.1f}" y="{top - 12}" width="{W - 24 - x(bar):.1f}" height="{row * len(b) + 6}" fill="#EADFCB"/>', T(W - 24, top - 18, "past luck, for the best of 26", 11.5, INK, 'text-anchor="end"')]
    for v in (-4, -2, 0, 2, 4): s += [L(x(v), top - 12, x(v), top + row * len(b) - 6, INK if v == 0 else GRID), T(x(v), top + row * len(b) + 9, f"{v:+d}" if v else "0", 11.5, SOFT, 'text-anchor="middle"')]
    for i, n in enumerate(sorted(b)):
        y = top + row * i; p, q = sure(a[n]), sure(b[n]); win = b[n]["passes"]; s.append(T(24, y + 4, n[3:], 12, INK, 'font-weight="600"' if win else ""))
        s += [L(x(p), y, x(q), y, LIGHT, 1.5, 'opacity=".55"'), f'<circle cx="{x(p):.1f}" cy="{y}" r="3.6" fill="{PAPER}" stroke="{LIGHT}" stroke-width="1.8"/>', f'<circle cx="{x(q):.1f}" cy="{y}" r="4.6" fill="{DARK}"/>']
    y = H - 30; s += [f'<circle cx="29" cy="{y - 4}" r="3.6" fill="{PAPER}" stroke="{LIGHT}" stroke-width="1.8"/>', T(40, y, "design years, to 2022"), f'<circle cx="184" cy="{y - 4}" r="4.6" fill="{DARK}"/>', T(195, y, "days kept back, 2023 to 2026"), T(W - 24, H - 10, "after costs; rules 23 and 24 were kept back from 2024, rule 25 for September 2026; no order was sent", 11.5, SOFT, 'text-anchor="end"')]
    save("strategies-kept.svg", s)

def ruin():
    R = list(csv.DictReader(open(f"{IN}/weekdays.csv"))); day = lambda r: date.fromisoformat(r[""][:10]).toordinal(); W, H = 720, 636; lo, hi = day(R[0]), day(R[-1])
    s = page(W, H, "One strategy, seven weekdays", "What a dollar became from 2023 to 2026, by the day of the week on which the strategy traded", "Coins that rose for four weeks: traded on Wednesday, Thursday or Friday the account is wiped out on 8 September 2025; on the other four days it ends with 3 to 39 times what it began with. Going with whoever is taking: all seven days live, with 13 to 62 times. Below, the Wednesday account in four programs: laicai closes it at nothing, bt stops at minus 166 thousand dollars, vectorbt and backtrader trade on below zero, and vectorbt ends with 423 thousand dollars.")
    top, h = 100, 210; y = lambda v: top + h * (1 - (math.log10(max(v, .1)) + 1) / 3)
    for k, (rule, name, x0) in enumerate((("02", "Coins that rose for four weeks", 56), ("08", "With whoever is taking", 400))):
        x = lambda t: x0 + 280 * (t - lo) / (hi - lo); s.append(T(x0, top - 16, name, 13, INK, 'font-weight="600"'))
        for v, n in ((.1, "0.1"), (1, "1"), (10, "10"), (100, "100")): s += [L(x0, y(v), x0 + 280, y(v), INK if v == 1 else GRID), T(x0 - 7, y(v) + 4, n, 11.5, SOFT, 'text-anchor="end"')]
        for q in range(2023, 2027): s.append(T(x(date(q, 7, 1).toordinal()), top + h + 17, q, 11.5, SOFT, 'text-anchor="middle"'))
        for c in [c for c in R[0] if c.startswith(rule)]:
            v = [(day(r), float(r[c])) for r in R if r[c]]; dead = next((i for i, (_, m) in enumerate(v) if m <= 0), None); live = v if dead is None else v[:dead]
            pts = [f"{x(t):.1f},{y(m):.1f}" for t, m in live] + ([f"{x(v[dead][0]):.1f},{y(.1):.1f}"] if dead else [])
            s.append(f'<polyline points="{" ".join(pts)}" fill="none" stroke="{DARK if dead else LIGHT}" stroke-width="{1.8 if dead else 1.4}" stroke-linejoin="round" opacity="{1 if dead else .8}"/>')
        if rule == "02": s += [f'<circle cx="{x(date(2025, 9, 8).toordinal()):.1f}" cy="{y(.1):.1f}" r="4.6" fill="{DARK}"/>', T(x(date(2025, 8, 1).toordinal()), y(.1) - 12, "Wednesday, Thursday, Friday: gone", 11.5, INK, 'text-anchor="end"')]
        else: s.append(T(x0 + 280, y(.1) - 12, "every weekday lives", 11.5, INK, 'text-anchor="end"'))
    P = list(csv.DictReader(open(f"{IN}/race-wednesday.csv"))); a, b = day(P[0]), day(P[-1]); t0, h0 = 394, 176; x = lambda t: 56 + 500 * (t - a) / (b - a); z = lambda v: t0 + h0 * (1 - (v / 1000 + 1000) / 2300)
    s.append(T(24, t0 - 22, "The Wednesday account in four programs, thousands of dollars. It began in 2023 with 1,000.", 13, INK, 'font-weight="600"'))
    for v in (-1000, -500, 0, 500, 1000): s += [L(56, z(v * 1000), 556, z(v * 1000), INK if v == 0 else GRID), T(49, z(v * 1000) + 4, f"{v:,}".replace("-", "−"), 11.5, SOFT, 'text-anchor="end"')]
    for m, n in ((date(2025, 9, 8), "8 Sep 2025"), (date(2026, 1, 1), "Jan 2026"), (date(2026, 7, 1), "Jul 2026")): s.append(T(x(m.toordinal()), t0 + h0 + 18, n, 11.5, SOFT, 'text-anchor="middle"'))
    for c, col, w, dash, said in (("vectorbt", LIGHT, 1.6, "", "vectorbt: 423, after −409"), ("backtrader", LIGHT, 1.6, "5 3", "backtrader: −452"), ("bt", SOFT, 1.6, "2 3", "bt: stopped at −166"), ("laicai", DARK, 2.6, "", "laicai: closed at 0")):
        s.append(f'<polyline points="{" ".join(f"{x(day(r)):.1f},{z(float(r[c])):.1f}" for r in P)}" fill="none" stroke="{col}" stroke-width="{w}" stroke-linejoin="round" stroke-dasharray="{dash or "none"}"/>'); s.append(T(564, z(float(P[-1][c])) + 4, said, 11.5, INK, 'font-weight="600"' if c == "laicai" else ""))
    s.append(T(W - 24, H - 10, "same closes, same weights, ten basis points a side; above with funding, below without; no order was sent", 11.5, SOFT, 'text-anchor="end"')); save("strategies-ruin.svg", s)

if __name__ == "__main__": kept(); ruin()
