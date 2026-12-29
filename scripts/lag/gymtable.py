#!/usr/bin/env python3
"""What the agents of the slow market made: the table of scripts/lag/GYM.md.

    gymtable.py tune.jsonl test.jsonl [out.csv]

Both files are what `python -m laicai_gym.lag judge` printed. Networks are
named <engine>-<kind>-<seed>.
"""
import sys, json, collections, numpy as np

def read(path):
    out = collections.defaultdict(list)
    for line in open(path):
        line = json.loads(line); out[line["engine"]].append(line)
    return out

def total(line, name): return line[name]["a_move"] * line[name]["moves"] + (line[name]["quiet"] or 0) * line[name]["quiets"]

def interval(x, dice):
    """x: [day, network]. Days and networks are drawn again together."""
    d, n = x.shape; means = [x[np.ix_(dice.integers(d, size=d), dice.integers(n, size=n))].mean() for _ in range(4000)]
    return np.quantile(means, [.025, .975])

def main():
    tune, test = read(sys.argv[1]), read(sys.argv[2]); dice = np.random.default_rng(1); rows = []
    for engine, days in test.items():
        names = [n for n in days[0] if n not in ("engine", "split", "day")]
        kinds = sorted({n.split("-")[1] for n in names if n.startswith(engine + "-")})
        col = lambda name, key: np.array([d[name][key] or 0 for d in days], float)
        rule = col("rule", "a_move")
        print(f"\n{engine} engine, {len(days)} days: {days[0]['day']} to {days[-1]['day']}; games where Bitcoin moved {int(col('rule', 'moves').sum())}, quiet {int(col('rule', 'quiets').sum())}")
        def show(label, x, shares=None, quiet=None, all_=None):
            lo, hi = interval(x, dice) if len(x) > 1 else (np.nan, np.nan); up = int((x.mean(1) > 0).sum())
            lo2, hi2 = interval(x - rule[:, None], dice)
            print(f"  {label:34} ${x.mean():+.4f} a move [{lo:+.4f}, {hi:+.4f}]  days up {up}/{len(x)}  against the rule {(x - rule[:, None]).mean():+.4f} [{lo2:+.4f}, {hi2:+.4f}]"
                  + (f"  cents a share {shares:+.2f}" if shares is not None else "") + (f"  quiet ${quiet:+.4f}" if quiet is not None else "") + (f"  all games ${all_:+.2f}" if all_ is not None else ""))
            rows.append(dict(engine=engine, agent=label, a_move=round(x.mean(), 4), lo=round(lo, 4), hi=round(hi, 4), days_up=up, days=len(x), vs_rule=round((x - rule[:, None]).mean(), 4), vs_lo=round(lo2, 4), vs_hi=round(hi2, 4), cents=None if shares is None else round(shares, 2), quiet=None if quiet is None else round(quiet, 4)))
        def of(ns):
            x = np.stack([col(n, "a_move") for n in ns], 1); made = sum((col(n, "a_move") * col(n, "moves")).sum() for n in ns); sh = sum(col(n, "shares").sum() for n in ns)
            q = np.mean([col(n, "quiet").mean() for n in ns]); all_ = np.mean([sum(total(d, n) for d in days) for n in ns])
            return x, (100 * made / sh if sh else 0.0), q, all_
        show("the rule", *of(["rule"]))
        for kind in kinds:
            ns = [n for n in names if n.startswith(f"{engine}-{kind}-")]
            x, c, q, a = of(ns); show(f"PPO {kind}, {len(ns)} networks", x, c, q, a)
            for n in ns: print(f"      {n}: ${col(n, 'a_move').mean():+.4f} a move, shares {col(n, 'shares').sum():.0f}, on the tuning days all games ${sum(total(d, n) for d in tune[engine]):+.2f}")
            kept = [sum(total(d, n) for d in tune[engine]) > 0 for n in ns]
            show(f"PPO {kind}, what the gate let through ({sum(kept)})", np.where(kept, x, 0.0))
    if len(sys.argv) > 3:
        import csv
        with open(sys.argv[3], "w", newline="") as f:
            w = csv.DictWriter(f, list(rows[0])); w.writeheader(); w.writerows(rows)

if __name__ == "__main__": main()
