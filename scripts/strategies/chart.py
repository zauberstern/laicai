#!/usr/bin/env python3
"""The pictures of rule 08, from docs/bench/strategies: strategies-winner.svg, strategies-edge.svg and strategies-rivals.svg."""
import csv, json, math, os
from datetime import date
OUT = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "..", "docs", "bench"); IN = f"{OUT}/strategies"
INK, SOFT, GRID, PAPER, DARK, LIGHT, PALE = "#2B2724", "#6F6A63", "#E2DCCF", "#F6F3EC", "#5A2E17", "#B8693F", "#DDBFA6"
WEEK = "Monday Tuesday Wednesday Thursday Friday Saturday Sunday".split(); END, BOLD = 'text-anchor="end"', 'font-weight="600"'; MID = 'text-anchor="middle"'
T = lambda x, y, s, size=11.5, fill=SOFT, more="": f'<text x="{x:.1f}" y="{y:.1f}" font-size="{size}" fill="{fill}" {more}>{s}</text>'
L = lambda x1, y1, x2, y2, c=GRID, w=1, more="": f'<line x1="{x1:.1f}" y1="{y1:.1f}" x2="{x2:.1f}" y2="{y2:.1f}" stroke="{c}" stroke-width="{w}" {more}/>'
def page(W, H, title, sub, alt):
    return [f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {W} {H}" font-family="\'Source Serif 4\', \'Iowan Old Style\', Georgia, serif" role="img" aria-label="{title}. {alt}">', f'<rect width="{W}" height="{H}" rx="6" fill="{PAPER}"/>', T(24, 32, title, 18, INK, BOLD), T(24, 52, sub, 12.5)]
def save(name, s): open(f"{OUT}/{name}", "w").write("\n".join(s + ["</svg>"]) + "\n")
load = lambda n: json.load(open(f"{IN}/winner-{n}.json"))

def winner():
    W, H = 720, 412; top, h = 108, 230; luck = load("luck")["rows"]; rich = sum(r["as_rich"] for r in luck)
    s = page(W, H, "Follow the buyers", "Every week, own the ten coins buyers were taking most and be short the ten they took least, 2023 to 2026", f"A dollar became 13 to 62 dollars, on whichever weekday it traded. Of 7,000 accounts that drew their coins by lot, {rich} ended with as much.")
    R = list(csv.DictReader(open(f"{IN}/weekdays.csv"))); t = [date.fromisoformat(r[""][:10]).toordinal() for r in R]; x = lambda d: 52 + 250 * (d - t[0]) / (t[-1] - t[0]); y = lambda v: top + h * (1 - (math.log10(v) + .5) / 2.5)
    s.append(T(24, 84, "What a dollar became, by weekday of trading", 13, INK, BOLD))
    for v in (1, 10, 100): s += [L(52, y(v), 302, y(v), INK if v == 1 else GRID), T(45, y(v) + 4, v, 11.5, SOFT, END)]
    for q in (2023, 2024, 2025, 2026): s.append(T(x(date(q, 7, 1).toordinal()), top + h + 18, q, 11.5, SOFT, MID))
    for d in WEEK: s.append(f'<polyline points="{" ".join(f"{x(a):.1f},{y(float(r["08 " + d])):.1f}" for a, r in zip(t, R))}" fill="none" stroke="{LIGHT}" stroke-width="1.4" stroke-linejoin="round" opacity=".8"/>')
    lots = list(csv.DictReader(open(f"{IN}/winner-luck.csv"))); z = lambda v: 424 + 250 * (max(math.log10(max(v, 1e-9)), -2) + 2) / 4; s.append(T(344, 84, "Beside 1,000 accounts a day that drew lots", 13, INK, BOLD)); row = h / 7
    for v, n in ((.01, "gone"), (.1, "0.1"), (1, "1"), (10, "10"), (100, "100")): s += [L(z(v), top - 6, z(v), top + h, INK if v == 1 else GRID), T(z(v), top + h + 18, n, 11.5, SOFT, MID)]
    for i, d in enumerate(WEEK):
        v = [float(r["times"]) for r in lots if int(r["weekday"]) == i]; base = top + row * i + row - 7; n = [0] * 41
        for a in v: n[min(40, int((max(math.log10(max(a, 1e-9)), -2) + 2) * 10))] += 1
        s += [f'<rect x="{424 + 6.25 * k + .5:.1f}" y="{base - m / 6.5:.1f}" width="5.2" height="{m / 6.5:.1f}" fill="{PALE}"/>' for k, m in enumerate(n) if m and k]
        s.append(T(z(.01) + 4, base, n[0] or "", 11, SOFT)); m = luck[i]["times"]; s += [T(414, base, d, 11.5, INK, END), f'<circle cx="{z(m):.1f}" cy="{base - 5:.1f}" r="4.8" fill="{DARK}"/>']
    s += [f'<rect x="424" y="{H - 38}" width="9" height="9" fill="{PALE}"/>', T(438, H - 30, "lots, at no cost at all"), f'<circle cx="578" cy="{H - 33.5}" r="4.8" fill="{DARK}"/>', T(588, H - 30, "the rule, costs paid"), T(24, H - 30, f"{rich} of 7,000 lots ended with as much as the rule did.", 12, INK, BOLD), T(W - 24, H - 10, "one of 26 strategies tested; Binance futures by the day, funding counted; no order was sent", 11.5, SOFT, END)]
    save("strategies-winner.svg", s)

