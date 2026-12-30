#!/usr/bin/env python3
"""Judges proposals to make the market's hot code faster.

    scripts/faster.py try day.ops a.patch b.patch ...

Each patch is tried by itself on the last commit. It is kept only if it

  1. stays inside the files and functions a proposal may change,
  2. says exactly what the code said before: every command to the book,
     every answer and the book that is left, over made-up histories and
     over real orders (`scripts/race-market/src/bin/same.rs`),
  3. looks at least 0.7% faster in a short race,
  4. passes the tests of the two crates, clippy and rustfmt,
  5. is not more than 3% slower in a market nobody has seen yet, with a
     hundred thousand prices, as many traders, and fifty thousand orders in
     one queue,
  6. is at least 1% faster in a long race, and that with room for having
     tried a hundred others, in two builds that are laid out differently.

Nothing is applied, and none of this stops a writer who means harm: read
what is kept. One line for each patch is added to
target/faster/results.jsonl. A patch takes about a minute if it fails and
six if it does not; leave the machine alone meanwhile.
`scripts/race-market/README.md` says where a day of orders comes from, and
the skill `making-it-faster` what to do with this.

    scripts/faster.py look day.ops a.patch ...    the first three only
    scripts/faster.py compare day.ops OLD NEW     the long race of two commits
"""

import argparse
import concurrent.futures
import json
import math
import os
import pathlib
import random
import re
import statistics
import struct
import subprocess
from collections import Counter

ROOT = pathlib.Path(__file__).resolve().parent.parent
WORK = pathlib.Path(os.environ.get("LAICAI_FASTER_DIR", ROOT / "target/faster"))
CPUS = range(1, os.cpu_count() or 2)

MAY_CHANGE = {
    "crates/laicai-market/src/orders.rs",
    "crates/laicai-market/src/venue.rs",
    "crates/laicai-book/src/book.rs",
    "crates/laicai-book/src/book/accounts.rs",
    "crates/laicai-book/src/book/moving.rs",
    "crates/laicai-book/src/table.rs",
}
# What says whether the rest is right is not for the rest to change.
GUARDED = {"check", "check_given", "digest", "digest_of", "hold", "moved", "rebuild", "restored", "thaw", "track"}
# Ways to be fast that are not better code, or that hide a mistake.
REFUSED = re.compile(
    r"\bcfg\b|\ballow\(|\bexpect\(clippy|\b(?:option_)?env\b|\b(?:Instant|SystemTime)\b"
    r"|\bstd::(?:\{[^}]*\b)?(?:time|fs|thread|process)\b"
    r"|\bstd as\b|\bstatic\b|thread_local"
    r"|\bdebug_assert|\btodo!|\bunimplemented!|\bunsafe\b")
WRAPS = re.compile(r"\b(?:wrapping|unchecked|saturating|overflowing)_\w+|\bWrapping\b|\bSaturating\b")

# One-sided 5%, shared among this many proposals.
TRIES = 120
WORTH = 0.01
WORTH_A_LOOK = 0.007
HISTORIES = 3000
REAL = 300_000
SCREEN = {"ops": 300_000, "groups": 40}
CROWD = 100_000
CROWDED = {"ops": 4 * CROWD, "groups": 20}
SLOWER = 0.03
LONG = {"ops": 1_000_000, "groups": 60}
# The second moves every function and loop in the program, so that a gain
# that is an accident of where code landed does not come out twice.
LAYOUTS = {
    "as released": {},
    "moved": {"RUSTFLAGS": "-C llvm-args=-align-all-functions=6 -C llvm-args=-align-all-nofallthru-blocks=5"},
}


class No(Exception):
    """Why a proposal is not kept."""


def run(*command, cwd=ROOT, **env):
    done = subprocess.run([str(c) for c in command], cwd=cwd, env={**os.environ, **env},
                          capture_output=True, text=True)
    return done.returncode, done.stdout, done.stderr


def tree(name, revision):
    """A copy of one commit that keeps its place, so that builds are quick."""
    at = WORK / "trees" / name
    if not at.exists():
        at.parent.mkdir(parents=True, exist_ok=True)
        code, _, said = run("git", "clone", "--quiet", "--shared", "--no-checkout", ROOT, at)
        if code:
            raise SystemExit(said)
    wanted = run("git", "rev-parse", "--verify", revision + "^{commit}")[1].strip()
    if not wanted:
        raise SystemExit(f"no such commit: {revision}")
    for step in (["fetch", "--quiet", "origin", wanted], ["checkout", "--quiet", "--force", "--detach", wanted],
                 ["clean", "-fdq", "-e", "target"]):
        code, _, said = run("git", *step, cwd=at)
        if code and step[0] != "fetch":
            raise SystemExit(said)
    return at


