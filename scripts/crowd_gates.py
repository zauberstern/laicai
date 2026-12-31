#!/usr/bin/env python3
"""Proves that the crowd can object.

Each defect is one that a single client asking one thing after another would
not notice. It is planted in a copy of the tree, and scripts/crowd.sh has to
fail there and say that no order explains an answer, or that the log has lost
one. The tree you are working in is not touched. A few minutes, most of it building.

An answer is lost only if the server dies in the instant between giving it and
keeping it, which is not in every run. So each defect has three minutes, and the
program is built for release, since half a minute of a slow one was often too little.
"""

import os
import pathlib
import shutil
import subprocess
import sys
import tempfile

ROOT = pathlib.Path(__file__).resolve().parent.parent

# (what is broken, file, the code, what it becomes, the test)
DEFECTS = [
    ("a reviewer hears of a decision before it is on the disk", "crates/laicai/src/listen/books.rs",
     "            let answer = hub.decide(&who, ask, held)?;\n",
     "            let answer = hub.decide(&who, ask, held)?;\n"
     "            let _ = reply.send(answer.clone());\n",
     "one_book_explains"),
    ("an answer leaves before the second machine has it", "crates/laicai/src/agree.rs",
     "        self.meeting.1.notify_all();\n        loop {\n",
     "        self.meeting.1.notify_all();\n        if journal > 0 {\n            return Ok(());\n        }\n        loop {\n",
     "each_death_takes_the_machine"),
]


# What the test says when an answer was lost. Any other failure proves nothing.
OBJECTIONS = ("no order of the calls explains", "is not what somebody was told")


def main():
    missed = 0
    with tempfile.TemporaryDirectory() as scratch:
        tree = pathlib.Path(scratch) / "laicai"
        tree.mkdir()
        for name in ("Cargo.toml", "Cargo.lock"):
            shutil.copy(ROOT / name, tree / name)
        for name in ("crates", "examples"):
            shutil.copytree(ROOT / name, tree / name)
        for what, file, code, broken, test in DEFECTS:
            path = tree / file
            original = path.read_text()
            if original.count(code) != 1:
                sys.exit(f"{file}: expected exactly one {code!r}; the code moved, update scripts/crowd_gates.py")
            path.write_text(original.replace(code, broken))
            done = subprocess.run(
                ["cargo", "test", "--release", "--locked", "-p", "laicai", "--test", "crowd", test],
                cwd=tree, capture_output=True, text=True,
                env={**os.environ, "LAICAI_CROWD_SECONDS": "180"},
            )
            path.write_text(original)
            said = done.stdout + done.stderr
            caught = any(objection in said for objection in OBJECTIONS)
            missed += not caught
            print(f"  {'ok  ' if caught else 'FAIL'}  {what}", flush=True)
            if not caught:
                print((done.stdout + done.stderr)[-3000:], file=sys.stderr)
    if missed:
        sys.exit(f"{missed} defect(s) went unnoticed")
    print("the crowd objects")


if __name__ == "__main__":
    main()
