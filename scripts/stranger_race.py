#!/usr/bin/env python3
"""What it costs that a stranger can check the server: builds side by side.

    scripts/stranger_race.py --build before=<laicai> --build after=<laicai>
        [--rounds 7] [--only load,calls,open,history,market] [--out rows.jsonl]
        [--office office.json] [--venue day ...]

- load: `laicai load` asks for `nav` over 1, 8, 64 and 256 connections, with the
  archive and the journal on disk. Answers a second, and bytes of log for each.
- calls: one connection asks for `nav`, tries a fee with `what_if`, and
  proposes the same fee. The median time of each.
- open: until a server listens, on new files and again on the same with ten
  thousand answers in the log.
- history: a log with 100, 1,000 or 10,000 answers to one question among ten
  times as many others: the time to write its history and to check it, and
  how large it is.

- market: `laicai market` on day.venue.json and day.jsonl, which
  scripts/race-market/venue.py writes. The answers have to be the same.

scripts/real/office.py makes an office out of what real funds reported.

A round runs every build once, in an order drawn at random. What a build does
not have is left out. Close everything else first.
"""

import argparse
import concurrent.futures
import hashlib
import http.client
import json
import pathlib
import random
import re
import statistics
import subprocess
import tempfile
import time

ROOT = pathlib.Path(__file__).resolve().parent.parent
OFFICE = ROOT / "examples/office.json"
VENUES = []
ANSWERS = (100, 1_000, 10_000)


class Server:
    """One server on files of its own in `home`."""

    def __init__(self, binary, home):
        self.binary, self.log = binary, pathlib.Path(home) / "answers.log"
        began = time.perf_counter()
        self.child = subprocess.Popen(
            [binary, "serve", "--listen", "127.0.0.1:0", "--office", OFFICE, "--demo-keys",
             "--archive", self.log, "--journal", pathlib.Path(home) / "books.journal"],
            stderr=subprocess.PIPE, text=True)
        said = ""
        for line in self.child.stderr:
            said += line
            if found := re.search(r"http://127.0.0.1:(\d+)/mcp", line):
                self.port = int(found[1])
                self.opened_ms = round((time.perf_counter() - began) * 1000)
                break
        else:
            raise SystemExit(f"{binary} did not start: {said}")
        self.notary = re.search(r"notary ([0-9a-f]{64})", said)[1]
        self.token = subprocess.run([binary, "token", "--demo-keys", "--cell", "1"],
                                    capture_output=True, text=True, check=True).stdout.strip()

    def __enter__(self):
        return self

    def __exit__(self, *_):
        self.child.terminate()
        self.child.wait()

    def load(self, connections, seconds, *more):
        said = subprocess.run(
            [self.binary, "load", "--target", f"127.0.0.1:{self.port}", "--token", self.token,
             "--connections", str(connections), "--seconds", str(seconds), *more],
            capture_output=True, text=True, check=True).stdout
        if ", 0 not answered" not in said:
            raise SystemExit(said)
        numbers = (r"(\d+) requests", r"(\d+) per second", r"p50 (\d+)", r"p99 (\d+)")
        return [int(re.search(each, said)[1]) for each in numbers]


def load(binary, connections):
    with tempfile.TemporaryDirectory() as home, Server(binary, home) as server:
        before = server.log.stat().st_size
        asked, rate, p50, p99 = server.load(connections, 3)
        time.sleep(0.1)
        size = server.log.stat().st_size - before
    return {"per_second": rate, "p50_us": p50, "p99_us": p99, "log_bytes_each": round(size / asked)}


def fee(number, currency):
    # Only one purchase of a security can wait at a time, but any number of fees.
    return {"kind": "fee", "amount": f"0.{number % 90 + 10}", "currency": currency, "effective": "2026-06-01"}


def calls(binary):
    base = json.loads(OFFICE.read_text())["clients"][0]["base"]
    asks = {
        "nav": lambda n: ("nav", {}),
        "what_if": lambda n: ("what_if", {"events": [{"reading": fee(n, base)}]}),
        "propose_booking": lambda n: ("propose_booking", {"id": n + 1, "reading": fee(n, base)}),
    }
    row = {}
    with tempfile.TemporaryDirectory() as home, Server(binary, home) as server:
        line = http.client.HTTPConnection("127.0.0.1", server.port)
        for name, ask in asks.items():
            took = []
            # No more than 64 proposals wait at a time.
            for number in range(60 if name == "propose_booking" else 600):
                tool, arguments = ask(number)
                body = json.dumps({"jsonrpc": "2.0", "id": 1, "method": "tools/call",
                                   "params": {"name": tool, "arguments": arguments}})
                began = time.perf_counter_ns()
                line.request("POST", "/mcp", body, {"authorization": f"Bearer {server.token}"})
                said = line.getresponse().read()
                took.append((time.perf_counter_ns() - began) / 1000)
            if b"structuredContent" not in said:
                if name == "what_if":
                    continue
                raise SystemExit(said.decode())
            if name == "propose_booking" and b'"status":"reserved"' not in said:
                raise SystemExit(said.decode())
            took.sort()
            row[f"{name}_p50_us"] = round(statistics.median(took))
    return row


