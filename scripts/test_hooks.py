#!/usr/bin/env python3
"""Proves the agent hooks and the seed runner object when they should.

scripts/gates.py does this for the code gates by planting defects in the
tree. This works in a throwaway repository with a stand-in for cargo, so it
takes seconds and is safe to run in the middle of an edit.
"""

import json
import os
import pathlib
import shutil
import subprocess
import sys
import tempfile

ROOT = pathlib.Path(__file__).resolve().parent.parent
failures = 0


def expect(what, wanted, done):
    global failures
    ok = done.returncode == wanted
    failures += not ok
    print(f"  {'ok  ' if ok else 'FAIL'}  {what}")
    if not ok:
        print(f"        exit {done.returncode}, wanted {wanted}: {(done.stderr or done.stdout).strip()[:300]}")


def git(repo, *args):
    subprocess.run(["git", "-C", repo, *args], check=True, capture_output=True)


def program(path, text):
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(text)
    path.chmod(0o755)


with tempfile.TemporaryDirectory() as scratch:
    scratch = pathlib.Path(scratch).resolve()
    repo, tree = scratch / "repo", scratch / "worktree"
    shutil.copytree(ROOT / "scripts", repo / "scripts", ignore=shutil.ignore_patterns("__pycache__"))
    program(repo / "scripts/arch.py", "")
    (repo / "crates").mkdir()
    (repo / "crates/a.rs").write_text("fn a() {}\n")
    (repo / ".gitignore").write_text("/target\n")
    # Says each call out loud in a file; clippy complains when told to.
    program(scratch / "bin/cargo", '#!/bin/sh\necho "$1" >> "$CARGO_CALLS"\n[ "$1" = clippy ] && [ -n "$CLIPPY_SAYS" ] && echo "$CLIPPY_SAYS" >&2\nexit 0\n')
    git(scratch, "init", "-q", "-b", "main", str(repo))
    for key, value in (("user.name", "t"), ("user.email", "t@example.invalid"), ("commit.gpgsign", "false")):
        git(repo, "config", key, value)
    git(repo, "add", "-A")
    git(repo, "commit", "-qm", "start")
    git(repo, "update-ref", "refs/remotes/origin/main", "HEAD")
    git(repo, "worktree", "add", "-q", "-b", "side", str(tree))

    calls = scratch / "calls"
    env = {k: v for k, v in os.environ.items() if k != "ALLOW_GATE_EDIT"}
    env |= {"PATH": f"{scratch / 'bin'}:{env['PATH']}", "CLAUDE_PROJECT_DIR": str(repo), "CARGO_CALLS": str(calls)}

    def hook(name, event, **extra):
        return subprocess.run(
            [repo / "scripts/hooks" / name], input=json.dumps(event), env=env | extra, cwd=repo, capture_output=True, text=True
        )

    def edit(path, **extra):
        return hook("gate-lock.sh", {"tool_input": {"file_path": str(path)}}, **extra)

    def stop(where=repo, active=False, **extra):
        calls.write_text("")
        return hook("verify-on-stop.sh", {"cwd": str(where), "stop_hook_active": active}, **extra)

    print("The gate lock")
    expect("source can be edited", 0, edit(repo / "crates/a.rs"))
    for gate in ("clippy.toml", ".claude/settings.json", ".github/workflows/ci.yml", "scripts/hooks/gate-lock.sh", "scripts/sim.sh", "scripts/test_hooks.py"):
        expect(f"{gate} is locked", 2, edit(repo / gate))
    expect("a gate in another worktree is locked", 2, edit(tree / "scripts/gates.py"))
    expect("a gate reached the long way round is locked", 2, edit(repo / "crates/../scripts/gates.py"))
    expect("another project's clippy.toml is not ours to lock", 0, edit(scratch / "clippy.toml"))
    expect("a person can open the lock", 0, edit(repo / "clippy.toml", ALLOW_GATE_EDIT="1"))

    print("The stop check")
    expect("an untouched tree stops freely", 0, stop())
    (repo / "crates/a.rs").write_text("fn b() {}\n")
    expect("a clean change passes", 0, stop())
    done = stop()
    expect("and passes again", 0, done)
    done.returncode = int("clippy" in calls.read_text())
    expect("without running clippy twice on the same tree", 0, done)
    (repo / "crates/a.rs").write_text("fn c() {}\n")
    expect("a clippy complaint sends the agent back", 2, stop(CLIPPY_SAYS="warning: no"))
    expect("but never twice in a row", 0, stop(active=True, CLIPPY_SAYS="warning: no"))
    git(repo, "commit", "-qam", "hide it")
    expect("committing the change does not hide it", 2, stop(CLIPPY_SAYS="warning: no"))
    expect("the fixed tree passes", 0, stop())
    # An edit of the same size in the same instant as the commit: git can
    # only tell by the index being no newer than the file.
    source, index = repo / "crates/a.rs", repo / ".git/index"
    git(repo, "config", "core.trustctime", "false")
    then = source.stat().st_mtime_ns - 60 * 10**9
    os.utime(source, ns=(then, then))
    git(repo, "add", "-A")
    source.write_text("fn x() {}\n")
    for path in (source, index):
        os.utime(path, ns=(then, then))
    expect("an edit too quick for git's clock is still seen", 2, stop(CLIPPY_SAYS="warning: no"))
    for lint in ("#[allow(dead_code)]", "#[expect(dead_code)]", "#[cfg_attr(test, allow(dead_code))]"):
        (repo / "crates/new.rs").write_text(f"{lint}\nfn d() {{}}\n")
        expect(f"{lint} in a new file is refused", 2, stop())
    (repo / "crates/new.rs").unlink()
    (tree / "crates/a.rs").write_text("fn e() {}\n")
    expect("work in another worktree is checked there", 2, stop(tree, CLIPPY_SAYS="warning: no"))

    print("The seed runner")

    def seeds(script, *args):
        program(scratch / "laicai", f"#!/bin/sh\n{script}\n")
        return subprocess.run(
            [repo / "scripts/sim.sh", *args], env=env | {"LAICAI": str(scratch / "laicai")}, capture_output=True, text=True
        )

    clean = 'echo "1 seeds, 500 ticks each, 9 tool calls, 1 disk faults, 0 violations"'
    expect("clean seeds pass", 0, seeds(clean, "9", "90"))
    expect("one bad seed fails the run", 1, seeds(f'[ "$3" = 95 ] && {{ echo "seed 95 tick 3: M1"; exit 1; }}; {clean}', "9", "90"))
    expect("a seed that dies without a word fails the run", 1, seeds(f'[ "$3" = 95 ] && exit 0; {clean}', "9", "90"))
    expect("no seeds is not a pass", 2, seeds(clean, "0"))

print()
if failures:
    sys.exit(f"{failures} check(s) failed")
print("every hook objects when it should")
