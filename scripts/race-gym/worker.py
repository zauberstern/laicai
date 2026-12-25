"""What every runner of the race does: get ready, then on each line of its
standard input do one turn's work and print how long it took."""

import json
import sys
import time

STEPS = 64  # Steps of every environment in one piece of work ...
LENGTH = 64  # ... and in one update of a network.
TURN = 4.0  # A turn is as many pieces as it takes to fill this many seconds.


def serve(go, about):
    """`go()` does one piece and returns how many steps it was."""
    go()  # Compiles, where there is something to compile.
    go()
    print(json.dumps({"ready": True, **about}), flush=True)
    for line in sys.stdin:
        if line.strip() != "go":
            break
        steps, began = 0, time.perf_counter()
        while (took := time.perf_counter() - began) < TURN:
            steps += go()
        print(json.dumps({"steps": steps, "seconds": round(took, 4)}), flush=True)
