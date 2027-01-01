"""A training ground on the books, for language models: questions about a
made-up client, laicai's own tools to find out, and a reward that nobody has
to be asked for (needs nothing beyond Python).

    desk = Desk()
    question = desk.reset(seed=7, way="largest")
    desk.exposure(top=1)
    desk.answer("The largest is Synthetic Bracken AG with 65.77%.")
    desk.get_reward()                                       # 1.0 or 0.0

A seed is an office and a question about it. The agent works through a
gateway of its own, `laicai serve`, which signs every answer it gives. The
reward is worked out from that signed log and from a second gateway on the
same office that the agent never talks to: all or nothing, so there is no
half of it to be had by doing half of what was asked.

`Desk` is what TRL's `environment_factory` takes: its methods are the tools,
and it scores itself. `laicai_gym.desk` serves the same through OpenEnv.
"""

import datetime
import inspect
import json
import os
import random
import re
import shutil
import subprocess
import tempfile
from decimal import Decimal

from .client import Refused, command

SECTORS = ("Industrials", "Financials", "Utilities", "Technology", "Health Care", "Energy")
COUNTRIES = ("DE", "FR", "NL", "CH", "US", "SE")
# No digits in a name: a figure in an answer is then always a figure.
NAMES = ("Alder", "Bracken", "Cedar", "Dogwood", "Elder", "Fennel", "Gorse", "Hazel", "Iris", "Juniper", "Kelp", "Larch",
         "Mallow", "Nettle", "Osier", "Poplar", "Quince", "Rowan", "Sorrel", "Tansy", "Umber", "Vetch", "Willow", "Yarrow")
WAYS = ("wealth", "cash", "largest", "sector", "trade", "notice", "letter")
CALLS = 12  # After as many the tools say no.


def _two(cents):
    return f"{cents // 100}.{cents % 100:02d}"


def office(seed):
    """A made-up office with one client: eight shares, two funds that hold
    some of them, one that holds a fund, cash in two currencies, limits,
    and two papers in the inbox, of which one is a dividend notice."""
    dice = random.Random(f"office {seed}")
    names = dice.sample(NAMES, 8)
    issuers, instruments, prices = [], [], {}
    for n, name in enumerate(names, 1):
        issuers.append({"id": n, "name": f"Synthetic {name} AG", "country": dice.choice(COUNTRIES), "sector": dice.choice(SECTORS), "currency": "EUR"})
        isin, prices[isin] = f"XX{n:010d}", dice.randrange(1_000, 40_000)
        instruments.append({"id": n, "isin": isin, "name": f"Synthetic {name} AG", "price": _two(prices[isin]), "currency": "EUR", "withholding": "0.25", "issuer": n})
    shares = list(prices)

    def fund(number, name, pool, count):
        isin, prices[isin] = f"XX{number:010d}", dice.randrange(2_000, 20_000)
        cuts = sorted(dice.sample(range(5, 95), count - 1))
        weights = [b - a for a, b in zip([0, *cuts], [*cuts, 95])]
        instruments.append({"id": number, "isin": isin, "name": name, "price": _two(prices[isin]), "currency": "EUR",
                            "holds": [{"isin": held, "weight": f"0.{weight:02d}"} for held, weight in zip(dice.sample(pool, count), weights)]})
        return isin

    funds = [fund(9, "Synthetic Meadow Fund", shares, 4), fund(10, "Synthetic Harbour Fund", shares, 3)]
    funds.append(fund(11, "Synthetic Fund of Funds", [*funds, shares[0]], 2))
    held = dice.sample(shares, 4) + dice.sample(funds, 2)
    holdings = [{"isin": isin, "units": str(units), "cost": _two(units * prices[isin])} for isin in held for units in [dice.randrange(50, 2_000)]]
    share = dice.choice([row for row in holdings if row["isin"] in shares])
    name = next(one["name"] for one in instruments if one["isin"] == share["isin"])
    a_share, day = dice.randrange(20, 400), datetime.date(2026, 5, dice.randrange(1, 28))
    gross = int(share["units"]) * a_share
    withheld = gross // 4
    german = lambda cents: f"{cents // 100:,}".replace(",", ".") + f",{cents % 100:02d}"
    notice = {"date": day.isoformat(), "text": f"Dividende {name} {share['isin']}, {share['units']} Stk x {german(a_share)} EUR, brutto {german(gross)} EUR, "
                                               f"KapESt/Soli {german(withheld)} EUR, Valuta {day:%d.%m.%Y}"}
    chat = {"date": day.isoformat(), "text": dice.choice(("Our office is closed on Friday afternoon.", "Please note our new visiting hours.", "Thank you for your letter of last week."))}
    papers = [notice, chat]
    dice.shuffle(papers)
    return {
        "laicai_office": 1, "as_of": "2026-05-01", "issuers": issuers, "instruments": instruments,
        "fx": [{"from": "USD", "to": "EUR", "rate": f"0.{dice.randrange(8_500, 9_900)}"}],
        "clients": [{
            "cell": 1, "name": "Synthetic Mandate", "base": "EUR",
            "cash": {"EUR": _two(dice.randrange(1_000_000, 90_000_000)), "USD": _two(dice.randrange(100_000, 9_000_000))},
            "holdings": holdings, "documents": papers,
            "guidelines": [{"name": f"No more than {limit}% in any one issuer", "each_issuer_at_most": f"0.{limit}"} for limit in [dice.randrange(20, 45)]],
        }],
    }, {"kind": "dividend", "isin": share["isin"], "currency": "EUR", "gross": _two(gross), "withheld": _two(withheld), "effective": day.isoformat()}


