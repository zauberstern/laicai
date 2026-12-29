#!/usr/bin/env python3
"""One day of the record as a day for `laicai gym`, with Binance's price in it.

    gymday.py DAY TOP_DIR OUT_DIR      after top.py and judge.py have written TOP_DIR

Keeps the markets in which Bitcoin moved sharply (the moves of
TOP_DIR/moves.csv) from two seconds before the first of a market's games to
half a minute after its last: for the UP token everything that waited at
every price within ten cents of the middle and every trade, and Binance's middle price in cents. Writes
OUT_DIR/DAY.day and OUT_DIR/DAY.games.json, the moments games start at.
"""
import sys, os, json, subprocess, tempfile, numpy as np, pandas as pd, pyarrow as pa, pyarrow.compute as pc, pyarrow.parquet as pq
from numba import njit
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from top import fetch, ticks, num, bitcoin

ROUND, BEFORE, AFTER, GAME = 300_000, 2_000, 1_000, 30_000
NEAR, SHIFT = 100, 30  # Prices within ten cents of the middle are kept, and the ten cents follow it.
ROW = np.dtype([("at", "<u8"), ("market", "<u4"), ("price", "<u4"), ("size", "<u4"), ("says", "<u4")])

@njit(cache=True)
def rows(ex, r, bp, bz, ap, az, bb, ba, m0, T0, T1, snap, lvb, lva, mid, at, mk, pr, sz, sy):
    """lvb, lva: what waits at each price of each market kept; mid: the middle of the prices kept."""
    n = 0
    for i in range(len(ex)):
        k = ex[i] // 300000 - m0
        if k < 0 or k >= len(T0) or T1[k] < 0: continue
        if bp[i] >= 0: lvb[k, bp[i]] = bz[i]
        if ap[i] >= 0: lva[k, ap[i]] = az[i]
        if r[i] < T0[k] or r[i] > T1[k] or bb[i] < 0 or ba[i] < 0: continue
        if n + 1000 > len(at): return -1
        c = (bb[i] + ba[i]) // 2
        if not snap[k] or abs(c - mid[k]) > SHIFT:
            # The first time, and whenever the price has moved: everything that waits near it.
            lo, hi = (0, 0) if not snap[k] else (mid[k] - NEAR, mid[k] + NEAR)
            for p in range(max(1, c - NEAR), min(1000, c + NEAR + 1)):
                if lo <= p <= hi: continue
                when = r[i] if snap[k] else T0[k]
                if lvb[k, p] > 0: at[n] = when; mk[n] = k; pr[n] = p; sz[n] = lvb[k, p]; sy[n] = 0; n += 1
                if lva[k, p] > 0: at[n] = when; mk[n] = k; pr[n] = p; sz[n] = lva[k, p]; sy[n] = 1; n += 1
            first = not snap[k]; snap[k] = True; mid[k] = c
            if first: continue
        if bp[i] >= 0 and abs(bp[i] - mid[k]) <= NEAR: at[n] = r[i]; mk[n] = k; pr[n] = bp[i]; sz[n] = bz[i]; sy[n] = 0; n += 1
        if ap[i] >= 0 and abs(ap[i] - mid[k]) <= NEAR: at[n] = r[i]; mk[n] = k; pr[n] = ap[i]; sz[n] = az[i]; sy[n] = 1; n += 1
    return n

