#!/usr/bin/env python3
"""Asks one client the same questions in offices of growing size.

For each size, scripts/corpus.py writes a synthetic office whose first
client is the same in all of them, and a server opened on that file is
asked for that client's net asset value, exposure and transactions. If a
call costs more in the larger office, something in it is reading other
people's books. Prints one JSON document; scripts/bench.sh saves it as
target/scale.json.
"""

import json
import pathlib
import subprocess
import tempfile
import time

import load_sweep
from load_sweep import LAICAI, ROOT

CLIENTS = (250, 1000, 4000)
TOOLS = ("nav", "exposure", "transactions")


def main():
    subprocess.run(["cargo", "build", "--quiet", "--release", "-p", "laicai"], cwd=ROOT, check=True)
    token = subprocess.run(
        [LAICAI, "token", "--demo-keys", "--cell", "1"], capture_output=True, text=True, check=True
    ).stdout.strip()
    rows = []
    with tempfile.TemporaryDirectory() as scratch:
        for clients in CLIENTS:
            office = pathlib.Path(scratch) / f"office-{clients}.json"
            with office.open("w") as out:
                subprocess.run([ROOT / "scripts" / "corpus.py", "--clients", str(clients)], stdout=out, check=True)
            started = time.perf_counter()
            said = subprocess.run([LAICAI, "check-office", office], capture_output=True, text=True, check=True).stdout
            row = {
                "clients": clients,
                "bytes": office.stat().st_size,
                "accounts": int(said.split(" accounts")[0].split()[-1]),
                "open_ms": round((time.perf_counter() - started) * 1000),
            }
            server, address = load_sweep.serve(["--office", str(office)])
            try:
                for tool in TOOLS:
                    seen = load_sweep.measure(address, token, 1, tool)
                    row[tool] = {"p50_us": seen["p50_us"], "p99_us": seen["p99_us"]}
            finally:
                server.kill()
                server.wait()
            rows.append(row)
    print(json.dumps({"seconds": load_sweep.SECONDS, "sizes": rows}, indent=1))


if __name__ == "__main__":
    main()
