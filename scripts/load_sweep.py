#!/usr/bin/env python3
"""Runs the HTTP server under `laicai load` at rising concurrency.

Two servers are measured: one that keeps its records in memory, and one
that writes its archive and journal to disk and syncs before every reply.
Prints one JSON document; scripts/bench.sh saves it as target/load.json.
"""

import json
import pathlib
import re
import subprocess
import sys
import tempfile

ROOT = pathlib.Path(__file__).resolve().parent.parent
LAICAI = ROOT / "target" / "release" / "laicai"
CONNECTIONS = (1, 4, 16, 64, 256)
SECONDS = 5


def serve(extra):
    """Starts a server on a free loopback port and returns it with its address."""
    server = subprocess.Popen(
        [LAICAI, "serve", "--listen", "127.0.0.1:0", "--demo-keys", *extra],
        stderr=subprocess.PIPE,
        text=True,
    )
    for line in server.stderr:
        found = re.search(r"http://([\d.:]+)/mcp", line)
        if found:
            return server, found.group(1)
    sys.exit("the server did not say where it listens")


def measure(address, token, connections, tool="nav"):
    said = subprocess.run(
        [LAICAI, "load", "--target", address, "--token", token,
         "--connections", str(connections), "--seconds", str(SECONDS), "--tool", tool],
        capture_output=True, text=True, check=True,
    ).stdout
    requests, failed, rate = map(int, re.search(r"(\d+) requests, (\d+) not answered with 200, (\d+) per second", said).groups())
    # Each is followed by its interval, which is not kept.
    p50, p90, p99, p999, worst = (int(re.search(rf"\b{name} (\d+)", said)[1]) for name in ("p50", "p90", "p99", r"p99\.9", "max"))
    if failed:
        sys.exit(f"{failed} of {requests} requests failed at {connections} connections")
    return {"connections": connections, "per_second": rate, "p50_us": p50, "p90_us": p90, "p99_us": p99, "p999_us": p999, "max_us": worst}


def main():
    subprocess.run(["cargo", "build", "--quiet", "--release", "-p", "laicai"], cwd=ROOT, check=True)
    token = subprocess.run(
        [LAICAI, "token", "--demo-keys", "--cell", "1"], capture_output=True, text=True, check=True
    ).stdout.strip()
    report = {"seconds": SECONDS, "tool": "nav"}
    with tempfile.TemporaryDirectory() as scratch:
        for name in ("memory", "durable"):
            rows = []
            for connections in CONNECTIONS:
                # A fresh server and fresh files for every point, so no
                # point inherits a longer log than the one before it.
                files = [f"{scratch}/{name}-{connections}.{kind}" for kind in ("log", "journal")]
                extra = ["--archive", files[0], "--journal", files[1]] if name == "durable" else []
                server, address = serve(extra)
                try:
                    rows.append(measure(address, token, connections))
                finally:
                    server.kill()
                    server.wait()
                for path in files:
                    pathlib.Path(path).unlink(missing_ok=True)
            report[name] = rows
    print(json.dumps(report, indent=1))


if __name__ == "__main__":
    main()
