#!/usr/bin/env python3
"""Runs a crate's Kani proofs and does not take their word for it.

    scripts/prove_crate.py laicai-gate            what scripts/prove.sh does for each
    scripts/prove_crate.py laicai-gate a_split    the proofs with that in their name

A proof can succeed and say nothing: its assumptions contradict each other,
or it returns before it asserts, or it was told what to conclude. Kani calls
all of these successful. So here

- every proof has to say, with `kani::cover!`, what it means to reach, and
  one that does not reach all of it fails, or that narrows down what it is
  about once it has said so;
- nothing may be stubbed out, assumed false or expected to panic.

(After the cheating that VeruSAGE found in proofs written by models,
https://arxiv.org/abs/2512.18436.)
"""

import pathlib
import re
import subprocess
import sys

ROOT = pathlib.Path(__file__).resolve().parent.parent

FORBIDDEN = [
    (r"kani::stub", "puts something else in the place of the code"),
    (r"kani::should_panic", "succeeds because something fails"),
    (r"kani::assume\(\s*false", "assumes what cannot be, and all follows"),
    (r"any_where\(\s*\|[^|]*\|\s*false", "assumes what cannot be, and all follows"),
]


def cheats(crate):
    for file in sorted((ROOT / "crates" / crate / "src").rglob("*.rs")):
        text = file.read_text()
        for pattern, why in FORBIDDEN:
            for found in re.finditer(pattern, text):
                line = text.count("\n", 0, found.start()) + 1
                yield f"{file.relative_to(ROOT)}:{line}: `{found.group()}` {why}"


def early(crate):
    """Functions that go on narrowing down what they are about after they have
    said what they reach. What comes later might be reached by nothing."""
    for file in sorted((ROOT / "crates" / crate / "src").rglob("proofs.rs")):
        for function in re.split(r"\bfn (?=\w+)", file.read_text())[1:]:
            before, cover, after = function.rpartition("kani::cover!")
            if cover and re.search(r"kani::(assume|any)|\breturn\b|\belse \{\s*return", after):
                name = re.match(r"\w+", function)[0]
                yield f"{name} assumes or returns after its last `kani::cover!`: put that at the end"


def hollow(harnesses):
    """Of what Kani printed, by harness: which reached too little."""
    for name, said in sorted(harnesses.items()):
        reached = re.search(r"(\d+) of (\d+) cover properties satisfied", said)
        if not reached:
            yield f"{name} does not say what it reaches: add a `kani::cover!`"
        elif reached[1] != reached[2]:
            yield f"{name} reaches {reached[1]} of the {reached[2]} things it says it does"


def by_harness(lines):
    """Kani runs several at once and puts the thread before each line's name."""
    harnesses, current = {}, {}
    for line in lines:
        thread = re.match(r"Thread (\d+): ", line)
        key = thread[1] if thread else "0"
        checking = re.search(r"Checking harness (\S+?)\.\.\.", line)
        if checking:
            current[key] = checking[1]
            harnesses[checking[1]] = ""
            last = key
        elif thread:
            last = key
        if current:
            harnesses[current[last]] += line
    return harnesses


def main():
    crate, *one = sys.argv[1:]
    wrong = [*cheats(crate), *early(crate)]
    # Two solvers at a time: each can take a few gigabytes.
    command = ["cargo", "kani", "-p", crate, "-j", "2", "--output-format", "terse"]
    command += [arg for name in one for arg in ("--harness", name)]
    kani = subprocess.Popen(command, cwd=ROOT, stdout=subprocess.PIPE, text=True)
    lines = []
    for line in kani.stdout:
        lines.append(line)
        print(line, end="", flush=True)
    if kani.wait() != 0:
        sys.exit(f"{crate}: not everything is proved")
    harnesses = by_harness(lines)
    if not harnesses:
        wrong.append(f"{crate}: Kani found no proofs")
    wrong += hollow(harnesses)
    if wrong:
        sys.exit("\n".join(wrong))
    print(f"{crate}: {len(harnesses)} proofs, and each reaches what it says")


if __name__ == "__main__":
    main()
