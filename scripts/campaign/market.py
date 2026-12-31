"""`laicai market` against a second telling of the same rules, with the power cut.

The telling below is a list of orders and a table of purses, written from
docs/invariants/markets.md and docs/running/markets.md and not from the code.
A random day of orders, drawn before any is sent, goes to the binary in handfuls. At random moments the
process is killed, started again on the same journal and sent everything it had
not answered. At the end every answer, every purse and both queues have to be
what the telling says.
"""

import copy
import json
import random
import signal
import subprocess


def written(cents):
    return f"{cents // 100}.{cents % 100:02}"


# Above every number laicai gives out here.
UNTOLD = 10**12


class Told:
    def __init__(self, traders):
        self.has = {t["id"]: {"buy": round(float(t["cash"]) * 100), "sell": t["units"]} for t in traders}
        self.waiting = []  # [number, trader, side, price, left], oldest first
        self.keys = {}
        self.last = 0

    def free(self, trader, side):
        held = sum(o[4] * (o[3] if side == "buy" else 1) for o in self.waiting if o[1] == trader and o[2] == side)
        return self.has[trader][side] - held

    def queue(self, side):
        sign = -1 if side == "buy" else 1
        return sorted((o for o in self.waiting if o[2] == side), key=lambda o: (sign * o[3], o[0]))

    def shown(self, numbers=True):
        """What `--book` should print."""
        queue = lambda side: [
            {"order": o[0] if numbers else 0, "trader": o[1], "price": written(o[3]), "quantity": o[4]} for o in self.queue(side)
        ]
        purses = [
            {"id": t, "cash": written(has["buy"]), "cash_held": written(has["buy"] - self.free(t, "buy")),
             "units": str(has["sell"]), "units_held": str(has["sell"] - self.free(t, "sell"))}
            for t, has in self.has.items()
        ]
        return {"bids": queue("buy"), "asks": queue("sell"), "traders": purses}

    def cancel(self, ask):
        for o in self.waiting:
            if (o[0], o[1]) == (ask["order"], ask["trader"]):
                self.waiting.remove(o)
                return {"cancelled": o[0], "quantity": o[4]}
        return "refused"

    def place(self, ask, number):
        trader, side, left, price = ask["trader"], ask["side"], ask["quantity"], round(float(ask["price"]) * 100)
        kind = ask.get("kind", "limit")
        if trader not in self.has or left == 0 or price == 0:
            return "refused"
        if (trader, ask["key"]) in self.keys:
            return "refused"
        if self.free(trader, side) < left * (price if side == "buy" else 1):
            return "refused"
        met = [o for o in self.queue("sell" if side == "buy" else "buy") if (o[3] <= price if side == "buy" else o[3] >= price)]
        if kind == "post-only" and met:
            return "refused"
        trades, stopped = [], False
        for o in met:
            if left == 0:
                break
            if o[1] == trader:
                stopped = True
                break
            n = min(left, o[4])
            buyer, seller = (trader, o[1]) if side == "buy" else (o[1], trader)
            self.has[buyer]["buy"] -= n * o[3]
            self.has[seller]["buy"] += n * o[3]
            self.has[buyer]["sell"] += n
            self.has[seller]["sell"] -= n
            trades.append({"with": o[0], "price": written(o[3]), "quantity": n})
            o[4] -= n
            left -= n
        self.waiting = [o for o in self.waiting if o[4]]
        rests = left if kind != "immediate-or-cancel" and not stopped else 0
        if rests:
            self.waiting.append([number, trader, side, price, rests])
        self.keys[trader, ask["key"]] = number
        return {"order": number, "trades": trades, "resting": rests, "dropped": left - rests}


def ask(draw, told, key):
    """Something a trader might send, sensible or not. A cancel names the order
    by its trader and key, since the number is laicai's to give."""
    trader = draw.randint(1, 5)
    if draw.random() < 0.3 and told.waiting:
        some = draw.choice(told.waiting)
        owner = some[1] if draw.random() < 0.9 else trader
        named = next(k for k, number in told.keys.items() if number == some[0])
        return {"cancel": {"trader": owner, "of": named, "off": int(draw.random() < 0.05)}}
    side = draw.choice(["buy", "sell"])
    middle = 10_000 + (-1 if side == "buy" else 1) * draw.randint(-6, 12)
    order = {
        "trader": trader,
        "key": key if draw.random() < 0.97 else draw.randint(1, key),
        "side": side,
        "price": written(middle),
        "quantity": draw.choice([0, 1, 5, 40, 100, 900]) if draw.random() < 0.3 else draw.randint(1, 60),
    }
    if draw.random() < 0.3:
        order["kind"] = draw.choice(["immediate-or-cancel", "post-only", "limit"])
    return {"place": order}


def a_day(draw, traders, lines):
    """Handfuls of lines, each drawn from a book that never lost its power."""
    told, handfuls, number = Told(traders), [], 0
    while number < lines:
        handful = [ask(draw, told, number + n + 1) for n in range(draw.randint(1, 25))]
        for line in handful:
            number += 1
            if "place" in line:
                told.place(line["place"], number)
            else:
                told.cancel({"trader": line["cancel"]["trader"], "order": told.keys[line["cancel"]["of"]] + line["cancel"]["off"]})
        handfuls.append(handful)
    return handfuls


def numbered(line, told):
    """The same line with the number laicai gave the order. A kill can leave
    nobody knowing it; then the cancel names an order there never was."""
    if "place" in line:
        return line
    real = told.keys.get(line["cancel"]["of"])
    return {"cancel": {"trader": line["cancel"]["trader"], "order": real + line["cancel"]["off"] if real else 10**9}}


