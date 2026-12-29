#!/usr/bin/env python3
"""One day of the record, cut down to sums.

    cut.py DAY OUT_DIR        e.g. cut.py 2026_10_01 sums

Fetches the day's file, and keeps for each market, price in cents, time to
the close and day: fills, shares (at most 100 a fill), what takers made
before the fee, and the fee, all for the share the taker bought.
"""
import sys, os, subprocess, tempfile, numpy as np, pandas as pd, pyarrow.parquet as pq

REPO = "https://huggingface.co/datasets/TimeSeventeen/Polymarket-v2/resolve/62cc8c79ff5990703f1f02999ed88c48df1c108b/daily_aligned/"
COLS = ["block_timestamp", "price", "taker_direction", "usdc_amount", "fee_usdc", "condition_id", "neg_risk", "category", "outcome_label", "winning_outcome_label", "resolution_status", "close_at", "resolved_at"]

def cut(path):
    parts = []; seen = 0; resolved = 0
    for b in pq.ParquetFile(path).iter_batches(2_000_000, columns=COLS):
        d = b.to_pandas(); seen += len(d); d = d[(d.resolution_status == "resolved") & d.winning_outcome_label.notna() & (d.price > 0) & (d.price < 1)]; resolved += len(d)
        buy = (d.taker_direction == "BUY").to_numpy(); shares = (d.usdc_amount / d.price).to_numpy(); held = (d.outcome_label == d.winning_outcome_label).to_numpy()
        q = np.where(buy, d.price, 1 - d.price); won = np.where(buy, held, ~held); n = np.minimum(shares, 100.0); fee = np.where(shares > 0, d.fee_usdc / np.maximum(shares, 1e-12), 0)
        left = (d.close_at.astype("int64") // 10**6 - d.block_timestamp).to_numpy() / 3600.; left = np.where(d.close_at.isna(), np.nan, left)
        when = np.select([np.isnan(left), left < 0, left < 1, left < 24, left < 168, left < 720], ["none", "after", "hour", "day", "week", "month"], "longer")
        parts.append(pd.DataFrame(dict(market=d.condition_id.to_numpy(), category=d.category.to_numpy(), neg=d.neg_risk.to_numpy(), cents=np.clip(np.rint(q * 100), 0, 100).astype(np.int16), when=when, day=d.block_timestamp.to_numpy() // 86400,
                                       resolved=d.resolved_at.astype("int64").to_numpy() // 10**6 // 86400, fills=1, shares=n, made=n * (won - q), fee=n * fee, all_shares=shares))
                     .groupby(["market", "category", "neg", "cents", "when", "day", "resolved"], as_index=False).sum())
    out = pd.concat(parts).groupby(["market", "category", "neg", "cents", "when", "day", "resolved"], as_index=False).sum() if parts else pd.DataFrame()
    return out, seen, resolved

if __name__ == "__main__":
    day, out = sys.argv[1:3]
    with tempfile.TemporaryDirectory(dir=out) as tmp:
        subprocess.run(["curl", "-sSfL", "--retry", "5", "-o", f"{tmp}/d", REPO + day + ".parquet"], check=True); g, seen, resolved = cut(f"{tmp}/d")
    g.to_parquet(f"{out}/{day}.parquet", index=False); print(day, "fills", seen, "resolved", resolved, "rows", len(g), flush=True)