def edge():
    W, H = 720, 520; r = load("sums")[6]; lev = load("leverage"); money = lambda v: f"{v / 1e6:,.0f}"; get = {(a["program"], a["weekday"], a["level"]): a for a in lev}; bare = get["laicai, no funding", "Sunday", 1]["ended"] * 1e10; levels = sorted({a["level"] for a in lev})
    shut = sum(bool(get["laicai", d, l]["ruined"]) for d in WEEK for l in levels); under = sum(get["vectorbt", d, l]["least"] < 0 for d in WEEK for l in levels)
    s = page(W, H, "What laicai adds to it", "The rule picks the coins. The ledger says what that came to, and how far it can be pushed before the account is gone", f"The Sunday account began with 10,000 dollars: prices gave {money(r['prices'])}, funding {money(r['funding'])}, fees took {money(r['fees'])}, and it ended with {money(r['ended'])}. Without funding it would read {money(bare)}. Borrowing up to 1.5 times all seven weekday accounts live, at 4 times none does. laicai closes {shut} of 49 accounts; vectorbt closes none, though {under} of them had been below nothing.")
    s.append(T(24, 84, "Where the money came from: the Sunday account, in dollars", 13, INK, BOLD)); x = lambda v: 150 + 440 * v / 270e9; at = 0
    for i, (n, v) in enumerate((("began with", r["began"]), ("prices", r["prices"]), ("funding", r["funding"]), ("fees and slippage", -r["fees"]), ("ended with", r["ended"]))):
        y = 98 + 24 * i; a, b = (0, v) if i in (0, 4) else (at, at + v); at = b; s += [T(142, y + 13, n, 11.5, INK, END), f'<rect x="{x(min(a, b)):.1f}" y="{y}" width="{abs(x(b) - x(a)):.1f}" height="17" rx="2" fill="{DARK if i in (0, 4) else LIGHT if v > 0 else SOFT}"/>', T(x(max(a, b)) + 7, y + 13, ("−" if v < 0 else "+" if 0 < i < 4 else "") + money(abs(v)), 11.5, INK, BOLD if i == 4 else "")]
    s += [L(x(bare), 192, x(bare), 218, INK, 1.4, 'stroke-dasharray="3 2"'), T(x(bare), 232, f"{money(bare)} if funding is left out, as it was for the other three programs", 11.5)]
    s.append(T(24, 268, "How many times the account it can hold", 13, INK, BOLD)); X = {"laicai": 104, "vectorbt": 420}
    for p, x0 in X.items():
        s.append(T(x0, 292, {"laicai": "laicai, funding counted", "vectorbt": "vectorbt, as it comes, without funding"}[p], 12, INK))
        for k, l in enumerate(levels): s.append(T(x0 + 36 * k + 17, 310, f"{l}×", 11.5, SOFT, MID))
        for i, d in enumerate(WEEK):
            y = 318 + 21 * i
            if p == "laicai": s.append(T(96, y + 13, d, 11.5, INK, END))
            for k, l in enumerate(levels):
                a = get[p, d, l]; gone = bool(a["ruined"]) or a["least"] < 0; s.append(f'<rect x="{x0 + 36 * k}" y="{y}" width="34" height="18" rx="2" fill="{(DARK if p == "laicai" else PAPER) if gone else PALE}" stroke="{DARK if gone else PALE}" stroke-width="1"/>')
                if gone: s.append(T(x0 + 36 * k + 17, y + 13, "closed" if p == "laicai" else "&lt; 0", 10, PAPER if p == "laicai" else DARK, MID))
    s += [T(104, 484, f"closes {shut} of 49 when the margin is gone", 12, INK, BOLD), T(420, 484, f"closes none; {under} had been below nothing", 12, INK, BOLD), T(W - 24, H - 10, "same closes, same weights, ten basis points a side, 2023 to 2026; no order was sent", 11.5, SOFT, END)]
    save("strategies-edge.svg", s)

