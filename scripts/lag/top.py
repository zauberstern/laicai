#!/usr/bin/env python3
"""One day of the confirming record, cut down to what the test needs.

    top.py DAY OUT_DIR      e.g. top.py 2026-12-22 /tmp/top

Fetches both feeds of Fahri-5/updown-5m-polymarket-raw for the day and
keeps, for the UP token, the best bid and ask with what waits there, each
time one of the four changes; every trade; Binance's best bid and ask; and
Chainlink's price. DOWN is UP's mirror. Prices are thousandths.
"""
import sys, os, subprocess, tempfile, numpy as np, pyarrow as pa, pyarrow.compute as pc, pyarrow.parquet as pq
from numba import njit

REPO = "https://huggingface.co/datasets/Fahri-5/updown-5m-polymarket-raw/resolve/3eeabd849105bff96da448f328e02d1440d7cf37/"

@njit(cache=True)
def tops(ex, bp, bz, ap, az, bb, ba, lvb, lva, st, keep, B, A, S, T):
    """st: market now, last bid, ask; lvb/lva: size by price on each side."""
    n = 0
    for i in range(len(ex)):
        m = ex[i] // 300000
        if m > st[0]:
            st[0] = m; lvb[:] = -1; lva[:] = -1
        if bp[i] >= 0: lvb[bp[i]] = bz[i]
        if ap[i] >= 0: lva[ap[i]] = az[i]
        if bb[i] < 0 or ba[i] < 0: continue
        b, a = bb[i], ba[i]; s, t = lvb[b], lva[a]
        if b != st[1] or a != st[2] or s != st[3] or t != st[4]:
            st[1] = b; st[2] = a; st[3] = s; st[4] = t
            keep[n] = i; B[n] = b; A[n] = a; S[n] = s; T[n] = t; n += 1
    return n

def ticks(c):
    x = np.nan_to_num(c.to_numpy(zero_copy_only=False).astype(float), nan=-1.0)
    return np.where(x < 0, -1, np.rint(x * 1000)).astype(np.int64)

def num(c): return np.nan_to_num(c.to_numpy(zero_copy_only=False).astype(float), nan=-1.0)

def fetch(name, to):
    subprocess.run(["curl", "-sSfL", "--retry", "5", "-o", to, REPO + name], check=True)
    return to

def polymarket(f):
    C = ["outcome", "eventType", "exchangeTimestampMs", "receivedTimestampMs", "bidPrice", "bidSize", "askPrice", "askSize", "bestBid", "bestAsk", "tradePrice", "tradeSize", "tradeSide"]
    whole = pq.ParquetFile(f, memory_map=True, read_dictionary=["outcome", "eventType", "tradeSide"]); n = whole.metadata.num_row_groups
    def read(k):
        t = whole.read_row_groups(list(range(k, min(k + 24, n))), columns=C)
        tr = t.filter(pc.equal(t["eventType"], "last_trade_price"))
        up = t.filter(pc.and_(pc.equal(t["outcome"], "UP"), pc.is_in(t["eventType"], pa.array(["price_change", "book"]))))
        up = up.combine_chunks()
        return ([up[c].to_numpy(zero_copy_only=False) for c in C[2:4]] + [ticks(up["bidPrice"]), num(up["bidSize"]), ticks(up["askPrice"]), num(up["askSize"]), ticks(up["bestBid"]), ticks(up["bestAsk"])],
                [tr[c].to_numpy(zero_copy_only=False) for c in C[2:4]] + [ticks(tr["tradePrice"]), num(tr["tradeSize"]), pc.equal(tr["tradeSide"], "BUY").to_numpy(zero_copy_only=False), pc.equal(tr["outcome"], "UP").to_numpy(zero_copy_only=False)])
    st = np.array([0, -1, -1, -1, -1], float); lb, la = np.full(1001, -1.0), np.full(1001, -1.0); Q, T = [], []; seen = 0
    for q, tr in map(read, range(0, n, 24)):
        m = len(q[0]); seen += m; k = np.empty(m, np.int64); o = [np.empty(m) for _ in range(4)]
        j = tops(q[0].astype(np.int64), *q[2:], lb, la, st, k, *o); k = k[:j]
        Q.append([q[0][k].astype(np.int64), q[1][k].astype(np.int64), o[0][:j].astype(np.int16), o[1][:j].astype(np.int16), o[2][:j].astype(np.float32), o[3][:j].astype(np.float32)]); T.append(tr)
    return [np.concatenate(x) for x in zip(*Q)], [np.concatenate(x) for x in zip(*T)], seen

def bitcoin(f):
    p = pq.ParquetFile(f, memory_map=True, read_dictionary=["source", "type"]); parts = []
    for g in range(p.metadata.num_row_groups):
        t = p.read_row_group(g, ["source", "type", "exchangeTimestampMs", "receivedTimestampMs", "price", "bidPrice", "askPrice"])
        def of(source, kind, *cols):
            x = t.filter(pc.and_(pc.equal(t["source"], source), pc.equal(t["type"], kind)))
            return [x[c].to_numpy() for c in cols]
        r, b, a = of("binance", "book", "receivedTimestampMs", "bidPrice", "askPrice")
        k = np.r_[True, (np.diff(b) != 0) | (np.diff(a) != 0)][:len(b)]
        parts.append([r[k], b[k], a[k]] + of("binance", "trade", "exchangeTimestampMs", "receivedTimestampMs", "price") + of("chainlink", "ticker", "exchangeTimestampMs", "receivedTimestampMs", "price"))
    return dict(zip(("br", "bb", "ba", "bte", "btr", "btp", "ce", "cr", "cp"), map(np.concatenate, zip(*parts))))

if __name__ == "__main__":
    day, out = sys.argv[1:3]
    with tempfile.TemporaryDirectory(dir=out) as d:
        b = bitcoin(fetch(f"btc/{day}.parquet", f"{d}/b")); q, t, seen = polymarket(fetch(f"polymarket/{day}.parquet", f"{d}/p"))
    np.savez(f"{out}/{day}.npz", **b, **dict(zip(("e", "r", "b", "a", "bs", "as_"), q)), **dict(zip(("te", "tr", "tp", "tz", "tbuy", "tup"), t)))
    print(day, "rows", seen, "tops", len(q[0]), "trades", len(t[0]), "binance", len(b["br"]), flush=True)