def as_it_was(told, unsure, shown):
    """After a kill: how many of the lines nobody answered had been done. The
    book has to be that of some first few of them, whole."""
    bare = {**shown, **{side: [{**o, "order": 0} for o in shown[side]] for side in ("bids", "asks")}}
    trials = [copy.deepcopy(told)]
    for done in range(len(unsure) + 1):
        for trial in trials:
            if trial.shown(numbers=False) != bare:
                continue
            real = [o["order"] for o in shown["bids"] + shown["asks"]]
            for o, number in zip(trial.queue("buy") + trial.queue("sell"), real):
                trial.keys = {k: number if n == o[0] else n for k, n in trial.keys.items()}
                o[0] = number
            # Of an order that is gone again nobody can say what number it had.
            trial.keys = {k: None if n and n > UNTOLD else n for k, n in trial.keys.items()}
            trial.last = max([told.last, *real])
            return trial, unsure[done:]
        if done == len(unsure):
            break
        line, after = unsure[done], []
        for trial in trials:
            if "place" in line:
                # Numbers nobody was told yet, in their sequence.
                trial.place(line["place"], UNTOLD + done + 1)
            elif trial.cancel(line["cancel"]) == "refused" and line["cancel"]["order"] > told.last:
                # A number guessed ahead: it may be any of these orders, or none.
                for o in trial.waiting:
                    if o[0] > UNTOLD and o[1] == line["cancel"]["trader"]:
                        other = copy.deepcopy(trial)
                        other.cancel({"trader": o[1], "order": o[0]})
                        after.append(other)
            after.append(trial)
        trials = after
    raise AssertionError(("no first few lines lead to this book", unsure, told.shown(), shown))


def one(laicai, room, seed, lines=300):
    draw = random.Random(seed)
    traders = [{"id": n, "name": f"Trader {n}", "cash": f"{draw.randint(0, 60_000)}.00", "units": draw.randint(0, 600)} for n in range(1, 5)]
    traders[0]["cash"] = "50000.00"
    venue, journal = room / "venue.json", room / "journal"
    venue.write_text(json.dumps({"laicai_venue": 1, "cell": 9, "currency": "EUR", "instrument": 7, "opened": "2026-01-05", "traders": traders}))
    command = [laicai, "market", "--venue", venue, "--journal", journal]
    # What is sent is the same for the same number. When the power goes is
    # drawn apart, and how far laicai got by then is the machine's to say.
    told, kills, day, fate = Told(traders), 0, a_day(draw, traders, lines), random.Random(seed + 1)

    def held(line, answer, unsure):
        """Holds one answer to the telling; says whether it had been done before the kill."""
        if "cancel" in line:
            kept = json.dumps(told.waiting)
            said = told.cancel(line["cancel"])
            if unsure and "refused" in answer and said != "refused":
                return True
            assert (said == "refused") == ("refused" in answer) and (said == "refused" or said == answer), (line, said, answer, kept)
            return False
        order = line["place"]
        key = (order["trader"], order["key"])
        known = told.keys.get(key)
        if unsure and "refused" in answer and key not in told.keys and "order" in answer:
            assert told.place(order, answer["order"]) != "refused", (line, answer)
            told.last = answer["order"]
            return True
        said = told.place(order, answer.get("order"))
        if said == "refused":
            assert "refused" in answer, (line, answer)
            assert known is None or order["quantity"] == 0 or answer.get("order") == known, (line, answer, known)
            return False
        assert answer.get("order", 0) > told.last, (line, answer)
        told.last = answer["order"]
        answer.pop("stopped", None)
        assert said == answer, (line, said, answer)
        return False

    def book():
        ran = subprocess.run([*command, "--book"], stdin=subprocess.DEVNULL, capture_output=True, text=True, check=True)
        shown = json.loads(ran.stdout.splitlines()[-1])
        shown.pop("state")
        return shown

    unsure = []
    while day or unsure:
        running = subprocess.Popen(command, stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True)
        life = fate.randint(1, 12)
        # Of what comes again after a kill, a first few may have been done and
        # have left no trace but their key.
        batch, may = unsure, bool(unsure)
        for turn in range(life):
            if not batch:
                if not day:
                    unsure = []
                    break
                batch = [numbered(line, told) for line in day.pop(0)]
            running.stdin.write("".join(json.dumps(line) + "\n" for line in batch))
            running.stdin.flush()
            dies = turn == life - 1 and fate.random() < 0.8
            wait_for = fate.randint(0, len(batch)) if dies else len(batch)
            for line in batch[:wait_for]:
                text = running.stdout.readline()
                assert text, running.stderr.read()
                before = held(line, json.loads(text), may)
                sure_refusal = "refused" in json.loads(text) and not before
                may = may and (before or sure_refusal)
            if dies:
                running.send_signal(signal.SIGKILL)
                kills += 1
                # Whatever was printed was done, read or not.
                rest = [line for line in running.stdout.read().split("\n")[:-1]]
                for line, text in zip(batch[wait_for:], rest):
                    before = held(line, json.loads(text), may)
                    may = may and (before or "refused" in json.loads(text))
                running.wait()
                told, unsure = as_it_was(told, batch[wait_for + len(rest) :], book())
                break
            batch, may = [], False
        else:
            unsure = []
        running.stdin.close()
        running.stdin = None
        assert running.wait() in (0, -9), running.stderr.read()
    assert told.shown() == book()
    subprocess.run([laicai, "check-journal", journal], check=True, capture_output=True)
    return kills