def rivals():
    import ast, re
    W, H = 720, 452; lev = load("leverage"); year = json.load(open(f"{IN}/rivals-2026.json")); lines = open(f"{IN}/rivals-times.txt").read().splitlines(); t = ast.literal_eval(lines[0]); nau = json.load(open(f"{IN}/rivals-nautilus.json")); got = {a["program"]: a["ended"] * 1e4 for a in lev if a["weekday"] == "Sunday" and a["level"] == 1}
    names = ("laicai", "NautilusTrader", "vectorbt", "bt", "backtrader"); secs = (t["laicai, coins held"][0], sorted(a["seconds"] for a in nau)[1], t["vectorbt, rust"][0], t["bt"][0], float(re.search(r"([\d.]+) seconds", lines[1])[1])); low = lambda p: sum(a["least"] < 0 for a in lev if a["program"] == p); under = sum(a["nautilus"]["least"] < 0 for a in year)
    rows = (("Ten thousand dollars became", f"{got['laicai']:,.0f}", f"{nau[0]['ended']:,.0f}", *(f"{got[n]:,.0f}" for n in names[2:])), ("Funding", "built in", "by our add-on", "left out", "left out", "left out"), ("When the margin is gone", "closes", "closes, if asked", "stays open", "stops below 0", "stays open"), ("Accounts seen below nothing", "0 of 49", f"{under} of 49", f"{low('vectorbt')} of 49", f"{low('bt')} of 7", f"{low('backtrader')} of 7"), ("Journal that refuses a flipped bit", "yes", "none found", "none found", "none found", "none found"), ("Sends live orders", "no", "yes", "no", "no", "yes"))
    good = ((0, 1), (0, 1), (0, 1), (0,), (0,), (1, 4)); s = page(W, H, "The same strategy in five programs", "Follow the buyers on Sundays, 2023 to 2026. Dark is the better answer", "; ".join(f"{r[0]}: " + ", ".join(f"{n} {v}" for n, v in zip(names, r[1:])) for r in rows) + ". Seconds for one account: " + ", ".join(f"{n} {v:.2f}" for n, v in zip(names, secs)) + "."); X = [222 + 97 * i for i in range(5)]
    s += [T(X[i] + 46, 86, n, 12, INK, MID + " " + (BOLD if i == 0 else "")) for i, n in enumerate(names)]
    for k, r in enumerate(rows):
        y = 98 + 34 * k; s.append(T(24, y + 19, r[0], 11.5, INK))
        for i, v in enumerate(r[1:]): on = i in good[k]; s += [f'<rect x="{X[i]}" y="{y}" width="93" height="30" rx="2" fill="{DARK if on else PALE}"/>', T(X[i] + 46.5, y + 19, v, 11, PAPER if on else INK, MID)]
    s.append(T(24, 330, "Seconds for one account, shorter is better (logarithmic scale)", 13, INK, BOLD)); z = lambda v: 130 + 440 * (math.log10(v) + 1.3) / 2.7
    for i, (n, v) in enumerate(zip(names, secs)): y = 340 + 16 * i; s += [T(122, y + 11, n, 11.5, INK, END), f'<rect x="130" y="{y}" width="{z(v) - 130:.1f}" height="12" rx="2" fill="{DARK if i == 0 else LIGHT}"/>', T(z(v) + 6, y + 11, f"{v:.2f}", 11.5, INK)]
    s.append(T(W - 24, H - 10, "below nothing: 1 to 5 times borrowed; NautilusTrader on 2026 only, bt and backtrader on Sundays; no order was sent", 11.5, SOFT, END)); save("strategies-rivals.svg", s)

if __name__ == "__main__": winner(); edge(); rivals()
