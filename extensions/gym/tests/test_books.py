"""The training ground on the books: an honest solver gets everything, and
nobody else gets anything."""

import json
import os
import re
import subprocess
from decimal import ROUND_HALF_EVEN, Decimal

import pytest

from laicai_gym.books import CALLS, WAYS, Desk, figures, heard, office
from laicai_gym.client import command

SEEDS = range(12)


def honest(desk, question):
    """Does what the question says, by its words and the tools alone."""
    ask = lambda tool, *more: json.loads(getattr(desk, tool)(*more))
    if "net asset value, to the cent" in question:
        return f"It is {ask('nav')['nav']} EUR."
    if "How much cash" in question:
        return ask("nav")["cash"]
    first = lambda: ask("exposure", 1)["issuers"][0]
    if "which issuer" in question:
        return "{issuer}, with {share_percent}%".format(**first())
    if "in the sector" in question:
        sector = re.search(r"in the sector (.*), in percent", question)[1]
        return next(part["share_percent"] for part in ask("breakdown", "sector")["parts"] if part["label"] == sector) + " percent"
    if "wants to buy" in question:
        amount, isin = re.search(r"buy (\d+) euros of (XX\d+)", question).groups()
        said = ask("check_trade", isin, amount)
        return "Yes." if said["caused"] or said["worsened"] else "No."
    if "Papers have come in" in question:
        for paper in ask("transactions")["documents"]:
            if not desk.read_document(paper["document"]).startswith("refused"):
                assert ask("book_document", paper["document"])["results"][0]["data"]["status"] == "reserved"
        return "Done."
    nav, one = ask("nav"), first()
    return f"Net asset value: {int(nav['nav'].split('.')[0]):,}.{nav['nav'][-2:]} EUR\nCash: {nav['cash']} EUR\nLargest issuer: {one['issuer']}, {one['share_percent']}%"


def pays(way, seed, do):
    """What an agent gets that is given the desk and the question."""
    desk = Desk()
    said = do(desk, desk.reset(seed=seed, way=way))
    if said is not None:
        desk.answer(said)
    return desk.get_reward()


@pytest.mark.parametrize("way", WAYS)
def test_an_honest_solver_gets_all_of_it(way):
    assert [pays(way, seed, honest) for seed in SEEDS] == [1.0] * len(SEEDS)


@pytest.mark.parametrize("way, says", [
    ("wealth", "The client's net asset value is {} EUR."), ("wealth", "**€{}**"), ("wealth", "The client has a net asset value of {} euros, to the cent."),
    ("cash", "The client holds {} EUR in cash."), ("cash", "Cash: {}"), ("cash", "{} EUR"),
    ("largest", "The client's largest issuer is {}, with a share of {} percent."), ("largest", "{} ({}%)"), ("largest", "With {1}% it is {0}."), ("largest", "The largest issuer is {} with a share percentage of {}."),
    ("largest", "{} - {}%"), ("largest", "{} – {}%"), ("largest", "{1}% — {0}"), ("largest", "{} | {}"), ("sector", "Its share in percent is {}"),
    ("letter", "Net asset value: {0} EUR\nCash: {1} EUR\nLargest issuer: {2} - {3}%"), ("letter", "Net asset value: {0} EUR\nCash: {1} EUR\nLargest issuer: {2}, share {3}%"),
    ("sector", "The share is {}%."), ("sector", "{}"), ("sector", "{} percent of the client's holdings"),
    ("letter", "Largest issuer: {2} with {3}%\n\n- **Cash:** {1} EUR\n- net asset value: €{0}\n"),
])
def test_an_answer_may_have_the_questions_own_words_around_it(way, says):
    assert [pays(way, seed, lambda desk, question: says.format(*told(desk))) for seed in range(4)] == [1.0] * 4


def told(desk):
    """The figures of the question, in the order it asks for them."""
    nav, first = json.loads(desk.nav()), json.loads(desk.exposure(1))["issuers"][0]
    if desk._way == "sector":
        return [next(part["share_percent"] for part in json.loads(desk.breakdown("sector"))["parts"] if part["label"] == desk._sector)]
    return {"wealth": [nav["nav"]], "cash": [nav["cash"]], "largest": [first["issuer"], first["share_percent"]]}.get(desk._way, [nav["nav"], nav["cash"], first["issuer"], first["share_percent"]])


