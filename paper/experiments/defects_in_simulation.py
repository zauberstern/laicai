#!/usr/bin/env python3
"""How much does the simulator notice? Plants defects and lets it look.

    paper/experiments/defects_in_simulation.py paper/data/defects.json

`scripts/defects.py` hands every one-line `if` of laicai to a switch, in a copy,
and asks the test suite which defects it catches. This asks the simulator alone.
The defects are all those in the crates that decide what may be booked, said or
signed (gate, flow, seal, and the book's own rules), none chosen by hand. One
that makes no difference in the first eight seeds is set aside: the simulator
never went that way. Every other one gets seeds 1, 2, 3 ... until a promise is
broken, the program dies, or eight have passed. Those that remain are then
given to the test suite.
"""

import concurrent.futures
import json
import os
import pathlib
import subprocess
import sys

sys.path.insert(0, str(pathlib.Path(__file__).resolve().parents[2] / "scripts"))
import defects as planted

SEEDS = 8
WHERE = ("crates/laicai-gate/src/", "crates/laicai-flow/src/", "crates/laicai-seal/src/",
         "crates/laicai-book/src/book.rs")


def simulate(program, seed, limit, **env):
    """Whether seed `seed` passes: true, or how it ended."""
    try:
        done = subprocess.run([program, "sim", "--seed", str(seed)], env={**os.environ, **env},
                              capture_output=True, text=True, errors="replace", timeout=limit)
    except subprocess.TimeoutExpired:
        return "never ended"
    if done.returncode == 0 and " 0 violations" in done.stdout:
        return True
    return "violation" if "violation" in done.stdout else "died"


def caught_at(program, defect):
    for seed in range(1, SEEDS + 1):
        ended = simulate(program, seed, 90, LAICAI_DEFECT=str(defect))
        if ended is not True:
            return {"seed": seed, "how": ended}
    return None


def main(out):
    planted.WORK.mkdir(parents=True, exist_ok=True)
    planted.copy_tree()
    sites = planted.plant()
    subprocess.run(["cargo", "build", "--release", "--quiet", "-p", "laicai"], cwd=planted.TREE, check=True,
                   env={**os.environ, "CARGO_TARGET_DIR": str(planted.BUILD)})
    program = str(planted.BUILD / "release/laicai")
    notes = planted.WORK / "reach"
    notes.unlink(missing_ok=True)
    for seed in range(1, SEEDS + 1):
        assert simulate(program, seed, 90, LAICAI_NOTES=str(notes)) is True, "it fails with no defect in"
    ways = {tuple(line.split()) for line in notes.read_text().splitlines()}
    reached = {2 * int(site) + (honest == "false") for site, honest in ways}
    ours = [d for d in range(2 * len(sites)) if sites[d // 2]["file"].startswith(WHERE)]
    tried = [d for d in ours if d in reached]
    print(f"{len(ours)} defects, {len(tried)} of them on the simulator's way", flush=True)
    with concurrent.futures.ThreadPoolExecutor(planted.CORES) as pool:
        by_sim = dict(zip(tried, pool.map(lambda d: caught_at(program, d), tried)))
    left = [d for d in ours if not by_sim.get(d)]
    print(f"{len(ours) - len(left)} caught by the simulator", flush=True)
    programs = planted.build()
    with concurrent.futures.ThreadPoolExecutor(planted.CORES) as pool:
        known = dict(zip(programs, pool.map(planted.notes_of, programs, programs.values())))
    known = {name: k for name, k in known.items() if k["passed"]}
    by_tests = planted.catches(left, known)
    rows = [{"defect": planted.describe(sites, d), "reached": d in reached, "simulator": by_sim.get(d),
             "tests": by_tests[d][0] if d in by_tests else None} for d in ours]
    pathlib.Path(out).write_text("[\n" + ",\n".join(map(json.dumps, rows)) + "\n]\n")
    print(f"{len(by_tests)} more by the tests, {len(left) - len(by_tests)} by neither")


if __name__ == "__main__":
    main(sys.argv[1])
