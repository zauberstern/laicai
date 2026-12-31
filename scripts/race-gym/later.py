#!/usr/bin/env python3
"""Days that no agent for the execution task has played: 17 October to 28 December 2026.

    later.py DIRECTORY DAY...

The benchmark's own source has no days left that are fresh. These come from
the record that `scripts/lag` uses, where every market lasts five minutes
and not fifteen, and are cut with the same two scripts: one market in three, the one that opens
on the quarter of an hour, from a second after it opens to its close, with
what waits within ten cents of the middle price. Writes DIRECTORY/DAY.day.
"""

import datetime
import pathlib
import subprocess
import sys

ROUND = 300_000  # What a market lasts, in milliseconds.
# What `gymday.py` allows a game at its start and at its end.
FIRST, LAST = 3_000, 31_001

LAG = pathlib.Path(__file__).resolve().parents[1] / "lag"


def main(directory, days):
    directory = pathlib.Path(directory)
    directory.mkdir(parents=True, exist_ok=True)
    for day in days:
        if (directory / f"{day}.day").exists():
            continue
        cut = directory / f"{day}-cut"
        cut.mkdir(exist_ok=True)
        subprocess.run([sys.executable, LAG / "top.py", day, cut], check=True)
        midnight = int(datetime.datetime.fromisoformat(day + "T00:00:00+00:00").timestamp() * 1000)
        with open(cut / "moves.csv", "w") as moves:
            print("day,t,kind", file=moves)
            for opens in range(midnight, midnight + 86_400_000, 3 * ROUND):
                for at in (opens + FIRST, opens + ROUND - LAST - 1):
                    print(f"{day},{at},whole", file=moves)
        subprocess.run([sys.executable, LAG / "gymday.py", day, cut, directory], check=True)
        (directory / f"{day}.games.json").unlink()
        for file in cut.iterdir():
            file.unlink()
        cut.rmdir()


if __name__ == "__main__":
    if len(sys.argv) < 3:
        sys.exit(__doc__)
    main(sys.argv[1], sys.argv[2:])
