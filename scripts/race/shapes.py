#!/usr/bin/env python3
"""Loops, spreads and gatherings: laicai against IBM's Snap ML, on speed and on detection.

    scripts/race/shapes.py prepare hi HI-Small_Trans.csv      AMLworld, HI-Small or LI-Small (CDLA-Sharing-1.0)
    scripts/race/shapes.py prepare sc <days>                  the .parquet days stablecoins.py keeps
    scripts/race/shapes.py race hi [--rounds 0,1,2,3,4,5,6,7,8,9]
    scripts/race/shapes.py report                             medians, ratios and their intervals
    scripts/race/shapes.py features hi --side snap --windows paper     or --side snap1 or laicai, or --windows long
    scripts/race/shapes.py tune hi raw laicai.paper laicai.long snap.paper snap.long helped.long
    scripts/race/shapes.py test hi raw laicai snap helped snap1 helped1      the last fifth, once

    needs Python packages snapml, numpy, pandas, lightgbm and scikit-learn (duckdb for the
    stablecoins), and `cargo build --release -p laicai`. Everything it writes goes to
    target/race-shapes, or $LAICAI_SHAPES_DIR. Nothing of the data belongs in the repository.

The side with the first turn changes every round, and every round takes
another stretch of 20,000 payments, the same for both. laicai is timed
inside its own process and Snap ML around its call from Python, which is
its only interface; `report` says what an empty call costs. The windows,
bins and threads of Snap ML are those docs/BENCHMARKS.md explains.
"""

import argparse
import json
import os
import pathlib
import subprocess
import time

import numpy as np

ROOT = pathlib.Path(__file__).resolve().parents[2]
WORK = pathlib.Path(os.environ.get("LAICAI_SHAPES_DIR", ROOT / "target/race-shapes"))
LAICAI = ROOT / "target/release/laicai"
HOUR, DAY = 3600, 86400
STRETCH = 20_000
CORES = len(os.sched_getaffinity(0))
# Where the first round's stretch ends, how far the next is, and the windows in seconds.
RACES = {
    "hi": (1_200_000, 250_000, DAY, 6 * HOUR),
    "li": (1_300_000, 350_000, DAY, 6 * HOUR),
    "sc": (660_000, 33_000, 1200, 1200),
}
# Threads for Snap ML by batch, the fastest for each on data the race does not use.
THREADS = {1: 1, 128: 2, 2048: 4}
WINDOWS = {"paper": (DAY, 6 * HOUR), "long": (4 * DAY, 4 * DAY)}


def data(name):
    # All of it at once: numpy would read a column from the disk at every use.
    return dict(np.load(WORK / f"{name}.npz"))


def prepare(name, source):
    import pandas as pd

    WORK.mkdir(parents=True, exist_ok=True)
    if name == "sc":
        import duckdb

        rows = duckdb.connect().execute(
            f"""select block, usdc, debit, credit, value from read_parquet('{source}/*.parquet')
                where value >= 1 and value < 9007199254740992 and debit <> credit order by block, log"""
        ).fetch_df()
        coin = rows.usdc.astype(int)
        ends = [coin.astype(str) + rows[side].map(lambda b: bytes(b).hex()) for side in ("debit", "credit")]
        numbers, _ = pd.factorize(np.concatenate(ends))
        n = len(rows)
        np.savez(WORK / "sc.npz", t=(rows.block.to_numpy().astype("int64") - int(rows.block.min())) * 12,
                 u=numbers[:n], v=numbers[n:], amt=rows.value.astype("int64").to_numpy(), cur=coin.to_numpy())
        return
    rows = pd.read_csv(source, dtype={"From Bank": str, "To Bank": str})
    t = pd.to_datetime(rows.Timestamp, format="%Y/%m/%d %H:%M") - pd.Timestamp("1970-01-01")
    t = t.dt.total_seconds().astype("int64").to_numpy()
    order = np.argsort(t, kind="stable")
    rows, t, n = rows.iloc[order].reset_index(drop=True), t[order], len(rows)
    ends = [(rows[bank] + "_" + rows[account]).to_numpy(object)
            for bank, account in (("From Bank", "Account"), ("To Bank", "Account.1"))]
    numbers, _ = pd.factorize(np.concatenate(ends))
    paid = rows["Payment Currency"]
    minor = rows["Amount Paid"].to_numpy() * np.where(paid == "Bitcoin", 10**6, 100)
    currency, currencies = pd.factorize(paid)
    np.savez(
        WORK / f"{name}.npz", t=t, u=numbers[:n], v=numbers[n:], cur=currency,
        amt=np.maximum(1, np.rint(minor)).astype("int64"),
        rc=pd.Categorical(rows["Receiving Currency"], categories=currencies).codes,
        fmt=pd.factorize(rows["Payment Format"])[0], y=rows["Is Laundering"].to_numpy(),
        paid=rows["Amount Paid"].to_numpy(), recv=rows["Amount Received"].to_numpy(),
        fb=pd.to_numeric(rows["From Bank"]).to_numpy(), tb=pd.to_numeric(rows["To Bank"]).to_numpy())


