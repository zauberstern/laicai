#!/usr/bin/env python3
"""Checks that the crates depend on each other the way the design says.

The table below is the architecture. An edge that is not in it fails the
build, and adding one here is a design decision: it needs its reason in
docs/design/0001-architecture.md in the same change.

Reads `cargo metadata` itself, or a metadata JSON file given as the first
argument (the gate self-test uses that to plant a forbidden edge).
"""

import json
import subprocess
import sys

ALLOWED = {
    "laicai-core": set(),
    "laicai-book": {"laicai-core"},
    "laicai-lens": {"laicai-core"},
    "laicai-seal": {"laicai-core"},
    "laicai-proof": {"laicai-core"},
    "laicai-flow": {"laicai-core"},
    "laicai-market": {"laicai-core", "laicai-book"},
    "laicai-gate": {"laicai-core", "laicai-book", "laicai-flow"},
    "laicai-wire": {"laicai-core", "laicai-book", "laicai-lens", "laicai-seal", "laicai-flow", "laicai-gate"},
    "laicai-sim": {"laicai-core", "laicai-book", "laicai-lens", "laicai-seal", "laicai-flow", "laicai-gate", "laicai-wire"},
    "laicai": {"laicai-core", "laicai-book", "laicai-flow", "laicai-market", "laicai-proof", "laicai-seal", "laicai-sim", "laicai-wire"},
}


def main():
    if len(sys.argv) > 1:
        metadata = json.load(open(sys.argv[1]))
    else:
        out = subprocess.run(
            ["cargo", "metadata", "--format-version", "1", "--no-deps"],
            capture_output=True, text=True, check=True,
        ).stdout
        metadata = json.loads(out)

    problems = []
    for package in metadata["packages"]:
        name = package["name"]
        if name not in ALLOWED:
            problems.append(f"{name}: a crate the architecture does not know")
            continue
        # Dev-dependencies are tests reaching for fixtures, not architecture.
        used = {d["name"] for d in package["dependencies"] if d["name"].startswith("laicai") and d.get("kind") != "dev"}
        for extra in sorted(used - ALLOWED[name]):
            problems.append(f"{name} -> {extra}: not an edge in the design")
    for line in problems:
        print(line, file=sys.stderr)
    sys.exit(1 if problems else 0)


if __name__ == "__main__":
    main()
