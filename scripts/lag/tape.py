#!/usr/bin/env python3
"""A day top.py wrote, as the tape `laicai lag` reads.

    tape.py DAY.npz OUT.tape

The venue's clock is put into the machine's the way judge.py does it: by the
fastest message of each ten minutes, the middle one of the day.
"""
import sys, os, numpy as np, pandas as pd, pyarrow as pa, pyarrow.csv as pc

z = np.load(sys.argv[1]); day = os.path.basename(sys.argv[1])[:10].replace("-", "")
k = np.argsort(z["r"], kind="stable"); e, r, b, a, bs, as_ = (z[n][k] for n in ("e", "r", "b", "a", "bs", "as_"))
k = np.argsort(z["br"], kind="stable"); br, bb, ba = z["br"][k], z["bb"][k], z["ba"][k]
part = r // 600000; least = pd.Series(r - e).groupby(part).quantile(.001)
base = float(np.median(least.loc[part].to_numpy()))
# never after it was heard, and never into the next round, whose market is another one
was = np.minimum(np.minimum(np.ceil(e + base).astype(np.int64), r), (e // 300000 + 1) * 300000 - 1)
whole = lambda x: np.rint(x.astype(float) * 100).astype(np.int64)

def lines(f, kind, *cols):
    kinds = pa.DictionaryArray.from_arrays(pa.array(np.zeros(len(cols[0]), np.int8)), pa.array([kind])).cast(pa.string())
    t = pa.table([kinds, *map(pa.array, cols)], names=[str(n) for n in range(len(cols) + 1)])
    pc.write_csv(t, f, pc.WriteOptions(include_header=False, quoting_style="none"))

o = np.argsort(e, kind="stable"); E, M = e[o], b[o].astype(int) + a[o]; rounds = np.unique(E // 300000)
j = np.searchsorted(E, (rounds + 1) * 300000) - 1
# a round ended where its last quote says, if that is of its last 20 seconds and sure
sure = (E[j] > (rounds + 1) * 300000 - 20000) & ((M[j] > 1800) | (M[j] < 200))
with open(sys.argv[2], "wb") as f:
    f.write(f"laicai lag tape 1\nday,{day}\n".encode())
    lines(f, "b", br, whole(bb), whole(ba))
    lines(f, "q", r, was, b, a, whole(np.maximum(bs, 0)), whole(np.maximum(as_, 0)))
    lines(f, "e", rounds[sure], (M[j][sure] > 1800).astype(np.int8))
