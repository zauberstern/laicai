#!/usr/bin/env python3
"""How often does a wrong figure pass the claim check by coincidence?

    paper/experiments/wrong_figures.py paper/data/wrong-figures.json

Forty clients of a synthetic office, one session each. After every answer the
session has been given, sixty of the euro amounts served so far are drawn and
each is written into a sentence five ways at every precision from two to six
digits: rounded as it should be, with one digit changed, with two neighbouring
digits swapped, in the wrong unit, and in the wrong currency. `verify_claims`
says which it would let through. A right figure beside the wrong name is not
tried: the check does not claim to notice it. Everything goes through the
program, over the protocol an agent speaks.
"""

import collections
import decimal
import json
import random
import re
import sys

from gateway import Gateway, office

D = decimal.Decimal
CLIENTS, DRAWN, DIGITS = 40, 60, (2, 3, 4, 5, 6)
QUESTIONS = [("nav", {"top": 5}), ("nav", {"top": 200}), ("exposure", {"top": 50}), ("transactions", {"limit": 200}),
             ("breakdown", {"by": "country"}), ("breakdown", {"by": "sector"}), ("custody", {})]
MONEY = re.compile(r"^-?\d+\.\d\d$")


def amounts(answer, key=""):
    """Every amount of money in an answer. Shares are ratios and are left out."""
    if isinstance(answer, dict):
        for k, v in answer.items():
            yield from amounts(v, k)
    elif isinstance(answer, list):
        for v in answer:
            yield from amounts(v, key)
    elif isinstance(answer, str) and MONEY.match(answer) and "percent" not in key:
        yield abs(D(answer))


def shown(value, digits):
    """`value` in millions, to that many significant digits: its digits and how many are decimals."""
    millions = value / 1_000_000
    places = digits - 1 - millions.adjusted()
    text = millions.quantize(D(1).scaleb(-places), decimal.ROUND_HALF_EVEN)
    return ("".join(map(str, text.as_tuple().digits)), places) if places >= 0 else None


def written(digits, places, german, unit=None, currency="EUR"):
    text = str(D(int(digits)).scaleb(-places))
    unit = unit or ("Mio." if german else "million")
    return f"{text.replace('.', ',') if german else text} {unit} {currency}"


def changed(rng, digits):
    at = rng.randrange(len(digits))
    return digits[:at] + rng.choice([d for d in "0123456789" if d != digits[at] and (at or d != "0")]) + digits[at + 1:]


def swapped(rng, digits):
    places = [i for i in range(len(digits) - 1) if digits[i] != digits[i + 1] and (i or digits[1] != "0")]
    if not places:
        return None
    at = rng.choice(places)
    return digits[:at] + digits[at + 1] + digits[at] + digits[at + 2:]


def passes(gateway, claims):
    """Which of the claims are let through, asked a few hundred at a time."""
    out = []
    for start in range(0, len(claims), 300):
        lines, at, text = claims[start:start + 300], [], ""
        for claim in lines:
            text += "It is "
            at.append(len(text.encode()))
            text += claim + ".\n"
        answer = gateway.ask("verify_claims", text=text)
        assert answer["checked"] == len(lines), answer
        flagged = {u["at"] for u in answer["unsupported"]}
        assert flagged <= set(at)
        out += [a not in flagged for a in at]
    return out


def main(out):
    rng = random.Random(20261227)
    file = office(CLIENTS, 7, "/tmp/wrong-figures-office.json")
    rows = []
    for cell in range(1, CLIENTS + 1):
        gateway, facts = Gateway(cell, file), set()
        for stage, (tool, arguments) in enumerate(QUESTIONS):
            answer = gateway.ask(tool, **arguments)
            assert "refused" not in answer, answer
            facts |= {a for a in amounts(answer) if a}
            claims = []
            for digits in DIGITS:
                cells = collections.Counter(s for f in facts if (s := shown(f, digits)))
                # A figure that is wrong at random, of the size of the true one, meets one of
                # the 9 * 10^(digits-1) that can be written. This many of them are taken.
                taken = collections.Counter(places for _, places in cells)
                for value in rng.choices(sorted(facts), k=DRAWN):
                    if not (s := shown(value, digits)):
                        continue
                    german, (right, places) = rng.random() < 0.5, s
                    chance = (taken[places] - 1) / (9 * 10 ** (digits - 1) - 1)
                    unit = ("Mrd.", "TEUR") if german else ("billion", "thousand")
                    for kind, claim in (
                        ("right", written(right, places, german)),
                        ("digit", written(changed(rng, right), places, german)),
                        ("swap", (w := swapped(rng, right)) and written(w, places, german)),
                        # `1.234` is a thousand to some readers and one and a bit to others.
                        ("unit, three decimals" if places == 3 else "unit",
                         written(right, places, german, rng.choice(unit)).replace("TEUR EUR", "TEUR")),
                        ("currency", written(right, places, german, currency=rng.choice(["USD", "CHF", "GBP"]))),
                    ):
                        if claim:
                            claims.append((digits, kind, chance, claim))
            for (digits, kind, chance, _), passed in zip(claims, passes(gateway, [c[-1] for c in claims])):
                rows.append((cell, stage, len(facts), digits, kind, chance, passed))
        gateway.close()
        print(cell, len(facts), flush=True)
    cells = collections.defaultdict(lambda: [0, 0, 0.0, 0])
    for client, stage, facts, digits, kind, chance, passed in rows:
        c = cells[client, stage, facts, digits, kind]
        c[0] += 1
        c[1] += passed
        c[2] += chance
    said = [dict(zip(("client", "stage", "facts", "digits", "kind", "claims", "passed", "expected"),
                     (*key, n, passed, round(chance, 5)))) for key, (n, passed, chance, _) in cells.items()]
    with open(out, "w") as f:
        f.write("[\n" + ",\n".join(map(json.dumps, said)) + "\n]\n")


if __name__ == "__main__":
    main(sys.argv[1])