def snap_params(threads, within, spread_within, statistics=False):
    bins = [2, 3, 4, 5, 6, 8, 12, 16, 32]
    return {
        "num_threads": threads,
        "vertex_stats": statistics, "vertex_stats_tw": within,
        "vertex_stats_cols": [3, 4], "vertex_stats_feats": list(range(11)),
        "fan": True, "fan_tw": within, "fan_bins": bins,
        "degree": True, "degree_tw": within, "degree_bins": bins,
        "scatter-gather": True, "scatter-gather_tw": spread_within, "scatter-gather_bins": bins[:-1],
        "temp-cycle": True, "temp-cycle_tw": within, "temp-cycle_bins": [2, 3, 4, 5, 6, 7, 8, 9],
        "lc-cycle": False,
    }


def snap(params):
    from snapml import GraphFeaturePreprocessor

    made = GraphFeaturePreprocessor()
    made.set_params(params)
    return made


def matrix(z, a, b):
    """What Snap ML reads: number, payer, payee, time, amount."""
    columns = [np.arange(a, b), *(z[k][a:b] for k in ("u", "v", "t", "amt"))]
    return np.ascontiguousarray(np.stack(columns, 1).astype(np.float64))


def write_csv(path, z, a, b):
    np.savetxt(path, np.stack([z[k][a:b] for k in ("t", "u", "v", "cur", "amt")], 1), fmt="%d",
               delimiter=",", header="time,from,to,currency,amount", comments="")