def opened(binary):
    with tempfile.TemporaryDirectory() as home:
        with Server(binary, home) as server:
            first = server.opened_ms
            server.load(4, 2, "--per-second", "5000")
        with Server(binary, home) as server:
            return {"new_ms": first, "again_ms": server.opened_ms}


def market(binary, day):
    with tempfile.TemporaryDirectory() as home:
        began = time.perf_counter()
        said = subprocess.run(
            [binary, "market", "--venue", f"{day}.venue.json", "--journal", f"{home}/journal", "--orders", f"{day}.jsonl"],
            capture_output=True, check=True).stdout
        took = time.perf_counter() - began
    return {"ms": round(took * 1000), "answers": hashlib.sha256(said).hexdigest()[:16]}


def history(binary, answers):
    """None if this build tells no histories."""
    with tempfile.TemporaryDirectory() as home:
        home = pathlib.Path(home)
        with Server(binary, home) as server:
            seconds = max(2, answers // 400)
            # Both at once, so that the others lie in between.
            with concurrent.futures.ThreadPoolExecutor() as both:
                rate = [str(answers // seconds), str(answers * 10 // seconds)]
                loads = [both.submit(server.load, 4, seconds, "--per-second", rate[0]),
                         both.submit(server.load, 8, seconds, "--tool", "custody", "--per-second", rate[1])]
                for each in loads:
                    each.result()
        audit = [server.log, "--notary", server.notary]
        entry = subprocess.run([binary, "read-log", *audit, "--tool", "nav"], capture_output=True, text=True, check=True)
        entry = json.loads(entry.stdout.splitlines()[0])["entry"]
        began = time.perf_counter()
        told = subprocess.run([binary, "history", *audit, "--entry", str(entry)], capture_output=True, text=True)
        wrote = time.perf_counter() - began
        if told.returncode:
            return None
        file = home / "history.json"
        file.write_text(told.stdout)
        began = time.perf_counter()
        checked = subprocess.run([binary, "check-history", file, "--notary", server.notary],
                                 capture_output=True, text=True, check=True)
        took = time.perf_counter() - began
        found = len(checked.stdout.splitlines())
        return {"answers": found, "log_bytes": server.log.stat().st_size, "write_ms": round(wrote * 1000),
                "check_ms": round(took * 1000), "bytes": file.stat().st_size,
                "hashes": len(json.loads(told.stdout)["inclusions"])}


ARMS = {
    "load": (load, [{"connections": n} for n in (1, 8, 64, 256)]),
    "calls": (calls, [{}]),
    "open": (opened, [{}]),
    "history": (history, [{"answers": n} for n in ANSWERS]),
    "market": (market, VENUES),
}


def main():
    global OFFICE
    want = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    want.add_argument("--build", action="append", required=True, metavar="NAME=PATH")
    want.add_argument("--rounds", type=int, default=7)
    want.add_argument("--only", default=",".join(ARMS))
    want.add_argument("--out")
    want.add_argument("--seed", type=int, default=1)
    want.add_argument("--office", type=pathlib.Path, default=OFFICE)
    want.add_argument("--venue", action="append", default=[])
    want = want.parse_args()
    OFFICE = want.office.resolve()
    VENUES.extend({"day": pathlib.Path(day).name} for day in want.venue)
    places = {pathlib.Path(day).name: day for day in want.venue}
    builds = {}
    for one in want.build:
        name, path = one.split("=", 1)
        builds[name] = str(pathlib.Path(path).resolve())
    chance = random.Random(want.seed)
    for what in want.only.split(","):
        run, arms = ARMS[what]
        for arm in arms:
            rows = {name: [] for name in builds}
            for _ in range(want.rounds):
                for name in chance.sample(sorted(builds), len(builds)):
                    row = run(builds[name], **({"day": places[arm["day"]]} if "day" in arm else arm))
                    if row is None:
                        continue
                    rows[name].append(row)
                    if want.out:
                        with open(want.out, "a", encoding="utf-8") as out:
                            out.write(json.dumps({"what": what, "build": name, "office": OFFICE.name, **arm, **row}) + "\n")
            if what == "market" and len({row["answers"] for got in rows.values() for row in got}) > 1:
                raise SystemExit(f"{arm}: the builds do not answer the same")
            for name, got in rows.items():
                for figure in got[0] if got else ():
                    each = sorted(row[figure] for row in got if figure in row)
                    if isinstance(each[0], str):
                        continue
                    print(f"{what} {arm} {name:8} {figure:20} {statistics.median(each):>10.0f} "
                          f"({each[0]} to {each[-1]})", flush=True)


if __name__ == "__main__":
    main()