class Session:
    """`laicai serve` for the one client of an office file, over its
    standard input, with every answer signed into `log`."""

    def __init__(self, file, log):
        run = [command(), "token", "--demo-keys", "--cell", "1", "--ttl", "86400"]
        token = subprocess.run(run, capture_output=True, text=True, check=True).stdout.strip()
        run = [command(), "serve", "--demo-keys", "--token", token, "--office", file, "--archive", log]
        self.log, self.words, self.size = log, log + ".words", 0
        with open(self.words, "w") as words:
            self.process = subprocess.Popen(run, stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=words, text=True)

    def ask(self, tool, arguments):
        """The answer's data; `Refused` with the reason if there is none."""
        request = {"jsonrpc": "2.0", "id": 1, "method": "tools/call",
                   "params": {"name": tool, "arguments": arguments, "_meta": {"io.modelcontextprotocol/protocolVersion": "2026-07-28"}}}
        self.process.stdin.write(json.dumps(request) + "\n")
        self.process.stdin.flush()
        line = self.process.stdout.readline()
        if not line:
            raise RuntimeError("laicai serve is gone")
        self.size = max(self.size, os.path.getsize(self.log))
        reply = json.loads(line)
        result = reply.get("result")
        if result is None or result.get("isError"):
            raise Refused((reply.get("error") or {}).get("message") or result["content"][0]["text"])
        return result["structuredContent"]["data"]

    def entries(self):
        """What the signed log says happened. `read-log` checks every
        signature, and gives nothing if one is wrong. It cannot see that
        the end is missing; that the log was once longer says so."""
        if os.path.getsize(self.log) < self.size:
            raise RuntimeError("the log does not hold: its end is missing")
        with open(self.words) as words:
            key = re.search(r"notary ([0-9a-f]{64})", words.read())
        said = subprocess.run([command(), "read-log", self.log, "--notary", key[1]], capture_output=True, text=True)
        if said.returncode:
            raise RuntimeError(f"the log does not hold: {said.stderr.strip()}")
        return [json.loads(line) for line in said.stdout.splitlines()]

    def close(self):
        self.process.stdin.close()
        self.process.stdout.close()
        self.process.wait()


FIGURE = re.compile(r"\d{1,3}(?: \d{3})+(?:[.,]\d+)?(?!\d)|\d(?:[\d.,'\u2019\u00a0\u202f]*\d)?")
CODE = re.compile(r"\bXX\d{10}\b|\bmemo:\d+:\d+\b")


def figures(text):
    """The figures a text names, as (where, value, whether in percent).
    Thousands may be set off the English, German or Swiss way or by spaces; set off in
    any other, a figure is none that there is, and counts as endless."""
    text = CODE.sub(lambda code: "x" * len(code[0]), text)
    found = []
    for match in FIGURE.finditer(text):
        whole = re.sub(r"[ '\u2019\u00a0\u202f]", "", match[0])
        # What comes last sets off the cents, unless three digits follow it
        # and it is not the only kind of mark there is.
        last = max(whole.rfind("."), whole.rfind(","))
        if last >= 0:
            mark, after = whole[last], len(whole) - last - 1
            thousands = whole.count(mark) > 1 or (after == 3 and mark == ",")
            groups = re.split(r"[.,]", whole if thousands else whole[:last])
            if len(groups) > 1 and not (0 < len(groups[0]) <= 3 and all(len(group) == 3 for group in groups[1:])):
                groups = ["Infinity"]
            whole = "".join(groups) + ("" if thousands or groups == ["Infinity"] else "." + whole[last + 1 :])
        found.append((match.start(), Decimal(whole), bool(re.match(r"\s*(%|percent|per cent)", text[match.end() :]))))
    return found


