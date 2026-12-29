#!/usr/bin/env python3
"""The payment race: laicai's payment house against three open engines.

    scripts/race-paying/run.py build <dir>     fetches and builds the others
    scripts/race-paying/run.py race <dir>      carries on where it stopped; wants a quiet machine
    scripts/race-paying/run.py report <dir>    the figures
    scripts/race-paying/run.py save <dir>      the same for every day, into docs/bench/race-paying.json

`<dir>` is the one that `scripts/real/payday.py fetch` filled. Needs cargo,
Go 1.27 and git. The questions and the rules are in README.md.
"""

import hashlib
import json
import pathlib
import shutil
import statistics
import subprocess
import sys

HERE = pathlib.Path(__file__).resolve().parent
ROOT = HERE.parent.parent
sys.path.insert(0, str(HERE.parent / "real"))
import payday  # noqa: E402

RUST = HERE / "target/release/race-paying"
ENGINES = ("laicai", "unjam", "tidelock", "gridlock")
TIDELOCK = ("https://github.com/iMaNno7/tidelock", "db50e646fc705494d807302a8ac470ea0be51a48")
# How often each question is asked, and what a day may take.
ONCE, DAY, SECONDS = 11, 3, 30
# Nanoseconds after which a day is not asked again.
LONG = 5_000_000_000
LEVELS = (100, 150)


def build(root):
    subprocess.run(["cargo", "build", "--release", "--locked", "--quiet"], cwd=HERE, check=True)
    url, commit = TIDELOCK
    where = root / "tidelock"
    if not where.exists():
        subprocess.run(["git", "clone", "--quiet", url, where], check=True)
    subprocess.run(["git", "-C", where, "checkout", "--quiet", commit], check=True)
    (where / "go/cmd/race").mkdir(exist_ok=True)
    shutil.copy(HERE / "tidelock.go", where / "go/cmd/race/main.go")
    subprocess.run(["go", "build", "-o", root / "tidelock-race", "./cmd/race"], cwd=where / "go", check=True)


def ask(root, engine, what, script, much):
    """Its lines of figures, and a digest of its answer."""
    begin = [root / "tidelock-race"] if engine == "tidelock" else [RUST, engine]
    out = subprocess.run([*begin, what, script, str(much)], check=True, capture_output=True, text=True).stdout
    lines = out.splitlines()
    if lines[0].startswith("gave up"):
        return None, None
    count = much if what == "once" else 1
    return [list(map(int, line.split())) for line in lines[:count]], hashlib.sha256("\n".join(lines[count:]).encode()).hexdigest()[:16]


def race(root):
    kept = root / "race.jsonl"
    done = {tuple(json.loads(line)["graph"]) for line in kept.read_text().splitlines()} if kept.exists() else set()
    for day in payday.drawn():
        for size in payday.SIZES:
            pays = None
            for level in ("half", *LEVELS):
                if (day, size, str(level)) in done:
                    continue
                script = root / day / f"{size}.{level}"
                pays = pays or payday.payments(root, day, size)
                payday.script(script, pays, size, 50 if level == "half" else level)
                row = {"graph": [day, size, str(level)], "payments": len(pays)}
                answers = {}
                if level == "half":
                    # Which of all these settle together, with half of the least money?
                    for engine in ENGINES:
                        times, answer = ask(root, engine, "once", script, 1 if engine == "gridlock" else ONCE)
                        if times is None:
                            row[engine] = None
                            continue
                        answers[engine] = answer
                        times = times[1:] or times
                        row[engine] = [statistics.median(column) for column in zip(*times)]
                else:
                    for turn in range(DAY):
                        for engine in ENGINES[turn:] + ENGINES[:turn]:
                            before = row.setdefault(engine, [])
                            if before and (before[0][0] > LONG or before[0][2] < len(pays)):
                                continue
                            [times], answer = ask(root, engine, "day", script, SECONDS)
                            before.append(times)
                            if times[2] == len(pays):
                                assert answers.setdefault(engine, answer) == answer
                assert len(set(answers.values())) <= 1, f"{row}: {answers}"
                row["same"] = len(answers)
                with open(kept, "a") as out:
                    out.write(json.dumps(row) + "\n")
                print(json.dumps(row), flush=True)


def rows(root):
    return [json.loads(line) for line in (root / "race.jsonl").read_text().splitlines()]


def report(root):
    middle = payday.middle
    for size in payday.SIZES:
        some = [row for row in rows(root) if row["graph"][1] == size]
        half = [row for row in some if row["graph"][2] == "half"]
        print(f"\n{size} parties. One question, {len(half)} days")
        for engine in ENGINES:
            there = [row for row in half if row[engine]]
            if not there:
                print(f"  {engine:9} answered none")
                continue
            whole = middle((row[engine][0] / 1e6 for row in there), "{:.3f}")
            solved = middle((row[engine][1] / 1e6 for row in there), "{:.3f}")
            beside = middle((row[engine][0] / row["laicai"][0] for row in there), "{:.2f}")
            print(f"  {engine:9} {len(there)} answered, {whole} ms, of which its search {solved}; {beside} of laicai's")
        proven = middle(((row["laicai"][0] + row["laicai"][2]) / 1e6 for row in half), "{:.3f}")
        print(f"  laicai with its proof: {proven} ms")
        for level in LEVELS:
            days = [row for row in some if row["graph"][2] == str(level)]
            print(f"  A day one by one, money at {level}, {len(days)} days")
            took = lambda row, engine: statistics.median(run[0] for run in row[engine])
            ended = lambda row, engine: row[engine][0][2] == row["payments"]
            best = [min(took(row, engine) for engine in ENGINES[1:] if ended(row, engine)) / took(row, "laicai") for row in days]
            print(f"    laicai is {middle(best, '{:.2f}')} times as fast as the fastest other, ahead on {sum(b > 1 for b in best)}")
            for engine in ENGINES:
                ends = [row for row in days if row[engine][0][2] == row["payments"]]
                if not ends:
                    print(f"    {engine:9} got through none in {SECONDS} s")
                    continue
                pace = middle(1e9 * row["payments"] / took(row, engine) for row in ends)
                both = [row for row in ends if row["laicai"][0][2] == row["payments"]]
                beside = middle((took(row, engine) / took(row, "laicai") for row in both), "{:.2f}")
                ahead = sum(took(row, engine) < took(row, "laicai") for row in both)
                print(f"    {engine:9} through {len(ends)}, {pace} payments a second; {beside} of laicai's time, ahead on {ahead}")
                slowest = lambda row, engine: statistics.median(run[1] for run in row[engine])
                worse = sum(slowest(row, engine) < slowest(row, "laicai") for row in ends)
                print(f"              slowest payment {middle((slowest(row, engine) / 1e6 for row in ends), '{:.2f}')} ms, quicker than laicai's on {worse}")


def save(root):
    lines = ",\n".join(json.dumps(row) for row in rows(root))
    (ROOT / "docs/bench/race-paying.json").write_text(f"[\n{lines}\n]\n")


if __name__ == "__main__":
    what, root = sys.argv[1], pathlib.Path(sys.argv[2]).resolve()
    {"build": build, "race": race, "report": report, "save": save}[what](root)
