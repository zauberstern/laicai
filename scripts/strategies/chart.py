#!/usr/bin/env python3
"""The pictures of rule 08, from docs/bench/strategies: strategies-story.svg, strategies-winner.svg, strategies-edge.svg and strategies-rivals.svg."""
import csv, json, math, os, sys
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

def times():
    t = {a["program"]: a for a in map(json.loads, open(f"{IN}/rivals-times.txt")) if "program" in a}; nau = sorted(json.load(open(f"{IN}/rivals-nautilus.json")), key=lambda a: a["seconds"])[1]
    return {"laicai": t["laicai, coins held"], "NautilusTrader": nau, **{n: t[n] for n in ("vectorbt", "bt", "backtrader")}}

def story():
    sys.path.insert(0, os.path.join(os.path.dirname(os.path.abspath(__file__)), "..")); import logos
    W, H = 720, 716; R = list(csv.DictReader(open(f"{IN}/weekdays.csv"))); luck = load("luck")["rows"][6]; got = times(); ends = {n: a["ended"] for n, a in got.items()}
    t = [date(2022, 12, 31).toordinal()] + [min(date.fromisoformat(r[""][:10]), date(2026, 12, 24)).toordinal() for r in R]; ours = [1e4] + [1e4 * float(r["08 Sunday"]) for r in R]; coin = [1e4] + [1e4 * float(r["Bitcoin, bought and kept"]) for r in R]; lot = 1e4 * luck["middle"]
    s = page(W, H, "Ten thousand dollars that followed the buyers", "One strategy, played through four recorded years, and who had a part in it. No real money moved", f"Prices came from Binance through a record on Hugging Face. Every Sunday the strategy owned the ten coins bought hardest and bet against the ten bought least. laicai kept the account. 10,000 dollars became {ends['laicai']:,.0f}; the same money kept in Bitcoin became {coin[-1]:,.0f}, and coins drawn by lot left {lot:,.0f} in the middle case. It fell by {luck['fall']:.0%} on the way. Four other programs, NautilusTrader, vectorbt, bt and backtrader, came to between {min(ends.values()):,.0f} and {max(ends.values()):,.0f}.")
    top = 72; card = lambda x, w, n, title: [f'<rect x="{x}" y="{top}" width="{w}" height="176" rx="5" fill="#FFFDF8" stroke="{GRID}"/>', f'<circle cx="{x + 20}" cy="{top + 22}" r="10" fill="{DARK}"/>', T(x + 20, top + 26, n, 11.5, PAPER, MID + " " + BOLD), T(x + 37, top + 27, title, 14, INK, BOLD)]
    lines = lambda x, y, *w: [T(x, y + 16 * i, a, 11.5, INK) for i, a in enumerate(w)]; arrow = lambda x: f'<path d="M{x} {top + 82}l9 6l-9 6" fill="none" stroke="{LIGHT}" stroke-width="2.4" stroke-linecap="round" stroke-linejoin="round"/>'
    s += card(24, 176, 1, "Listen") + [logos.mark("Binance", 40, top + 44, 30), T(78, top + 64, "Binance", 14.5, INK)] + lines(40, top + 94, "the fifty busiest coins,", "every day, 2023 to 2026") + [logos.mark("Hugging Face", 40, top + 132, 20), T(66, top + 146, "kept on Hugging Face", 11.5)]
    s += [arrow(206)] + card(222, 266, 2, "Choose, every Sunday")
    for y, head, coins, c, up in ((44, "own the ten bought hardest", ("LTC", "SOL", "XMR", "ATOM", "TRX"), DARK, -1), (108, "bet against the ten bought least", ("ADA", "AVAX", "BCH", "LINK", "SAND"), LIGHT, 1)):
        a = top + y + 5; s += [f'<path d="M{238} {a + 3 * up * -1:.0f}l5 {7 * up}l5 {-7 * up}z" fill="{c}"/>', T(254, top + y + 9, head, 11.5, INK)]
        for i, n in enumerate(coins): s += [f'<circle cx="{252 + 38 * i}" cy="{top + y + 35}" r="16" fill="{c}"/>', T(252 + 38 * i, top + y + 38.5, n, 9.5 if len(n) < 4 else 8.4, PAPER, MID + " " + BOLD)]
        s.append(T(430, top + y + 39, "and five", 11.5))
    s += [arrow(494)] + card(510, 186, 3, "Keep the books") + [open(os.path.join(OUT, "..", "..", "assets", "brand", "mark.svg")).read().strip().replace("<svg ", f'<svg x="524" y="{top + 38}" width="40" height="40" ', 1), T(570, top + 65, "laicai", 17, INK, BOLD)] + lines(526, top + 98, "every gain, fee and payment", "is written down; an account", "that cannot cover its bets", "is closed")
    s.append(T(24, 280, "What the ten thousand became", 15, INK, BOLD)); a, b, x0, x1 = 300, 520, 66, 566; x = lambda d: x0 + (x1 - x0) * (d - t[0]) / (t[-1] - t[0]); y = lambda v: b - (b - a) * v / 260e3
    for v in (0, 50e3, 100e3, 150e3, 200e3, 250e3): s += [L(x0, y(v), x1, y(v), INK if v == 0 else GRID), T(x0 - 7, y(v) + 4, f"{v / 1e3:.0f},000" if v else "0", 11, SOFT, END)]
    for q in (2023, 2024, 2025, 2026): s.append(T(x(date(q, 7, 1).toordinal()), b + 17, q, 11.5, SOFT, MID))
    path = lambda v: " ".join(f"{x(d):.1f},{y(w):.1f}" for d, w in zip(t, v)); s += [f'<polygon points="{x0},{b} {path(ours)} {x1},{b}" fill="{PALE}" opacity=".45"/>', f'<polyline points="{path(coin)}" fill="none" stroke="{SOFT}" stroke-width="1.6"/>', f'<polyline points="{path(ours)}" fill="none" stroke="{DARK}" stroke-width="2.4" stroke-linejoin="round"/>', f'<circle cx="{x1}" cy="{y(ours[-1]):.1f}" r="4.5" fill="{DARK}"/>', f'<circle cx="{x1}" cy="{y(coin[-1]):.1f}" r="3.5" fill="{SOFT}"/>']
    s += [T(x1 + 12, y(ours[-1]) + 2, f"${ends['laicai']:,.0f}", 19, INK, BOLD), T(x1 + 12, y(ours[-1]) + 19, "following the buyers", 11.5), T(x1 + 12, y(coin[-1]) - 8, f"${coin[-1]:,.0f}", 14, INK, BOLD), T(x1 + 12, y(coin[-1]) + 6, "Bitcoin, kept", 11.5), T(x1 + 12, b + 1, f"${lot:,.0f}", 14, INK, BOLD), T(x1 + 12, b + 15, "coins drawn by lot,", 11.5), T(x1 + 12, b + 29, "the middle one", 11.5)]
    low = min(range(len(t)), key=lambda i: abs(t[i] - date(2026, 9, 7).toordinal())); s += [L(x(t[low]), y(ours[low]) + 7, x(t[low]), y(ours[low]) + 40, INK, 1), T(x(t[low]), y(ours[low]) + 55, f"down {luck['fall']:.0%}", 11.5, INK, MID + " " + BOLD), T(x(t[low]), y(ours[low]) + 70, "in one summer", 11.5, INK, MID)]   # its lowest day, in the ledger
    s.append(T(24, 578, "Four other programs, taught to count funding, say the same", 15, INK, BOLD))
    for i, n in enumerate(("NautilusTrader", "vectorbt", "bt", "backtrader")): u = 24 + 169.5 * i; m = n in logos.FILES; s += [f'<rect x="{u}" y="590" width="163" height="58" rx="5" fill="#FFFDF8" stroke="{GRID}"/>', logos.mark(n, u + 12, 599, 17), T(u + (35 if m else 12), 612, n, 13, INK), T(u + 12, 636, f"${ends[n]:,.0f}", 15, INK, BOLD), f'<path d="M{u + 138} 630l4 4.5l8-10" fill="none" stroke="{LIGHT}" stroke-width="2.4" stroke-linecap="round" stroke-linejoin="round"/>']
    s += [T(24, 676, "A replay of the past, chosen from 26 rules, of which two passed. It says nothing certain about tomorrow.", 12, INK), T(24, 698, "Names and marks belong to their owners, none of whom has endorsed this. Coins shown are part of the choice of 1 January 2023.", 11, SOFT)]; save("strategies-story.svg", [z for z in s if z])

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
    s += [L(x(bare), 192, x(bare), 218, INK, 1.4, 'stroke-dasharray="3 2"'), T(x(bare), 232, f"{money(bare)} if funding is left out", 11.5)]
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
    W, H = 720, 420; got = times(); names = tuple(got); secs = [a["seconds"] for a in got.values()]; ends = [a["ended"] for a in got.values()]
    rows = (("Ten thousand dollars became", *(f"{v:,.0f}" for v in ends)), ("Counts funding", "built in", "newer engine", "our add-on", "our add-on", "our add-on"), ("When the margin is gone", "closes, always", "closes, if told", "stays open", "stops below 0", "stays open"), ("Journal that refuses a flipped bit", "built in", "none found", "none found", "none found", "none found"), ("Sends live orders", "no", "yes", "no", "no", "yes"))
    good = (range(5), (0, 1), (0, 1), (0,), (1, 4)); s = page(W, H, "The same strategy in five programs", "Follow the buyers on Sundays, 2023 to 2026, funding counted. Dark: it does this", "; ".join(f"{r[0]}: " + ", ".join(f"{n} {v}" for n, v in zip(names, r[1:])) for r in rows) + ". Seconds for one account: " + ", ".join(f"{n} {v:.2f}" for n, v in zip(names, secs)) + "."); X = [222 + 97 * i for i in range(5)]
    s += [T(X[i] + 46, 86, n, 12, INK, MID + " " + (BOLD if i == 0 else "")) for i, n in enumerate(names)]
    for k, r in enumerate(rows):
        y = 98 + 34 * k; s.append(T(24, y + 19, r[0], 11.5, INK))
        for i, v in enumerate(r[1:]): on = i in good[k]; s += [f'<rect x="{X[i]}" y="{y}" width="93" height="30" rx="2" fill="{DARK if on else PALE}"/>', T(X[i] + 46.5, y + 19, v, 11, PAPER if on else INK, MID)]
    s.append(T(24, 296, "Seconds for one account, shorter is better", 13, INK, BOLD)); z = lambda v: 130 + 520 * v / 7
    for i, (n, v) in enumerate(zip(names, secs)): y = 306 + 16 * i; s += [T(122, y + 11, n, 11.5, INK, END), f'<rect x="130" y="{y}" width="{z(v) - 130:.1f}" height="12" rx="2" fill="{DARK if i == 0 else LIGHT}"/>', T(z(v) + 6, y + 11, f"{v:.2f}" + (", after 5 seconds of compiling" if n == "vectorbt" else ""), 11.5, INK)]
    s.append(T(W - 24, H - 10, "NautilusTrader: timed in its standard engine, where funding is our add-on too; no order was sent", 11.5, SOFT, END)); save("strategies-rivals.svg", s)

if __name__ == "__main__": story(); winner(); edge(); rivals()