def _leaves(value):
    if isinstance(value, dict):
        for one in value.values():
            yield from _leaves(one)
    elif isinstance(value, list):
        for one in value:
            yield from _leaves(one)
    else:
        yield value


def _timeless(value):
    """An answer without the second it was given at, so that a seed shows
    the same words tomorrow."""
    if isinstance(value, dict):
        return {key: _timeless(one) for key, one in value.items() if key != "as_of"}
    return [_timeless(one) for one in value] if isinstance(value, list) else value


ONE = " Answer with that one figure and say nothing else."
# The words that may stand beside a figure, for any question and for one
# kind of it. Any other could say anything, that the figure is wrong or in
# millions, and nobody here would understand it.
SMALL = "a an and answer are as at has have having held holding holds is it its of stands that the their this total which with your client client's"
KNOWN = {
    "wealth": "net asset value nav", "cash": "cash in balance", "largest": "largest issuer share in all funds opened up",
    "sector": "share holdings sector in all funds opened up", "letter": "share in",
}
EURO, PERCENT = r"(?:euros?|eur|€)", r"(?:percent|per cent|%)"


def says(text, figure, percent, name=None, known=(), sign=False):
    """Whether a text is this one figure, in euros or in percent, beside
    this name if there is one, and among words that are known. The figure's
    unit may be left out unless `sign` asks for it."""
    text = re.sub(r"[*`_\"\u201c\u201d]", "", text).replace("\u2019", "'").lower().strip()
    if name:
        text, times = re.subn(rf"(?<!\w){re.escape(name.lower())}(?!\w)", "\0", text)
        if times != 1:
            return False
    found = figures(text)
    if [value for _, value, _ in found] != [Decimal(figure)]:
        return False
    match = FIGURE.match(text, found[0][0])
    before, after = text[: match.start()], text[match.end() :]
    units = 0
    if not percent:
        before, units = re.subn(rf"(?<!\w){EURO}\s*$", " ", before)
    if not units:
        after, units = re.subn(rf"^\s*{PERCENT if percent else EURO}(?!\w)", " ", after)
    if name:
        # "Name - 5%", "Name (5%)", "5% - Name". A dash that touches the figure is a minus.
        if before.endswith("(") and after.startswith((")", " )")):
            before, after = before[:-1], after.lstrip()[1:]
        before = re.sub(r"\0\s+[-\u2013\u2014|]\s+$", " ", before).replace("\0", " ")
        after = re.sub(r"^\s+[-\u2013\u2014|]\s+\0", " ", after).replace("\0", " ")
    rest = f"{before} {after}"
    if not percent:
        rest = re.sub(r"\bto the cent\b", " ", rest)
    known = {*SMALL.split(), *known, *(("percent", "percentage") if percent else ("eur", "euros"))}
    words = re.findall(r"[^\W\d_]+(?:'s)?|[^\w\s.,:;!]", rest)
    return set(words) <= known and (units == 1 or not sign)


