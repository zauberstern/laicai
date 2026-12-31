#!/usr/bin/env python3
"""The testing campaign: laicai's binary against judges that share none of its code.

    scripts/campaign/run.py [--minutes 2] [--seed 0] [--only market,net,...]
    scripts/campaign/run.py --only net --seed 1234 --cases 1    one case again

    market       a day of orders, killed at random, against a second telling in Python
    net          who can cancel how much, against a linear solver
    odds         prices that contradict each other, against the same
    deleverage   who gives up what, against the same
    drafts       figures quoted for the wrong day, through the server
    hostile      spoiled files for every command that reads one

net, odds and deleverage need numpy and scipy. Cases are numbered, and a number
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
import sys
import tempfile
import time

HERE = pathlib.Path(__file__).resolve().parent
KINDS = {"market": "market", "net": "outsiders", "odds": "outsiders", "deleverage": "outsiders", "drafts": "drafts", "hostile": "hostile"}


def case(kind, laicai, seed):
    module = importlib.import_module(KINDS[kind])
    judge = getattr(module, kind if KINDS[kind] == "outsiders" else "one")
    with tempfile.TemporaryDirectory() as room:
        try:
            judge(laicai, pathlib.Path(room), seed)
        except Exception as why:  # a judge that falls over has found something too
            return kind, seed, f"{type(why).__name__}: {why}"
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