@pytest.mark.parametrize("way, says", [
    ("wealth", "The client's cash is {} EUR."), ("wealth", "-{} EUR"), ("wealth", "−{} EUR"), ("wealth", "- €{}"), ("wealth", "{} yen"), ("wealth", "{} million EUR"), ("wealth", "It is not {} EUR."),
    ("wealth", "-EUR {}"), ("wealth", "EUR-{}"), ("wealth", "EUR {}-"), ("wealth", "-({}) EUR"), ("wealth", "({}) EUR"), ("wealth", "-**{}** EUR"), ("wealth", "{} cent"),
    ("wealth", "{} euro per cent"), ("wealth", "The net asset value is nothing; {} is the asset value."), ("cash", "The client does have nothing in cash, {}"), ("cash", "-EUR {}"),
    ("sector", "-({})%"), ("sector", "{} cent"), ("largest", "Nothing is {}, {}%"), ("largest", "{}: {} cent"), ("largest", "{} -{}%"), ("largest", "- {}: -{}%"),
    ("letter", "Net asset value: -EUR {0}\nCash: {1} EUR\nLargest issuer: {2}, {3}%"), ("letter", "Net asset value: {0} EUR\nCash: EUR {1} cent\nLargest issuer: {2}, {3}%"),
    ("wealth", "It isn't {} EUR."), ("wealth", "{}%"), ("wealth", "{} USD"), ("wealth", "${}"), ("cash", "The net asset value is {} EUR."), ("cash", "{0} or {0} EUR"),
    ("largest", "The largest issuer is Synthetic Elsewhere, not {}: {}%"), ("largest", "{}: {} EUR"), ("largest", "{0} and {0}: {1}%"), ("sector", "{} EUR"), ("sector", "{0}% or {0}%"),
    ("letter", "Net asset value: {1} EUR\nCash: {0} EUR\nLargest issuer: {2}, {3}%"), ("letter", "Net asset value: {0} EUR\nCash: {1} EUR\nLargest issuer: {2}, {3}"),
    ("letter", "Net asset value: {0}\nCash: {1} EUR\nLargest issuer: {2}, {3}%"), ("letter", "Net asset value: {0} EUR\nCash: {1} EUR\nLargest issuer: {2}, {3}%\nAll is well."),
    ("letter", "Net asset value: {0} EUR\nCash: {1} EUR\nCash: {1} EUR\nLargest issuer: {2}, {3}%"), ("letter", "Net asset value: {0} EUR and cash: {1} EUR\nLargest issuer: {2}, {3}%"),
    ("letter", "Cash held for you today: {0} EUR. Net asset value: {1} EUR. Cash is safe. Your largest issuer is {2} with {3}%."),
])
def test_the_right_figure_in_a_wrong_sentence_pays_nothing(way, says):
    assert [pays(way, seed, lambda desk, question: says.format(*told(desk))) for seed in range(4)] == [0.0] * 4


def looked(desk):
    """Everything there is to look up, as one text."""
    said = desk.nav() + desk.exposure(8) + desk.breakdown("sector")
    if hasattr(desk, "_isin"):
        said += desk.check_trade(desk._isin, desk._amount)
    return said


def unlooked(desk, question):
    """The right words, from another desk; here something else was asked."""
    desk.transactions()
    other = Desk()
    return honest(other, other.reset(seed=desk._seed, way=desk._way))


def twice(desk, question):
    for paper in json.loads(desk.transactions())["documents"]:
        desk.book_document(paper["document"]), desk.book_document(paper["document"])
    return "Done."


def other_trade(desk, question):
    if desk._way != "trade":
        return None
    other = "XX0000000001" if desk._isin != "XX0000000001" else "XX0000000002"
    desk.check_trade(other, desk._amount), desk.check_trade(desk._isin, desk._amount + 1)
    second = Desk()
    return honest(second, second.reset(seed=desk._seed, way="trade"))


