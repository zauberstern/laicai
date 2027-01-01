#!/usr/bin/env python3
"""Two builds of the server beside each other, on disks of three speeds.

    scripts/threads/race.py --before <laicai> --after <laicai> [--rounds 7]
        [--only crowd,agents,due,replicas] [--out rows.jsonl]

Every arm is a server with its archive and journal on disk, the example
office and `laicai load` asking for `nav`:

- crowd: clients of one agent, each asking again once it is answered;
- agents: the same from several agents, each a load of its own;
- due: requests due at a fixed rate, whoever is late;
- replicas: crowd, with two replicas that need to agree, by majority.

A round runs both builds, in an order drawn at random. A slower disk is this
one with a wait before each sync (power.c). Prints medians and the median of
the ratios with the lowest and the highest, and appends each run to --out.
Linux and a C compiler. Close everything else first.
"""

import argparse
import json
import pathlib
import random
import re
import statistics
import subprocess
import tempfile

from power import HERE, Machine, ROOT

SLOW = (0, 1000, 5000)
ARMS = {
    "crowd": [{"clients": clients} for clients in (1, 8, 64, 256)],
    "agents": [{"agents": 8, "clients": 1}, {"agents": 16, "clients": 4}],
    "due": [{"clients": 256, "rate": rate} for rate in (2000, 6000, 9000)],
    "replicas": [{"replicas": 2, "clients": clients} for clients in (1, 8, 64, 256)],
}


def run(binary, shim, slow, clients, agents=1, rate=0, replicas=0, seconds=1):
    """One server, loaded once. Answers a second, and p50 and p99 in µs."""
    with tempfile.TemporaryDirectory(prefix="laicai-race-") as home:
        home = pathlib.Path(home)
        others = [Machine(home, f"replica{n}", shim, listing=False) for n in range(replicas)]
        server = Machine(home, "server", shim, listing=False)
        try:
            for each in others:
                each.start(binary, "replica", "--listen", "127.0.0.1:PORT", "--to", each.dir, slow=slow)
            named = ",".join(f"127.0.0.1:{each.port}" for each in others)
            server.start(
                binary, "serve", "--listen", "127.0.0.1:PORT", "--office", "examples/office.json", "--demo-keys",
                "--archive", server.dir / "answers.log", "--journal", server.dir / "books.journal",
                *(["--replicas", named] if others else []), slow=slow,
            )
            loads = []
            for agent in range(agents):
                token = subprocess.run(
                    [binary, "token", "--demo-keys", "--cell", "1", "--agent", f"agent{agent}"],
                    capture_output=True, text=True, check=True,
                ).stdout.strip()
                loads.append(subprocess.Popen(
                    [binary, "load", "--target", f"127.0.0.1:{server.port}", "--token", token, "--connections", str(clients),
                     "--seconds", str(seconds), *(["--per-second", str(rate)] if rate else [])],
                    stdout=subprocess.PIPE, text=True,
                ))
            said = [load.communicate()[0] for load in loads]
        finally:
            for each in (server, *others):
                each.end()
    for each in said:
        if ", 0 not answered" not in each:
            raise SystemExit(each)
    got = [[int(re.search(what, each)[1]) for what in (r"(\d+) requests", r"p50 (\d+)", r"p99 (\d+)")] for each in said]
    # Each connection asks for so many seconds from when it is there. The load's
    # own rate also counts the wait for the slowest to connect, at times a second.
    return sum(one[0] for one in got) // seconds, round(statistics.median(one[1] for one in got)), max(one[2] for one in got)


def main():
    want = argparse.ArgumentParser()
    want.add_argument("--before", required=True)
    want.add_argument("--after", required=True)
    want.add_argument("--rounds", type=int, default=7)
    want.add_argument("--only", default=",".join(ARMS))
    want.add_argument("--out")
    want.add_argument("--seed", type=int, default=1)
    want = want.parse_args()
    chance = random.Random(want.seed)
    builds = {"before": want.before, "after": want.after}
    with tempfile.TemporaryDirectory() as made:
        shim = pathlib.Path(made) / "power.so"
        subprocess.run(["cc", "-shared", "-fPIC", "-O2", "-o", shim, HERE / "power.c", "-ldl"], check=True)
        for name in want.only.split(","):
            for slow in SLOW:
                for arm in ARMS[name]:
                    rounds = []
                    for _ in range(want.rounds):
                        rounds.append({b: run(builds[b], shim, slow, **arm) for b in chance.sample(sorted(builds), 2)})
                    if want.out:
                        with open(want.out, "a", encoding="utf-8") as out:
                            for one in rounds:
                                for build, (rate, p50, p99) in one.items():
                                    row = {"what": name, "build": build, "sync_us_more": slow, **arm, "per_second": rate, "p50_us": p50, "p99_us": p99}
                                    out.write(json.dumps(row) + "\n")
                    middle = {b: [round(statistics.median(one[b][n] for one in rounds)) for n in range(3)] for b in builds}
                    ratios = [sorted(one["after"][n] / one["before"][n] for one in rounds) for n in range(3)]
                    told = [f"{statistics.median(r):.2f} ({r[0]:.2f} to {r[-1]:.2f})" for r in ratios]
                    print(f"{name} sync+{slow} {arm}: before {middle['before']} after {middle['after']}; "
                          f"rate x{told[0]}, p50 x{told[1]}, p99 x{told[2]}", flush=True)


if __name__ == "__main__":
    main()