def functions(source):
    """The guarded functions and the tests of a file, as text."""
    lines, found, at = source.split("\n"), {}, 0
    while at < len(lines):
        if "#[cfg(test)]" in lines[at] or "#[cfg(kani)]" in lines[at]:
            found[f"from {lines[at].strip()}"] = "\n".join(lines[at:])
            break
        name = re.match(r"^(\s*)(?:pub(?:\(crate\))? )?fn (\w+)", lines[at])
        if name and name[2] in GUARDED:
            end = next(i for i in range(at, len(lines)) if lines[i] == name[1] + "}")
            found[name[2]] = "\n".join(lines[at:end + 1])
            at = end
        at += 1
    return found


def public(source):
    """Every signature another crate can see."""
    return sorted(" ".join(m.split()) for m in re.findall(r"^\s*pub (?:const )?(?:fn|struct|enum|trait)[^{;]*", source, re.M))


def within_bounds(old, new):
    names = run("git", "diff", "--name-only", "HEAD", cwd=new)[1].split()
    if not names:
        raise No("changes nothing")
    if outside := sorted(set(names) - MAY_CHANGE):
        raise No(f"changes {', '.join(outside)}")
    for name in names:
        was, now = (old / name).read_text(), (new / name).read_text()
        if functions(was) != functions(now):
            raise No(f"changes a function in {name} that the checks rest on")
        if public(was) != public(now):
            raise No(f"changes what {name} offers other crates")
        for ways in [REFUSED] + [WRAPS] * (not name.endswith("table.rs")):
            before, after = (Counter(m[0] for m in ways.finditer(re.sub(r"(?m)^\s*//.*", "", text))) for text in (was, now))
            if more := after - before:
                raise No(f"adds `{min(more)}` to {name}")


def build(at, layout, *programs):
    target = at / "target" / layout.replace(" ", "-")
    code, _, said = run("cargo", "build", "--release", "--quiet",
                        *(word for name in programs or ("race", "same") for word in ("--bin", name)),
                        cwd=at / "scripts/race-market", CARGO_TARGET_DIR=str(target), **LAYOUTS[layout])
    if code:
        raise No("does not build: " + "\n".join(re.findall(r"^error.*", said, re.M)[:3]))
    return target / "release"


def says(programs, day):
    """What a build says, over histories split among the processors and a real day."""
    each = HISTORIES // 3
    asks = [["--seeds", str(i * each), str((i + 1) * each)] for i in range(3)] + [["--ops", day, str(REAL)]]
    with concurrent.futures.ThreadPoolExecutor(4) as pool:
        said = list(pool.map(lambda ask: run("timeout", "120", programs / "same", *ask), asks))
    return [out.strip() if code == 0 else f"stopped with {code}: {err[-300:]}" for code, out, err in said]


def nanos(cpu, programs, day, ops):
    code, out, said = run("taskset", "-c", cpu, programs / "race", "laicai-venue", day, "--ops", ops)
    if code:
        raise No("the race stopped: " + said[-300:])
    result = json.loads(out)
    return result["nanos"], result["digest"]


def race(old, new, day, ops, groups):
    """Log of old time over new, one for each group of old, new, new, old on one processor."""
    def lane(cpu):
        out = []
        for turn in range(groups):
            order = (old, new, new, old) if turn % 2 == 0 else (new, old, old, new)
            took = [nanos(cpu, programs, day, ops) for programs in order]
            if len({digest for _, digest in took}) != 1:
                raise No("trades differently")
            (a, _), (b, _), (c, _), (d, _) = took
            gain = math.log(a * d / (b * c)) / 2
            out.append(gain if turn % 2 == 0 else -gain)
        return out
    with concurrent.futures.ThreadPoolExecutor(len(CPUS)) as pool:
        return [gain for lane_ in pool.map(lane, CPUS) for gain in lane_]


def crowded():
    """A made-up day: orders wait at a great many prices, or in one long
    queue, then come and go among them. What is quick only because a real
    market is narrow, its queues short or its traders few, shows here."""
    path = WORK / "crowded-2.ops"
    if path.exists():
        return str(path)
    dice, asks, waiting = random.Random(1), [], []

    def ask(kind, buy, price, number, trader):
        asks.append(struct.pack("<BBHIQQII", kind, buy, 0, price, 1, number, trader, 0))
    for turn in range(4 * CROWD):
        if turn < 2 * CROWD or turn % 2:
            buy = dice.random() < 0.5
            away = 0 if dice.random() < 0.5 else dice.randrange(1, 10**6)
            order = (buy, 10**6 + (-away if buy else away + 1), turn + 1, dice.randrange(1, CROWD))
            waiting.append(order)
            ask(0, *order)
        else:
            at = dice.randrange(len(waiting))
            waiting[at], waiting[-1] = waiting[-1], waiting[at]
            ask(2, *waiting.pop())
    path.write_bytes(b"".join(asks))
    return str(path)