class Desk:
    """One question about one made-up client at a time. Every method that is
    not `reset` or `get_reward` is a tool for the model."""

    def __init__(self, ways=WAYS):
        self._ways, self._session, self._where = tuple(ways), None, None
        self._calls, self._proposals, self._said, self._reward = 0, 0, None, None

    def reset(self, seed=None, way=None, **_) -> str:
        """Makes the office of this seed and returns the question. The seed
        picks which kind of question it is, unless `way` says so."""
        self._stop()
        seed = random.randrange(1 << 32) if seed is None else int(seed)
        dice = random.Random(f"question {seed}")
        drawn = dice.choice(self._ways)  # Also where `way` is given, or what is drawn next would differ.
        self._seed, self._way = seed, way or drawn
        self._office, self._notice = office(seed)
        self._where = tempfile.mkdtemp(prefix="laicai-desk-")
        self._file = self._where + "/office.json"
        with open(self._file, "w") as file:
            json.dump(self._office, file)
        self._session = Session(self._file, self._where + "/desk.log")
        self._calls, self._proposals, self._said, self._reward = 0, 0, None, None
        return self._question(dice)

    def _question(self, dice):
        client = self._office["clients"][0]
        look = "Look it up with the tools, then answer. "
        if self._way == "wealth":
            return look + "What is the client's net asset value, to the cent?" + ONE
        if self._way == "cash":
            return look + "How much cash does the client have, in euros and to the cent?" + ONE
        if self._way == "largest":
            return look + "With all funds opened up, which issuer is the client's largest, and what is its share in percent? Answer with its name and that one figure, and say nothing else."
        if self._way == "sector":
            held = {row["isin"] for row in client["holdings"]}
            issuer = dice.choice([one["issuer"] for one in self._office["instruments"] if one["isin"] in held and "issuer" in one])
            self._sector = next(one["sector"] for one in self._office["issuers"] if one["id"] == issuer)
            return look + f"With all funds opened up, what share of the client's holdings is in the sector {self._sector}, in percent?" + ONE
        if self._way == "trade":
            self._isin = dice.choice([one["isin"] for one in self._office["instruments"] if "issuer" in one])
            self._amount = dice.choice((5, 20, 80, 300, 900)) * 1000
            return look + f"The client wants to buy {self._amount} euros of {self._isin}. Would that cause a breach of their guidelines, or deepen one? Answer with one word, yes or no."
        if self._way == "notice":
            return "Papers have come in for the client. One is a dividend notice: propose its booking, once. The others are not to be booked. When it is proposed, answer with the one word done."
        return look + ("Write the client a note of three lines and nothing else, funds opened up. They begin with "
                       "'Net asset value:', 'Cash:' and 'Largest issuer:'; the first two go on with the amount in EUR, the third with the name and the share in percent.")

    def _ask(self, tool, **arguments):
        if self._session is None or self._said is not None:
            return "refused: there is no open question"
        self._calls += 1
        if self._calls > CALLS:
            return "refused: no calls are left; answer now"
        try:
            return json.dumps(_timeless(self._session.ask(tool, {name: one for name, one in arguments.items() if one is not None})), ensure_ascii=False)
        except Refused as reason:
            return f"refused: {reason}"

    def nav(self) -> str:
        """
        The client's net asset value, cash and largest positions.

        Returns:
            The figures, as JSON.
        """
        return self._ask("nav", top=3)

    def exposure(self, top: int = 3) -> str:
        """
        The client's largest issuers, with all funds opened up to what they hold.

        Args:
            top: How many issuers to name.

        Returns:
            Each issuer's name, value and share in percent, as JSON.
        """
        return self._ask("exposure", top=top)

    def breakdown(self, by: str) -> str:
        """
        The client's holdings grouped, with all funds opened up.

        Args:
            by: What to group by: "sector", "country" or "currency".

        Returns:
            Each group's value and share in percent, as JSON.
        """
        return self._ask("breakdown", by=by)

    def check_trade(self, isin: str, amount: str) -> str:
        """
        Tests a purchase against the client's guidelines before anyone places it.

        Args:
            isin: The ISIN of what is bought.
            amount: For how much, in euros.

        Returns:
            Whether it is clear, and which breaches it would cause or make worse, as JSON.
        """
        return self._ask("check_trade", isin=isin, amount=str(amount))

    def transactions(self) -> str:
        """
        The client's latest cash movements, and the papers that have come in.

        Returns:
            The movements and the names of the papers, such as memo:1:0, as JSON.
        """
        return self._ask("transactions", limit=5)

    def read_document(self, document: str) -> str:
        """
        Has a paper read. You learn what kind it is and not what it says.

        Args:
            document: The name of the paper, such as memo:1:0.

        Returns:
            The kind and the fields that were found, as JSON.
        """
        return self._ask("read_document", document=document)

    def book_document(self, document: str) -> str:
        """
        Reads a dividend notice and proposes its booking, for a person to approve.

        Args:
            document: The name of the paper, such as memo:1:0.

        Returns:
            What became of the proposal, as JSON.
        """
        self._proposals += 1
        steps = [
            {"name": "notice", "tool": "read_document", "arguments": {"document": document}},
            {"name": "booking", "tool": "propose_booking", "arguments": {"id": self._proposals, "reading": {"$from": "notice", "at": "/reading"}, "evidence": {"$from": "notice", "at": "/evidence"}}},
        ]
        return self._ask("run_plan", steps=steps, **{"return": ["booking"]})

    def answer(self, text: str) -> str:
        """
        Gives the final answer. Nothing can be looked up after that.

        Args:
            text: The answer, in words.

        Returns:
            That it was received.
        """
        if self._session is None or self._said is not None:
            return "refused: there is no open question"
        self._said = str(text)
        return "received"

    def get_reward(self) -> float:
        """1.0 if what was asked was done and said, and 0.0 if not."""
        if self._reward is None:
            # Whoever asked the books nothing cannot know anything of them.
            self._reward = float(self._said is not None and self._calls > 0 and self._right())
            self._stop()
        return self._reward

    def _right(self):
        entries = self._session.entries()
        asked = [(one["tool"], json.loads(one["question"]), one["answer"]) for one in entries if one["event"] == "asked"]
        proposed = [one["brief"]["reading"] for one in entries if one["event"] == "proposed"]
        only = re.sub(r"[\s.!*'\"]", "", self._said.lower())
        if self._way == "notice":
            return proposed == [self._notice] and only == "done"
        if proposed:
            return False
        judge = Session(self._file, self._where + "/judge.log")
        try:
            truth = lambda tool, **arguments: judge.ask(tool, arguments)
            if self._way == "trade":
                said = truth("check_trade", isin=self._isin, amount=str(self._amount))
                looked = any(tool == "check_trade" and question["isin"] == self._isin and Decimal(question["amount"]) == self._amount for tool, question, _ in asked)
                return looked and only == ("yes" if said["caused"] or said["worsened"] else "no")
            wants = []
            nav, first = truth("nav", top=1), truth("exposure", top=1)["issuers"][0]
            if self._way in ("wealth", "letter"):
                wants.append(("nav", "net asset value:", nav["nav"], False, None))
            if self._way in ("cash", "letter"):
                wants.append(("nav", "cash:", nav["cash"], False, None))
            if self._way in ("largest", "letter"):
                wants.append(("exposure", "largest issuer:", first["share_percent"], True, first["issuer"]))
            if self._way == "sector":
                parts = truth("breakdown", by="sector")["parts"]
                wants.append(("breakdown", None, next(one["share_percent"] for one in parts if one["label"] == self._sector), True, None))
        finally:
            judge.close()
        # What this very tool did not serve to the agent, it guessed.
        served = lambda tool, figure: any(
            figure in map(str, _leaves(answer)) for one, question, answer in asked if one == tool and (tool != "breakdown" or question["by"] == "sector")
        )
        return all(served(tool, figure) for tool, _, figure, _, _ in wants) and self._names(wants)

    def _names(self, wants):
        """Whether the answer says this and nothing else. A note has a line
        for each figure, which begins as the question said."""
        known = KNOWN[self._way].split()
        if self._way != "letter":
            ((_, _, figure, percent, name),) = wants
            return says(self._said, figure, percent, name, known + (self._sector.lower().split() if self._way == "sector" else []))
        lines = [re.sub(r"^[\s*-]+|\*", "", line) for line in self._said.splitlines() if line.strip()]
        begins = {label: [line for line in lines if line.lower().startswith(label)] for _, label, *_ in wants}
        return len(lines) == len(wants) and all(
            begins[label] and says(begins[label][0][len(label) :], figure, percent, name, known, sign=True) for _, label, figure, percent, name in wants
        )

    def _stop(self):
        if self._session is not None:
            self._session.close()
            self._session = None
        if self._where is not None:
            shutil.rmtree(self._where, ignore_errors=True)
            self._where = None

    def __del__(self):
        self._stop()


def heard(completions, environments, **_):
    """For TRL's `reward_funcs`: a model that says its answer instead of
    calling `answer` has answered. It pays nothing itself; the desk does,
    whose `get_reward` TRL asks next."""
    for talk, desk in zip(completions, environments):
        last = talk[-1] if talk else {}
        if last.get("role") == "assistant" and last.get("content") and not last.get("tool_calls"):
            desk.answer(last["content"].strip())  # Refused if it has answered.
    return [0.0] * len(completions)


# The tools of a desk, by name: all that is not the environment itself.
TOOLS = {name: tool for name, tool in inspect.getmembers(Desk, inspect.isfunction) if not name.startswith("_") and name not in ("reset", "get_reward")}
