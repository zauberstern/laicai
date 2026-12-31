"""Drafts through the server an agent talks to, with some figures on the wrong day.

An agent asks what a client was worth on several days, writes sentences in four
styles, and has them checked. Which figure belongs to which day is known here
from the answers alone.
"""

import json
import random
import subprocess

DAYS = ["2025-03-31", "2025-06-30", "2025-09-30", "2025-12-31"]
MONTHS = {"03": ("March", "März"), "06": ("June", "Juni"), "09": ("September", "September"), "12": ("December", "Dezember")}


def written(draw, day):
    year, month, at = day.split("-")
    english, german = MONTHS[month]
    return draw.choice([day, f"{at}.{month}.{year}", f"{english} {int(at)}, {year}", f"{int(at)}. {german} {year}"])


def figure(draw, text):
    whole, cents = text.split(".")
    grouped = f"{int(whole):,}"
    return draw.choice([f"{grouped}.{cents} EUR", f"{grouped.replace(',', '.')},{cents} Euro", f"€{grouped}.{cents}", f"EUR {whole}.{cents}"])


def one(laicai, room, seed):
    draw = random.Random(seed)
    office = json.dumps({
        "laicai_office": 1, "as_of": "2025-01-02",
        "issuers": [{"id": 1, "name": "Rheinwerk AG"}],
        "instruments": [{"id": 1, "isin": "DE000RHW0017", "name": "Rheinwerk AG", "price": "100.00", "currency": "EUR", "issuer": 1,
                         "prices": [{"date": day, "price": f"{draw.randint(50, 200)}.{draw.randint(0, 99):02}"} for day in DAYS]}],
        "fx": [],
        "clients": [{"cell": 1, "name": "Familie Sommerfeld", "base": "EUR", "cash": {"EUR": f"{draw.randint(1, 9_000)}.17"},
                     "holdings": [{"isin": "DE000RHW0017", "units": str(draw.randint(11, 9_000)), "cost": "900.00"}], "transactions": []}],
    })
    (room / "office.json").write_text(office)
    token = subprocess.run([laicai, "token", "--cell", "1", "--tools", "nav,verify_claims", "--demo-keys"], capture_output=True, text=True, check=True).stdout.strip()
    serve = [laicai, "serve", "--token", token, "--office", room / "office.json", "--journal", room / "journal", "--archive", room / "archive", "--demo-keys"]
    for _ in range(2):  # and once more after a restart
        server = subprocess.Popen(serve, stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True)
        number = 0

        def call(method, params):
            nonlocal number
            number += 1
            server.stdin.write(json.dumps({"jsonrpc": "2.0", "id": number, "method": method, "params": params}) + "\n")
            server.stdin.flush()
            line = server.stdout.readline()
            assert line, server.stderr.read()
            answer = json.loads(line)
            assert "result" in answer, answer
            return answer["result"]

        def tool(name, arguments):
            told = call("tools/call", {"name": name, "arguments": arguments})
            assert not told.get("isError"), told
            data = told.get("structuredContent") or json.loads(told["content"][0]["text"])
            return data.get("data", data)

        call("initialize", {"protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": {"name": "campaign", "version": "1"}})
        asked = draw.sample(DAYS, draw.randint(2, 4))
        worth = {day: tool("nav", {"on": day})["nav"] for day in asked}
        for _ in range(12):
            text, wrong = "", []
            for _ in range(draw.randint(1, 5)):
                day, of = draw.choice(asked), draw.choice(asked)
                said = figure(draw, worth[of])
                text += draw.choice([f"On {written(draw, day)} you had ", f"Zum {written(draw, day)}: "])
                if worth[of] != worth[day]:
                    wrong.append((len(text.encode()), said, of))
                text += said + draw.choice([". ", ".\n", "!\n\n", ". Best wishes. "])
            found = tool("verify_claims", {"text": text})
            assert found["unsupported"] == [], (text, found)
            assert [(f["at"], f["text"]) for f in found["for_another_day"]] == [(at, said) for at, said, _ in wrong], (text, wrong, found)
            for f, (_, _, of) in zip(found["for_another_day"], wrong):
                assert of in f["served_for"], (f, of)
        server.stdin.close()
        assert server.wait(20) == 0