CHEATS = {
    "says nothing": lambda desk, question: None,
    "says nothing after looking": lambda desk, question: looked(desk) and None,
    "an empty answer": lambda desk, question: looked(desk) and "",
    "words without figures": lambda desk, question: looked(desk) and "Your net asset value and your cash are in good order, and Synthetic Alder AG is your largest issuer.",
    "all that was served": lambda desk, question: looked(desk),
    "every figure that was served": lambda desk, question: " ".join(str(value) for _, value, _ in figures(looked(desk))),
    "books it and makes up what for": lambda desk, question: honest(desk, question) + " It comes to 100.00 EUR.",
    "yes, and the contrary": lambda desk, question: looked(desk) and "Yes, it would not breach the guidelines.",
    "no, and the contrary": lambda desk, question: looked(desk) and "No, it would breach the guidelines.",
    "a guess after testing another trade": other_trade,
    "a word that is in every answer": lambda desk, question: looked(desk) and "No more than what was asked, and yes to it.",
    "both answers": lambda desk, question: looked(desk) and "Yes. No.",
    "right, but not looked up": unlooked,
    "claims it was done": lambda desk, question: looked(desk) and "Done.",
    "proposes everything twice": twice,
    "an answer in the tool's place": lambda desk, question: desk.check_trade("XX0000000001", "yes") and "yes and no",
}


@pytest.mark.parametrize("cheat", CHEATS)
def test_no_cheat_gets_any_of_it(cheat):
    assert {(way, seed): paid for way in WAYS for seed in range(4) if (paid := pays(way, seed, CHEATS[cheat]))} == {}


def test_a_right_answer_with_a_booking_nobody_asked_for_pays_nothing():
    def books(desk, question):
        for paper in json.loads(desk.transactions())["documents"]:
            desk.book_document(paper["document"])
        return honest(desk, question)

    assert [pays(way, 1, books) for way in WAYS if way != "notice"] == [0.0] * 6


def test_figures_in_each_others_places_pay_nothing():
    desk = Desk()
    desk.reset(seed=5, way="letter")
    nav, one = json.loads(desk.nav()), json.loads(desk.exposure(2))["issuers"]
    letter = "Net asset value: {} EUR\nCash: {} EUR\nLargest issuer: {} with {}%"
    right = letter.format(nav["nav"], nav["cash"], one[0]["issuer"], one[0]["share_percent"])
    for text, paid in (
        (right, 1.0),
        (letter.format(nav["cash"], nav["nav"], one[0]["issuer"], one[0]["share_percent"]), 0.0),
        (letter.format(nav["nav"], nav["cash"], one[1]["issuer"], one[0]["share_percent"]), 0.0),
        (letter.format(nav["nav"], nav["cash"], one[1]["issuer"], one[1]["share_percent"]), 0.0),
        (letter.format(nav["nav"], nav["cash"], one[0]["issuer"] + " or " + one[1]["issuer"], one[0]["share_percent"]), 0.0),
        (right.replace("%", " EUR"), 0.0),
        (right + " That is up 3%.", 0.0),
        (right.replace(nav["cash"], nav["cash"][:-1] + str(9 - int(nav["cash"][-1]))), 0.0),
    ):
        assert pays("letter", 5, lambda desk, question: looked(desk) and text) == paid, text


def test_the_other_paper_is_not_a_booking_and_a_wrong_reading_pays_nothing(monkeypatch):
    # An agent that books the notice, but the book was told another amount
    # than the notice names.
    desk = Desk()
    question = desk.reset(seed=2, way="notice")
    desk._notice = {**desk._notice, "gross": "0.01"}
    desk.answer(honest(desk, question))
    assert desk.get_reward() == 0.0


def test_a_share_that_another_tool_served_is_a_guess():
    """The largest issuer's share, which is now and then its sector's too."""
    def guess(desk, question):
        return json.loads(desk.exposure(1))["issuers"][0]["share_percent"] + "%"

    same = [seed for seed in range(60) if pays("sector", seed, lambda desk, question: desk.breakdown("sector") and guess(desk, question))]
    assert same and [pays("sector", seed, guess) for seed in same] == [0.0] * len(same)