def race(name, rounds):
    z = data(name)
    first, step, within, spread = RACES[name]

    # How many of laicai's answers of a stretch its bound on work cut short.
    cut = []

    def laicai(warm, start, end):
        path = WORK / f"{name}.csv"
        write_csv(path, z, warm, end)
        done = subprocess.run(
            [LAICAI, "shapes", "--payments", path, "--within", str(within), "--spread-within", str(spread),
             "--longest-loop", "8", "--timed", str(end - start)], capture_output=True, text=True, check=True)
        path.unlink()
        took, whole = np.array(done.stdout.split(), dtype=float).reshape(-1, 2).T
        cut.append(int((whole == 0).sum()))
        # A batch is so many answers one after another: it has no quicker way.
        return {b: took[: len(took) // b * b].reshape(-1, b).sum(1) for b in THREADS}

    def snapml(warm, start, end):
        before, now, times = matrix(z, warm, start), matrix(z, start, end), {}
        for batch, threads in THREADS.items():
            made, took = snap(snap_params(threads, within, spread)), []
            made.fit(before)
            for i in range(0, len(now) // batch * batch, batch):
                part = np.ascontiguousarray(now[i : i + batch])
                began = time.perf_counter_ns()
                made.transform(part)
                took.append(time.perf_counter_ns() - began)
            times[batch] = np.array(took, float)
        return times

    with open(WORK / "race.jsonl", "a") as out:
        for i in rounds:
            end = first + step * i
            start = end - STRETCH
            warm = int(np.searchsorted(z["t"], z["t"][start] - within - 60))
            sides = [("snap", snapml), ("laicai", laicai)]
            for side, runs in sides[::-1] if i % 2 else sides:
                for batch, took in runs(warm, start, end).items():
                    row = {"side": side, "data": name, "round": i, "batch": batch, "p50": np.quantile(took, 0.5),
                           "p99": np.quantile(took, 0.99), "max": took.max(), "total": took.sum()}
                    if side == "laicai":
                        row["cut_short"] = cut[-1]
                    out.write(json.dumps(row) + "\n")
            print(name, "round", i, flush=True)


def empty_call():
    """What a call costs in which Snap ML has nothing to look for: Python, the copy, the bare graph."""
    off = {k: False for k in ("vertex_stats", "fan", "degree", "scatter-gather", "temp-cycle", "lc-cycle")}
    made, took = snap({**snap_params(1, DAY, DAY), **off, "fan": True, "fan_bins": [2]}), []
    rows = np.array([[i, 2 * i, 2 * i + 1, i, 1] for i in range(20_000)], dtype=np.float64)
    made.fit(np.ascontiguousarray(rows[:1]))
    for row in rows[1:]:
        one = np.ascontiguousarray(row[None])
        began = time.perf_counter_ns()
        made.transform(one)
        took.append(time.perf_counter_ns() - began)
    return np.quantile(took, [0.5, 0.99]) / 1e3


def report():
    rows = [json.loads(line) for line in open(WORK / "race.jsonl")]
    rng = np.random.default_rng(1)
    for name in RACES:
        for batch in THREADS:
            for figure in ("p50", "p99"):
                snapml, laicai = (
                    np.array([r[figure] for r in sorted(rows, key=lambda r: r["round"])
                              if (r["side"], r["data"], r["batch"]) == (side, name, batch)]) / 1e3
                    for side in ("snap", "laicai"))
                if not len(laicai):
                    continue
                pick = rng.integers(0, len(snapml), (20_000, len(snapml)))
                ratios = np.median(snapml[pick], 1) / np.median(laicai[pick], 1)
                # 95% together for the three comparisons that count.
                low, high = np.quantile(ratios, [0.05 / 6, 1 - 0.05 / 6])
                print(f"{name} batch {batch:>4} {figure}: Snap ML {np.median(snapml):9.1f} us, laicai "
                      f"{np.median(laicai):8.1f} us, {np.median(snapml) / np.median(laicai):5.0f} times "
                      f"[{low:.0f}, {high:.0f}], worst round {(snapml / laicai).min():.0f}")
        cut = [r["cut_short"] for r in rows if r["side"] == "laicai" and r["data"] == name and r["batch"] == 1]
        print(f"{name}: {sum(cut)} of laicai's {len(cut) * STRETCH} answers were cut short and say so")
    print("a call with next to nothing to do: Snap ML p50 %.1f us, p99 %.1f us" % tuple(empty_call()))


def features(name, side, windows):
    """What a side has to say of every payment, as a matrix with a row for each."""
    z = data(name)
    within, spread = WINDOWS[windows]
    n, path = len(z["t"]), WORK / f"{name}.{side}.{windows}.npy"
    if side == "laicai":
        payments = WORK / f"{name}.all.csv"
        write_csv(payments, z, 0, n)
        figures = WORK / f"{name}.figures"
        with open(figures, "w") as out:
            subprocess.run([LAICAI, "shapes", "--payments", payments, "--within", str(within), "--spread-within",
                            str(spread), "--longest-loop", "8", "--figures"], stdout=out, check=True)
        import pandas as pd

        read = pd.read_csv(figures).iloc[:, 1:].astype(np.float64)
        # Trees do not divide. laicai gives whole numbers and leaves this to whoever trains.
        for of in ("payer_paid", "payer_received", "payee_paid", "payee_received"):
            read[of + "_each"] = read[of] / read[of + "_parties"]
            read[of + "_average"] = read[of + "_total"] / read[of]
            read[of + "_to_total"] = z["amt"] / read[of + "_total"]
            read[of + "_to_largest"] = z["amt"] / read[of + "_largest"]
        table = read.to_numpy()
        table[~np.isfinite(table)] = np.nan
        np.save(path, table.astype(np.float32))
        payments.unlink()
        figures.unlink()
        return
    # Batches of 2,048, the setting with the better F1 in IBM's own paper. A payment is then told of
    # up to 2,047 later ones; `snap1` asks one at a time, as somebody who has to decide would.
    batch, threads = (1, 1) if side == "snap1" else (2048, 4)
    made = snap(snap_params(threads, within, spread, statistics=True))
    out = None
    for i in range(0, n, batch):
        part = made.transform(matrix(z, i, min(n, i + batch)))[:, 5:]
        if out is None:
            out = np.lib.format.open_memmap(path, "w+", np.float32, (n, part.shape[1]))
        out[i : i + batch] = np.nan_to_num(part, posinf=3e38, neginf=-3e38)


class Detection:
    """The same trees on what a payment says of itself, and beside that on a side's features."""

    def __init__(self, name):
        self.name, self.z = name, data(name)
        z = self.z
        self.y = z["y"]
        n = len(self.y)
        self.train, self.tune = int(0.6 * n), int(0.8 * n)
        hour = z["t"] // HOUR
        self.hour = hour
        own = [z["paid"], z["recv"], z["cur"], z["rc"], z["fmt"], z["fb"], z["tb"], z["fb"] == z["tb"],
               hour % 24, hour // 24 % 7, z["u"] == z["v"]]
        self.own = np.stack(own, 1).astype(np.float32)
        rng = np.random.default_rng(7)

        def choose(*options):
            return options[rng.integers(len(options))]

        # Twelve settings, the same for every arm.
        self.settings = [
            {"num_leaves": choose(15, 31, 63, 127), "learning_rate": choose(0.02, 0.05, 0.1),
             "min_child_samples": choose(20, 50, 200), "feature_fraction": choose(0.4, 0.7, 1.0),
             "lambda_l2": choose(0.0, 1.0, 10.0), "scale": choose(1.0, 5.0, 20.0)} for _ in range(12)]
        some = np.random.default_rng(1).random(self.tune - self.train) < 0.1
        laundering = self.y[self.train : self.tune] == 1
        self.stop = np.flatnonzero(some | laundering)
        self.stop_weight = np.where(laundering[self.stop], 1.0, 10.0)

    def arm(self, arm):
        side, _, windows = arm.partition(".")
        of = self.own, self.z["t"].astype(np.float64), self.z["amt"].astype(np.float64)
        if side == "raw":
            return lambda rows: of[0][rows]
        table = np.load(WORK / f"{self.name}.{side.replace('helped', 'snap')}.{windows}.npy", mmap_mode="r")

        def take(rows):
            own, theirs = of[0][rows], np.asarray(table[rows])
            return np.hstack([own, theirs, *([help_snap(theirs, of[1][rows], of[2][rows])] if "helped" in side else [])])

        return take

    def fit(self, take, setting, seed, seen):
        import lightgbm

        setting = dict(self.settings[setting])
        scale, y = setting.pop("scale"), self.y
        # Every laundering payment and a tenth of the others, weighted back.
        rows = np.flatnonzero((y[: self.train] == 1) | (np.random.default_rng(seed).random(self.train) < 0.1))
        train = lightgbm.Dataset(take(rows), y[rows], weight=np.where(y[rows] == 1, scale, 10.0))
        stop = lightgbm.Dataset(seen[self.stop], y[self.train : self.tune][self.stop], weight=self.stop_weight,
                                reference=train)
        return lightgbm.train(
            {"objective": "binary", "metric": "average_precision", "verbosity": -1, "num_threads": CORES, "seed": seed,
             "bagging_fraction": 0.8, "bagging_freq": 1, **setting}, train, 1000, valid_sets=[stop],
            callbacks=[lightgbm.early_stopping(50, verbose=False)])

    def tune_arms(self, arms):
        from sklearn.metrics import average_precision_score

        y = self.y[self.train : self.tune]
        for arm in arms:
            take = self.arm(arm)
            seen = take(slice(self.train, self.tune))
            for setting in range(len(self.settings)):
                model = self.fit(take, setting, 0, seen)
                says = model.predict(seen, num_threads=CORES)
                row = {"data": self.name, "arm": arm, "setting": setting, "ap": average_precision_score(y, says),
                       "f1": best_f1(says, y)[0], "trees": model.best_iteration}
                with open(WORK / "tune.jsonl", "a") as out:
                    out.write(json.dumps(row) + "\n")
                print(row, flush=True)

    def test(self, sides):
        """Each side at the windows and the setting its tuning liked best, five seeds, on the last fifth.

        `snap1` is not tuned by itself. It has the windows of IBM's paper, since over four days one
        payment at a time takes it days, and the setting `snap` liked best with those. `helped1` is the
        same with the setting `helped` liked best. What each side said is kept, to compare it with
        those that were there before."""
        from sklearn.metrics import average_precision_score

        tuned = [r for r in map(json.loads, open(WORK / "tune.jsonl")) if r["data"] == self.name]
        y, hours = self.y[self.tune :], self.hour[self.tune :]
        kept = WORK / f"{self.name}.said.npz"
        said, rows = dict(np.load(kept)) if kept.exists() else {}, []
        for side in sides:
            theirs = {"snap1": "snap.paper", "helped1": "helped"}.get(side, side)
            best = dict(max((r for r in tuned if r["arm"].startswith(theirs)), key=lambda r: r["ap"]))
            best["arm"] = side + ".paper" if side.endswith("1") else best["arm"]
            take = self.arm(best["arm"])
            seen = take(slice(self.train, self.tune))
            last = take(slice(self.tune, None))
            flags = []
            for seed in range(5):
                model = self.fit(take, best["setting"], seed, seen)
                _, threshold = best_f1(model.predict(seen, num_threads=CORES), self.y[self.train : self.tune])
                says = model.predict(last, num_threads=CORES)
                flags.append(says >= threshold)
                rows.append({"data": self.name, "side": side, "arm": best["arm"], "setting": best["setting"],
                             "seed": seed, "ap": average_precision_score(y, says), "f1": f1(says >= threshold, y)})
                print(rows[-1], flush=True)
            said[side] = np.stack(flags)
            np.savez_compressed(kept, **said)
        # AMLworld ends its last days with a few hundred payments, most of them laundering, which no bank
        # has and which are easy. What decides is all of it; beside that, the same without those days.
        day = hours // 24
        days, payments = np.unique(day, return_counts=True)
        for thin, kept in ((False, np.ones(len(y), bool)), (True, np.isin(day, days[payments >= 10_000]))):
            rows += self.compare({k: [flag[kept] for flag in v] for k, v in said.items()}, y[kept], hours[kept], thin)
        with open(WORK / "test.jsonl", "a") as out:
            out.writelines(json.dumps(row) + "\n" for row in rows)

    def compare(self, said, y, hours, without_thin_days):
        """How far the sides' F1 are apart, and between what bounds."""
        # Hours are drawn again and not payments: laundering comes in groups that belong together.
        _, hour = np.unique(hours, return_inverse=True)
        count = hour.max() + 1
        parts = {side: np.array([[np.bincount(hour, flag & (y == 1), count), np.bincount(hour, flag, count)]
                                 for flag in flags]) for side, flags in said.items()}
        real = np.bincount(hour, y, count)
        drawn = np.random.default_rng(1).multinomial(count, np.full(count, 1 / count), 10_000)

        def scores(side, weights):
            hits, flagged = parts[side][:, 0] @ weights.T, parts[side][:, 1] @ weights.T
            return (2 * hits / (flagged + real @ weights.T)).mean(0)

        rows, whole = [], np.ones((1, count))
        against = [("laicai", other) for other in ("helped", "helped1", "snap", "snap1", "raw")]
        for side, other in [*against, ("helped", "raw"), ("snap", "raw")]:
            if side not in said or other not in said:
                continue
            apart = scores(side, drawn) - scores(other, drawn)
            # 95% together for the two datasets.
            low, high = np.quantile(apart, [0.0125, 0.9875])
            f1_of, f1_other = float(scores(side, whole)[0]), float(scores(other, whole)[0])
            rows.append({"data": self.name, "f1_of": side, "less_f1_of": other, "f1": f1_of, "other_f1": f1_other,
                         "difference": f1_of - f1_other, "low": float(low), "high": float(high),
                         "without_thin_days": without_thin_days})
            print(rows[-1], flush=True)
        return rows


def help_snap(table, t, amount):
    """What laicai's side gets, for Snap ML too: times as so long ago, and this amount over an account's.

    Its eleven statistics are given for each of four sides from these columns on: 3, 5, 6 and 7 are the
    average, first, last and median time, 11, 12, 14 and 15 the average, total, largest and median amount."""
    table = table.astype(np.float64)
    ages = [t - table[:, start + c] for start in (52, 71, 90, 109) for c in (3, 5, 6, 7)]
    with np.errstate(all="ignore"):
        shares = [amount / table[:, start + c] for start in (52, 71, 90, 109) for c in (11, 12, 14, 15)]
        added = np.stack(ages + shares, 1).astype(np.float32)
    added[~np.isfinite(added)] = np.nan
    return added


def f1(flagged, y):
    return float(2 * (flagged & (y == 1)).sum() / (flagged.sum() + y.sum()))


def best_f1(says, y):
    order = np.argsort(-says)
    scores = 2 * np.cumsum(y[order]) / (np.arange(1, len(order) + 1) + y.sum())
    at = scores.argmax()
    return float(scores[at]), float(says[order[at]])


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("what", choices=["prepare", "race", "report", "features", "tune", "test"])
    parser.add_argument("name", nargs="?", choices=list(RACES))
    parser.add_argument("rest", nargs="*")
    parser.add_argument("--rounds", default="0,1,2,3,4,5,6,7,8,9")
    parser.add_argument("--side", choices=["snap", "snap1", "laicai"])
    parser.add_argument("--windows", choices=list(WINDOWS))
    asked = parser.parse_args()
    match asked.what:
        case "prepare":
            prepare(asked.name, asked.rest[0])
        case "race":
            race(asked.name, map(int, asked.rounds.split(",")))
        case "report":
            report()
        case "features":
            features(asked.name, asked.side, asked.windows)
        case "tune":
            Detection(asked.name).tune_arms(asked.rest)
        case "test":
            Detection(asked.name).test(asked.rest)
