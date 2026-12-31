#!/usr/bin/env python3
"""The testing campaign: laicai's binary against judges that share none of its code.

    scripts/campaign/run.py [--minutes 2] [--seed 0] [--only market,net,...]
    scripts/campaign/run.py --only net --seed 1234 --cases 1    one case again

    market       a day of orders, killed at random, against a second telling in Python
    net          who can cancel how much, against a linear solver
    odds         prices that contradict each other, against the same
    deleverage   who gives up what, against the same
    pay          a day of payments that wait for each other, booked again and killed
    owners       companies that own each other, against a table of equations
    drafts       figures quoted for the wrong day, through the server
    hostile      spoiled files for every command that reads one

It needs numpy and scipy. Cases are numbered, and a number
always makes the same files. docs/design/0007-the-campaign.md says why
these.
"""

import argparse
import collections
import concurrent.futures
import importlib
import multiprocessing
import os
import pathlib
import signal
import sys
import tempfile
import time

HERE = pathlib.Path(__file__).resolve().parent
KINDS = {"market": "market", "net": "outsiders", "odds": "outsiders", "deleverage": "outsiders", "pay": "houses", "owners": "houses", "drafts": "drafts", "hostile": "hostile"}


LONGEST = 30  # seconds, for a case that takes one


def give_up(*_):
    raise TimeoutError(f"no answer after {LONGEST} seconds")


def stop(process):
    """Ends a laicai that its judge walked away from."""
    try:
        if os.waitpid(process, os.WNOHANG) == (0, 0):
            os.kill(process, signal.SIGKILL)
            os.waitpid(process, 0)
    except ChildProcessError:
        pass  # it had ended, as nearly all have


def case(kind, laicai, seed):
    """What is wrong with laicai in this case, if anything."""
    module = importlib.import_module(KINDS[kind])
    judge = getattr(module, kind if hasattr(module, kind) else "one")
    with tempfile.TemporaryDirectory() as room, tempfile.TemporaryDirectory() as beside:
        # A question that takes twenty seconds of thinking has gone round in a circle.
        bounded, begun = pathlib.Path(beside) / "laicai", pathlib.Path(beside) / "begun"
        begun.touch()
        bounded.write_text(f'#!/bin/sh\necho $$ >> "{begun}"\nulimit -t 20\nexec "{pathlib.Path(laicai).resolve()}" "$@"\n')
        bounded.chmod(0o755)
        # And one that never answers is as wrong as one that lies.
        signal.signal(signal.SIGALRM, give_up)
        signal.alarm(LONGEST)
        try:
            judge(str(bounded), pathlib.Path(room), seed)
        except Exception as why:  # a judge that falls over has found something too
            return kind, seed, f"{type(why).__name__}: {why}"
        finally:
            signal.alarm(0)
            for left in begun.read_text().split():
                stop(int(left))
    return kind, seed, None


def main():
    args = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    args.add_argument("--minutes", type=float, default=2)
    args.add_argument("--seed", type=int, default=0)
    args.add_argument("--cases", type=int)
    args.add_argument("--only", default=",".join(KINDS))
    args.add_argument("--laicai", default=str(HERE.parents[1] / "target/release/laicai"))
    args = args.parse_args()
    kinds = args.only.split(",")
    until, done, bad = time.monotonic() + args.minutes * 60, collections.Counter(), collections.Counter()
    # A fresh interpreter for each worker: numpy's threads and fork do not mix.
    context = multiprocessing.get_context("spawn")
    with concurrent.futures.ProcessPoolExecutor(os.cpu_count(), mp_context=context) as pool:
        seed, waiting = args.seed, set()
        more = lambda: time.monotonic() < until and (args.cases is None or seed < args.seed + args.cases)
        while waiting or more():
            while more() and len(waiting) < 4 * os.cpu_count():
                waiting |= {pool.submit(case, kind, args.laicai, seed) for kind in kinds}
                seed += 1
            ready, waiting = concurrent.futures.wait(waiting, return_when="FIRST_COMPLETED")
            for kind, at, why in (one.result() for one in ready):
                done[kind] += 1
                if why:
                    bad[kind] += 1
                    if bad[kind] <= 3:
                        print(f"{kind}, case {at}: {why[:1500]}", flush=True)
    for kind in kinds:
        print(f"{kind}: {done[kind]:,} cases, {bad[kind]} wrong")
    sys.exit(bool(bad))


if __name__ == "__main__":
    os.environ.setdefault("OMP_NUM_THREADS", "1")
    sys.path.insert(0, str(HERE))
    os.environ["PYTHONPATH"] = str(HERE)
    main()
