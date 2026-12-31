#!/usr/bin/env python3
"""Who judges the judges: spoils laicai on purpose and counts what the campaign notices.

    python3 scripts/defects.py survey       once, for every state of the code
    scripts/campaign/judges.py [--cases 40] [--only market,net,...]

The survey leaves a laicai with every small defect in it and none switched on.
For each judge this asks which defects its cases walk past, switches those on
one at a time, and lists the ones the judge never notices. A judge that
notices little is a judge to distrust. `hostile` only looks for crashes, so it
is not asked.
"""

import argparse
import concurrent.futures
import json
import multiprocessing
import os
import pathlib
import sys
import tempfile

HERE = pathlib.Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
sys.path.insert(0, str(HERE.parent))
import defects  # noqa: E402
import run  # noqa: E402

PLANTED = str(defects.BUILD / "release/laicai")


def walked(kind, seed):
    with tempfile.NamedTemporaryFile() as notes:
        os.environ["LAICAI_NOTES"] = notes.name
        try:
            wrong = run.case(kind, PLANTED, seed)[2]
        finally:
            del os.environ["LAICAI_NOTES"]
        ways = {tuple(line.split()) for line in pathlib.Path(notes.name).read_text().splitlines()}
    return wrong, {2 * int(site) + (honest == "false") for site, honest in ways}


def noticed(kind, defect, seeds):
    os.environ["LAICAI_DEFECT"] = str(defect)
    try:
        return next((seed for seed in seeds if run.case(kind, PLANTED, seed)[2]), None)
    finally:
        del os.environ["LAICAI_DEFECT"]


def main():
    args = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    args.add_argument("--cases", type=int, default=40)
    args.add_argument("--only", default="market,net,odds,deleverage,pay,owners,drafts")
    args = args.parse_args()
    planted = defects.WORK / "sites.json"
    if not planted.exists():
        sys.exit("run scripts/defects.py survey first")
    planted = json.loads(planted.read_text())
    if planted["code"] != defects.sources(defects.ROOT):
        sys.exit("the code has changed since the survey: run it again")
    sites = planted["sites"]
    with concurrent.futures.ProcessPoolExecutor(os.cpu_count(), mp_context=multiprocessing.get_context("spawn")) as pool:
        for kind in args.only.split(","):
            met = {}
            for seed, (wrong, ways) in enumerate(pool.map(walked, [kind] * args.cases, range(args.cases))):
                if wrong:
                    sys.exit(f"{kind}, case {seed}: wrong before any defect is in: {wrong[:500]}")
                for defect in ways:
                    met.setdefault(defect, []).append(seed)
            found = {d: pool.submit(noticed, kind, d, seeds) for d, seeds in sorted(met.items())}
            missed = [d for d, f in found.items() if f.result() is None]
            print(f"{kind}: noticed {len(met) - len(missed)} of the {len(met)} defects its {args.cases} cases walk past", flush=True)
            for defect in missed:
                print("    " + defects.describe(sites, defect))


if __name__ == "__main__":
    os.environ.setdefault("OMP_NUM_THREADS", "1")
    os.environ["PYTHONPATH"] = f"{HERE}{os.pathsep}{HERE.parent}"
    main()
