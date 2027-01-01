"""Every command that reads a file, given that file with something wrong in it.

Bytes are changed, lines doubled, lost and swapped, numbers made enormous. The
binary may answer or refuse. It may not panic, hang, or take a file twice
that it has just refused: what a refused run leaves behind has to open again.
"""

import pathlib
import random
import subprocess

ROOT = pathlib.Path(__file__).resolve().parents[2]
EXAMPLES = ROOT / "examples"

WINNERS = '{"account":"ann","units":"1000","worth":"100.00"}\n{"account":"ben","units":"500.5","worth":"100.00"}\n'
SAYS = '{"exactly_one":["red","green"]}\n{"if":"red","then":"blue"}\n{"at_least_one":["green","blue"]}\n'
BOOK = '{"at":"noon"}\n{"bet":"red","bids":[["0.28","10"]],"asks":[["0.30","5"],["0.32","10"]]}\n{"bet":"green","bids":[],"asks":[["0.31","10"]]}\n{"at":"one"}\n{"bet":"blue","bids":[["0.1","3"]],"asks":[["0.2","4"]]}\n'
LAG = "laicai lag tape 1\nday,20261222\nb,1000,5000,5010\nq,1001,990,400,410,900,900\nb,2000,5100,5110\nq,2500,2400,480,490,900,900\ne,1,1\n"
REPLAY = "laicai replay tape 1\nday,20260105\np,1,1000000000,900000000,950000000,1000\nw,1,500000\nday,20260106\np,1,1200000000,900000000,1100000000,0\nflat\n"

# What is run, the files it reads, and which of them it writes itself.
CASES = [
    (["check-office", "{office}"], {"office": "office.json"}),
    (["owners", "--office", "{office}"], {"office": "office.json"}),
    (["leans", "--office", "{office}"], {"office": "office.json"}),
    (["market", "--venue", "{venue}", "--journal", "{+journal}", "--orders", "{orders}", "--book"], {"venue": "venue.json", "orders": "venue-orders.jsonl"}),
    (["net", "--circle", "{circle}", "--journal", "{+journal}", "--archive", "{+archive}", "--debts", "{debts}", "--settle", "--if-fails", "1", "--cash-helps", "--cash", "2=5.00", "--demo-keys"], {"circle": "circle.json", "debts": "circle-debts.jsonl"}),
    (["pay", "--house", "{house}", "--journal", "{+journal}", "--orders", "{orders}", "--show", "--figures"], {"house": "house.json", "orders": "house-orders.jsonl"}),
    (["pay", "--house", "{house}", "--plan", "{orders}"], {"house": "house.json", "orders": "house-orders.jsonl"}),
    (["pay", "--house", "{house}", "--journal", "{+journal}", "--orders", "{orders}", "--demo-keys"], {"house": "house-signed.json", "orders": "house-signed-orders.jsonl"}),
    (["shapes", "--payments", "{payments}", "--figures"], {"payments": "payments.csv"}),
    (["shapes", "--pattern", "{pattern}", "--payments", "{payments}"], {"payments": "payments.csv", "pattern": "patterns.json"}),
    (["groups", "--payments", "{payments}", "--least", "2", "--apart", "2"], {"payments": "payments.csv"}),
    (["pair", "--statement", "{statement}", "--book", "{book}"], {"statement": "statement.csv", "book": "book.csv"}),
    (["fund", "{fund}"], {"fund": "fund.json"}),
    (["deleverage", "{winners}", "--cut", "700", "--price", "1.00", "--against", "0.40", "--check", "{plan}"], {"winners": WINNERS, "plan": '{"account":"ann","cut":"700"}\n'}),
    (["odds", "--says", "{says}", "--book", "{book}", "--fee", "2000"], {"says": SAYS, "book": BOOK}),
    (["lag", "--tape", "{tape}", "--after", "10,50"], {"tape": LAG}),
    (["replay", "--tape", "{tape}", "--journal", "{+journal}", "--worst"], {"tape": REPLAY}),
]
NASTY = [b"-1", b"0", b"99999999999999999999999999999999999999999", b"1e9", b"NaN", b"null", b'""', b"[]", b"{}", b"\xff\xfe", b"\x00", b"\xe2\x80\xae", b"18446744073709551615", b"9223372036854775807", b"0.0000000000001", b"2026-02-30", b"0000-00-00"]


def spoil(draw, text):
    text = bytearray(text)
    for _ in range(draw.choice([1, 1, 1, 2, 5])):
        at = draw.randrange(len(text) + 1)
        what = draw.randrange(7)
        rows = bytes(text).split(b"\n")
        row = draw.randrange(len(rows))
        if what == 0 and at < len(text):
            text[at] ^= 1 << draw.randrange(8)
        elif what == 1:
            del text[at : at + draw.randint(1, 20)]
        elif what == 2:
            text[at:at] = draw.choice(NASTY)
        elif what == 3:
            text = bytearray(b"\n".join(rows[:row] + [rows[row]] * draw.choice([0, 2, 3]) + rows[row + 1 :]))
        elif what == 4:
            other = draw.randrange(len(rows))
            rows[row], rows[other] = rows[other], rows[row]
            text = bytearray(b"\n".join(rows))
        else:
            # A whole number somewhere becomes another.
            spots = [n for n, c in enumerate(text) if chr(c).isdigit() and (n == 0 or not chr(text[n - 1]).isdigit())]
            if spots:
                start = draw.choice(spots)
                end = start
                while end < len(text) and chr(text[end]).isdigit():
                    end += 1
                text[start:end] = draw.choice([*NASTY, str(draw.randrange(10 ** draw.randint(1, 20))).encode()])
        if not text:
            break
    return bytes(text)


def one(laicai, room, seed):
    draw = random.Random(seed)
    command, files = CASES[seed % len(CASES)]
    paths = {}
    bad = draw.choice(list(files))
    for name, source in files.items():
        good = (EXAMPLES / source).read_bytes() if (EXAMPLES / source[:80]).is_file() else source.encode()
        paths[name] = room / name
        paths[name].write_bytes(spoil(draw, good) if name == bad else good)
    names = {**paths, "+journal": room / "journal", "+archive": room / "archive"}
    asks = [laicai, *(part.format_map({k: str(v) for k, v in names.items()}) for part in command)]

    def run(asks):
        ran = subprocess.run([str(a) for a in asks], capture_output=True, stdin=subprocess.DEVNULL, timeout=20)
        said = ran.stderr.decode(errors="replace")
        assert ran.returncode in (0, 1, 2) and "panicked" not in said, (command[0], bad, paths[bad].read_bytes()[-600:], ran.returncode, said[-600:])
        return ran.returncode

    first = run(asks)
    journal = names["+journal"]
    if journal.is_file() and journal.stat().st_size:
        assert run([laicai, "check-journal", journal]) == 0, (command[0], bad, paths[bad].read_bytes()[-600:])
        run(asks)
    return first