def middle(gains):
    """The median and its standard error."""
    dice = random.Random(1)
    again = [statistics.median(dice.choices(gains, k=len(gains))) for _ in range(2000)]
    return statistics.median(gains), statistics.stdev(again)


def faster(gain):
    return math.expm1(gain)


def long_race(old, new, day, tries):
    """Both layouts. Returns the numbers and the least the gain could be."""
    gains, by = [], {}
    for layout in LAYOUTS:
        some = race(build(old, layout, "race"), build(new, layout, "race"), day, **LONG)
        by[layout], gains = round(faster(middle(some)[0]), 5), gains + some
    gain, error = middle(gains)
    z = statistics.NormalDist().inv_cdf(1 - 0.05 / tries)
    return {"faster": round(faster(gain), 5), "at_least": round(faster(gain - z * error), 5),
            "error": round(error, 5), "groups": len(gains), "by_layout": by}


def checks(at):
    env = {"CARGO_TARGET_DIR": str(WORK / "checks"), "PROPTEST_DISABLE_FAILURE_PERSISTENCE": "1"}
    crates = ["-p", "laicai-market", "-p", "laicai-book"]
    for name, command in {
        "rustfmt": ["cargo", "fmt", "--check", *crates],
        "clippy": ["cargo", "clippy", "--quiet", *crates, "--all-targets", "--", "-D", "warnings"],
        "a test": ["cargo", "test", "--quiet", *crates],
    }.items():
        code, out, said = run(*command, cwd=at, **env)
        if code:
            lines = re.findall(r"^(?:error.*|Diff in.*|test .*FAILED|\s+-->.*)", out + said, re.M)
            raise No(f"{name} says no: " + "\n".join(lines[:6]))


def judge(old, before, patch, day, look):
    """Fills in what is known of one patch and stops at the first no."""
    entry = {"patch": pathlib.Path(patch).stem}
    try:
        new = tree("new", "HEAD")
        code, _, said = run("git", "apply", "--3way", pathlib.Path(patch).resolve(), cwd=new)
        if code:
            raise No("does not apply: " + said.strip().split("\n")[-1])
        within_bounds(old, new)
        old_programs, new_programs = build(old, "as released"), build(new, "as released")
        after = says(new_programs, day)
        if after != before:
            raise No("says something else: " + next((a for a, b in zip(after, before) if a != b and " " in a),
                                                    "a different answer or book"))
        gain, error = middle(race(old_programs, new_programs, day, **SCREEN))
        entry["looked"] = {"faster": round(faster(gain), 5), "error": round(error, 5)}
        if gain < math.log1p(WORTH_A_LOOK):
            raise No("not faster in a short race")
        if look:
            return entry
        checks(new)
        gain, _ = middle(race(old_programs, new_programs, crowded(), **CROWDED))
        entry["crowded"] = round(faster(gain), 5)
        if gain < -SLOWER:
            raise No("slower in a crowded market")
        entry["raced"] = long_race(old, new, day, TRIES)
        if entry["raced"]["at_least"] < WORTH:
            raise No("may be less than 1% faster")
        if min(entry["raced"]["by_layout"].values()) < WORTH:
            raise No("faster only in one layout")
        entry["kept"] = True
    except No as why:
        entry |= {"kept": False, "why": str(why)}
    return entry


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("what", choices=["try", "look", "compare"])
    parser.add_argument("day")
    parser.add_argument("rest", nargs="+", metavar="patch or commit")
    args = parser.parse_args()
    day = str(pathlib.Path(args.day).resolve())
    if args.what == "compare":
        old, new = tree("old", args.rest[0]), tree("new", args.rest[1])
        try:
            print(json.dumps(long_race(old, new, day, 1)))
        except No as why:
            raise SystemExit(str(why)) from None
        return
    old = tree("old", "HEAD")
    before = says(build(old, "as released"), day)
    if any(" " in said for said in before):
        raise SystemExit(f"the last commit does not run: {before}")
    WORK.mkdir(parents=True, exist_ok=True)
    parent = run("git", "rev-parse", "--short", "HEAD")[1].strip()
    for patch in args.rest:
        entry = {"parent": parent, **judge(old, before, patch, day, args.what == "look")}
        with open(WORK / "results.jsonl", "a") as results:
            results.write(json.dumps(entry) + "\n")
        print(json.dumps(entry), flush=True)


if __name__ == "__main__":
    main()