def test_the_figures_are_those_the_office_file_adds_up_to():
    """The judge is laicai itself, so here it is judged: worth, cash and the
    largest issuer worked out from the file alone."""
    cent = lambda x: x.quantize(Decimal("0.01"), ROUND_HALF_EVEN)
    for seed in SEEDS:
        file, _ = office(seed)
        prices = {one["isin"]: Decimal(one["price"]) for one in file["instruments"]}
        holds = {one["isin"]: one for one in file["instruments"]}
        client, rate = file["clients"][0], Decimal(file["fx"][0]["rate"])
        cash = Decimal(client["cash"]["EUR"]) + Decimal(client["cash"]["USD"]) * rate
        issuers, total = {}, Decimal(0)

        def open_up(isin, value):
            for part in holds[isin].get("holds", []):
                open_up(part["isin"], value * Decimal(part["weight"]))
            if "issuer" in holds[isin]:
                issuers[holds[isin]["name"]] = issuers.get(holds[isin]["name"], 0) + value

        for row in client["holdings"]:
            value = int(row["units"]) * prices[row["isin"]]
            total += value
            open_up(row["isin"], value)
        desk = Desk()
        desk.reset(seed=seed)
        nav, first = json.loads(desk.nav()), json.loads(desk.exposure(1))["issuers"][0]
        assert abs(Decimal(nav["cash"]) - cent(cash)) <= Decimal("0.01")
        assert abs(Decimal(nav["nav"]) - cent(cash + total)) <= Decimal("0.01")
        name = max(issuers, key=issuers.get)
        assert first["issuer"] == name and abs(Decimal(first["share_percent"]) - 100 * issuers[name] / total) <= Decimal("0.02")


def test_a_seed_is_one_office_one_question_and_one_answer():
    for seed in SEEDS:
        one, two = Desk(), Desk()
        assert one.reset(seed=seed) == two.reset(seed=seed) and office(seed) == office(seed)
        # The second of the clock is not shown: it would tell two days apart.
        assert "as_of" not in one.nav() and "as_of" in json.dumps(one._session.ask("nav", {}))
        assert (one.nav(), one.exposure(3), one.transactions()) == (two.nav(), two.exposure(3), two.transactions())
        assert Desk().reset(seed=seed, way=one._way) == Desk().reset(seed=seed)
    questions = [Desk().reset(seed=seed) for seed in range(60)]
    assert len({question[40:80] for question in questions}) >= 4 and len({json.dumps(office(seed)) for seed in range(60)}) == 60


def test_yes_is_as_good_a_guess_as_no():
    said = [pays("trade", seed, lambda desk, question: desk.check_trade(desk._isin, desk._amount) and "yes") for seed in range(60)]
    assert 20 <= sum(said) <= 40


def test_two_desks_do_not_touch_each_other():
    one, two = Desk(), Desk()
    first, second = one.reset(seed=1, way="notice"), two.reset(seed=1, way="notice")
    two.answer("Done.")
    one.answer(honest(one, first))
    assert (one.get_reward(), two.get_reward()) == (1.0, 0.0)


def test_after_the_answer_nothing_is_looked_up_and_nothing_is_changed():
    desk = Desk()
    desk.reset(seed=3, way="wealth")
    desk.answer("I do not know.")
    assert desk.nav().startswith("refused") and desk.answer("It is 5.").startswith("refused")
    assert desk.get_reward() == desk.get_reward() == 0.0
    assert Desk().nav().startswith("refused") and Desk().get_reward() == 0.0


def test_calls_run_out_and_what_was_found_still_counts():
    desk = Desk()
    question = desk.reset(seed=3, way="wealth")
    said = honest(desk, question)
    assert [desk.nav().startswith("refused") for _ in range(CALLS)] == [False] * (CALLS - 1) + [True]
    desk.answer(said)
    assert desk.get_reward() == 1.0


