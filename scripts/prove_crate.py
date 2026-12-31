#!/usr/bin/env python3
"""Runs a crate's Kani proofs and does not take their word for it.

    scripts/prove_crate.py laicai-gate            what scripts/prove.sh does for each
    scripts/prove_crate.py laicai-gate a_split    the proofs with that in their name

A proof can succeed and say nothing: its assumptions contradict each other,
or it returns before it asserts, or what it is about was stubbed out. Kani
calls all of these successful. So here

- every proof has to say, with `kani::cover!`, what it means to reach, and
  one that does not reach all of it fails;
- so does one with an assertion that nothing ever gets to;
- nothing may be stubbed out or expected to panic.

What a proof assumes and asserts is for a person to read. One that assumes its
own conclusion passes, and so does one with no assertion: some proofs only
show that the code does not panic.

(After the cheating that VeruSAGE found in proofs written by models,
https://arxiv.org/abs/2512.18436.)
"""

import json
import pathlib
import re
import subprocess
import sys
import tempfile

ROOT = pathlib.Path(__file__).resolve().parent.parent


def hollow(proof):
    """What is wrong with a proof that Kani calls successful."""
    attributes, covers = proof["attributes"], proof["covers"]
    if attributes["should_panic"]:
        yield "succeeds because something fails"
    if attributes["stubs"] or attributes["verified_stubs"]:
        yield "puts something else in the place of the code"
    if covers["total"] == 0:
        yield "does not say what it reaches: add a `kani::cover!`"
    elif len(covers["satisfied"]) != covers["total"]:
        yield f"reaches {len(covers['satisfied'])} of the {covers['total']} things it says it does"
    # Kani names an assertion by the function it is in. One in the code under
    # proof may well be out of reach; that is often the point. So may one of a
    # type that a proof uses, which a proof of a small case has no use for.
    for check in proof["checks"]["unreachable"]:
        if re.search(r"\bproofs::[a-z]", check):
            yield f"never gets to an assertion of its own, {check}"


def main():
    crate, *one = sys.argv[1:]
    with tempfile.TemporaryDirectory() as scratch:
        results = pathlib.Path(scratch) / "results.json"
        # Two solvers at a time: each can take a few gigabytes. The order book's
        # take up to 13 each, so run nothing beside them.
        jobs = "1" if crate == "laicai-market" else "2"
        command = ["cargo", "kani", "-p", crate, "-j", jobs, "--output-format", "terse",
                   "-Z", "export-json", "--export-json", results]
        command += [arg for name in one for arg in ("--harness", name)]
        if subprocess.run(command, cwd=ROOT).returncode != 0:
            sys.exit(f"{crate}: not everything is proved")
        proofs = json.loads(results.read_text())["harnesses"]
    if not proofs:
        sys.exit(f"{crate}: Kani found no proofs")
    wrong = [f"{proof['name']} {why}" for proof in proofs for why in hollow(proof)]
    if wrong:
        sys.exit("\n".join(wrong))
    print(f"{crate}: {len(proofs)} proofs, and each reaches what it says")


if __name__ == "__main__":
    main()