def book(f, m0, T0, T1):
    C = ["exchangeTimestampMs", "receivedTimestampMs", "bidPrice", "bidSize", "askPrice", "askSize", "bestBid", "bestAsk"]
    whole = pq.ParquetFile(f, memory_map=True, read_dictionary=["outcome", "eventType"]); n = whole.metadata.num_row_groups
    snap = np.zeros(len(T0), np.bool_); lvb, lva = np.zeros((len(T0), 1001), np.int64), np.zeros((len(T0), 1001), np.int64); mid = np.zeros(len(T0), np.int64); parts = []
    for k in range(0, n, 24):
        t = whole.read_row_groups(list(range(k, min(k + 24, n))), columns=["outcome", "eventType"] + C)
        up = t.filter(pc.and_(pc.equal(t["outcome"], "UP"), pc.is_in(t["eventType"], pa.array(["price_change", "book"])))).combine_chunks()
        ex, r = (up[c].to_numpy(zero_copy_only=False).astype(np.int64) for c in C[:2])
        size = lambda c: np.minimum(np.rint(np.maximum(num(up[c]), 0) * 100), 2**32 // 100 - 1).astype(np.int64)
        out = np.empty(4 * len(ex) + 2000 * len(T0), ROW)
        j = rows(ex, r, ticks(up["bidPrice"]), size("bidSize"), ticks(up["askPrice"]), size("askSize"), ticks(up["bestBid"]), ticks(up["bestAsk"]), m0, T0, T1, snap, lvb, lva, mid, out["at"], out["market"], out["price"], out["size"], out["says"])
        if j < 0: sys.exit("more rows than there was room for")
        parts.append(out[:j].copy())
    return np.concatenate(parts)

def day(name, top, out):
    g = pd.read_csv(f"{top}/moves.csv"); g = g[g.day == name]
    g = g[(g.t % ROUND >= BEFORE + AFTER) & (g.t % ROUND + GAME + AFTER + 1 < ROUND)]
    g = g.assign(m=g.t // ROUND).sort_values("t"); ms = np.sort(g.m.unique()); m0 = int(ms[0]); nm = int(ms[-1]) - m0 + 1
    T0, T1 = np.full(nm, 2**62, np.int64), np.full(nm, -1, np.int64)
    for m, x in g.groupby("m"): T0[m - m0], T1[m - m0] = x.t.min() - BEFORE, x.t.max() + GAME + AFTER
    with tempfile.TemporaryDirectory(dir=out) as d:
        b = bitcoin(fetch(f"btc/{name}.parquet", f"{d}/b")); w = book(fetch(f"polymarket/{name}.parquet", f"{d}/p"), m0, T0, T1)
    z = np.load(f"{top}/{name}.npz")
    # A trade in DOWN is the opposite trade in UP at a dollar less its price.
    tp = np.where(z["tup"], z["tp"], 1000 - z["tp"]); buys = z["tbuy"] == z["tup"]; k = z["te"] // ROUND - m0; ok = (k >= 0) & (k < nm)
    ok[ok] &= (z["tr"][ok] >= T0[k[ok]]) & (z["tr"][ok] <= T1[k[ok]])
    # Until 13 December a trade was heard some 40 ms after the book had changed for it.
    t = np.empty(ok.sum(), ROW); t["at"], t["market"], t["price"] = z["tr"][ok] - (40 if name < "2026-12-14" else 0), k[ok], tp[ok]
    t["size"], t["says"] = np.minimum(np.rint(z["tz"][ok] * 100), 2**32 // 100 - 1), np.where(buys[ok], 3, 4)
    # What was heard of Binance: the middle of its best prices, in cents.
    o = np.argsort(b["br"], kind="stable"); br = b["br"][o]; mid = np.rint((b["bb"][o] + b["ba"][o]) * 50).astype(np.int64); h = []
    for k in np.flatnonzero(T1 >= 0):
        opens = (m0 + k) * ROUND; i = np.searchsorted(br, opens) - 1; lo, hi = np.searchsorted(br, [T0[k] - 1500, T1[k]])
        x = np.empty(hi - lo + (i >= 0), ROW); x["market"], x["size"], x["says"] = k, 0, 5
        x["at"] = np.r_[br[i:i + 1] if i >= 0 else [], br[lo:hi]]; x["price"] = np.r_[mid[i:i + 1] if i >= 0 else [], mid[lo:hi]]; h.append(x)
    kinds = np.r_[np.zeros(sum(map(len, h)), np.int8), np.ones(len(t), np.int8), np.full(len(w), 2, np.int8)]
    a = np.concatenate(h + [t, w])
    a = a[np.lexsort((kinds, a["at"], a["market"]))]
    kept = np.flatnonzero(T1 >= 0); renumber = np.full(nm, -1); renumber[kept] = np.arange(len(kept)); a["market"] = renumber[a["market"]]
    rowsfile = f"{out}/{name}.rows"
    with open(rowsfile, "wb") as f:
        f.write(b"laicai gym rows1" + np.uint32(len(kept)).tobytes())
        f.write(np.array([[m0 + k, (m0 + k) * ROUND, (m0 + k + 1) * ROUND] for k in kept], "<u8").tobytes()); f.write(a.tobytes())
    done = subprocess.run([os.environ.get("LAICAI", "laicai"), "gym", "build", "--rows", rowsfile, "--out", f"{out}/{name}.day", "--cap", "1000", "--tick", "10"], capture_output=True, text=True)
    os.remove(rowsfile)
    if done.returncode: sys.exit(f"{name}: {done.stderr}")
    games = [dict(market=int(renumber[m - m0]), round=int(m), t=int(t_), kind=k_) for m, t_, k_ in zip(g.m, g.t, g.kind)]
    json.dump(games, open(f"{out}/{name}.games.json", "w"))
    print(name, "markets", len(kept), "games", len(games), "rows", len(a), done.stdout.strip(), flush=True)

if __name__ == "__main__":
    day(*sys.argv[1:4])