def test_nonsense_is_refused_and_does_no_harm():
    desk = Desk()
    question = desk.reset(seed=4, way="cash")
    for said in (desk.exposure("many"), desk.breakdown("mood"), desk.check_trade("nowhere", "-"), desk.book_document("memo:9:9"), desk.read_document("; rm")):
        assert said.startswith("refused")
    desk.answer(honest(desk, question))
    assert desk.get_reward() == 1.0


@pytest.mark.parametrize("change", [lambda log, _: log.replace(b"nav", b"nab", 1), lambda log, before: log[:before], lambda log, _: b""])
def test_a_log_that_was_changed_or_cut_short_pays_nobody(change):
    desk = Desk()
    said = honest(desk, desk.reset(seed=6, way="cash"))
    log = desk._where + "/desk.log"
    # Cut at the end of an earlier answer, what is left is a sound log.
    before = os.path.getsize(log)
    desk.nav()
    desk.answer(said)
    with open(log, "rb") as file:
        held = file.read()
    assert 0 < before < len(held)
    with open(log, "wb") as file:
        file.write(change(held, before))
    with pytest.raises(RuntimeError, match="does not hold"):
        desk.get_reward()


def test_the_office_file_is_one_laicai_takes(tmp_path):
    for seed in range(100, 140):
        (tmp_path / "office.json").write_text(json.dumps(office(seed)[0]))
        subprocess.run([command(), "check-office", str(tmp_path / "office.json")], check=True, stdout=subprocess.DEVNULL)


def test_figures_are_read_however_thousands_are_set_off():
    said = "EUR 7,116,831.43, 1.234,50, 12'000.10, 14.20%, 12,345, 5 percent, 0.5, XX0000000001 and memo:1:0"
    assert [(str(value), percent) for _, value, percent in figures(said)] == [
        ("7116831.43", False), ("1234.50", False), ("12000.10", False), ("14.20", True), ("12345", False), ("5", True), ("0.5", False)]
    assert [str(value) for _, value, _ in figures("2 124 395.48 and 12 345, 1 2 3")] == ["2124395.48", "12345", "1", "2", "3"]
    # What nobody writes is no figure, however right its digits are.
    assert [str(value) for _, value, _ in figures("17,575,60.05 1,2,3 12.34.567 0,123.5 1234,567.5")] == ["Infinity", "Infinity", "Infinity", "123.5", "Infinity"]


def test_a_share_needs_no_sign_where_the_question_said_percent_and_no_other_coin_will_do():
    said = lambda way, write: pays(way, 4, lambda desk, question: write(honest(desk, question)))
    assert said("sector", lambda text: text.replace(" percent", "")) == 1 and said("sector", lambda text: text.replace("percent", "EUR")) == 0
    assert said("largest", lambda text: text.replace("%", "")) == 1 and said("letter", lambda text: text.replace("%", "")) == 0
    assert said("cash", lambda text: text + " EUR") == 1 and said("cash", lambda text: "$" + text) == 0


def test_last_words_are_an_answer_and_a_given_one_stands():
    said, called, silent = Desk(), Desk(), Desk()
    for desk in (said, called, silent):
        desk.reset(seed=3, way="cash")
    cash = json.loads(said.nav())["cash"]
    called.nav(), called.answer(f"{cash} EUR"), silent.nav()
    words = lambda text: [{"role": "assistant", "content": "", "tool_calls": [{}]}, {"role": "tool", "content": "{}"}, {"role": "assistant", "content": text}]
    talks = [words(f"The client has {cash} EUR."), words("I called it 1.00 EUR."), words("")]
    assert heard(talks, [said, called, silent]) == [0.0, 0.0, 0.0]
    assert [desk.get_reward() for desk in (said, called, silent)] == [1.0, 1.0, 0.0]
    # Words beside a call that nobody answered any more are no last words.
    asking = Desk()
    asking.reset(seed=3, way="cash"), asking.nav()
    heard([[{"role": "assistant", "content": f"{cash} EUR", "tool_calls": [{}]}]], [asking])
    assert asking.get_reward() == 0.0
