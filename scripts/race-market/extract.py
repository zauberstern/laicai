"""Polymarket book events of one day -> flat rows for the flow builder.
Row: instrument u32, price in mills u16, side hint u8 (0 bid, 1 ask, 2 unknown), pad u8, size in hundredths u64.
Usage: extract.py IN.parquet OUT.rows"""
import sys, numpy as np, pyarrow.parquet as pq, pyarrow.compute as pc
src, out = sys.argv[1:3]
f = pq.ParquetFile(src)
parts = []
for g in range(f.num_row_groups):
    t = f.read_row_group(g, ['id','source_ts_ms','market_slug','side_label','event_type','price','best_bid','best_ask','size'])
    t = t.filter(pc.equal(t['event_type'], 'price_change'))
    ep = pc.cast(pc.utf8_slice_codeunits(t['market_slug'].cast('string'), 15), 'int64').to_numpy()
    up = pc.equal(t['side_label'], 'UP').to_numpy(zero_copy_only=False)
    parts.append((t['source_ts_ms'].to_numpy(), t['id'].to_numpy(), ep*2+up, t['price'].to_numpy(), t['best_bid'].to_numpy(), t['best_ask'].to_numpy(), t['size'].to_numpy()))
ts, ids, inst, px, bb, ba, sz = [np.concatenate(c) for c in zip(*parts)]
ok = np.isfinite(px) & np.isfinite(sz) & (sz >= 0)
o = np.lexsort((ids, ts)); o = o[ok[o]]
ts, inst, px, bb, ba, sz = ts[o], inst[o], px[o], bb[o], ba[o], sz[o]
mills = np.rint(px*1000).astype(np.int64)
hund = np.rint(sz*100).astype(np.int64)
print('rows', len(ts), 'instruments', len(np.unique(inst)))
print('price off-tick', float(np.mean(np.abs(px*1000-mills) > 1e-6)), 'size off-cent', float(np.mean(np.abs(sz*100-hund) > 1e-4)))
hint = np.full(len(ts), 2, np.uint8)
hint[px <= bb + 1e-9] = 0
hint[px >= ba - 1e-9] = 1
print('hints bid/ask/unknown', [int((hint==k).sum()) for k in range(3)])
keep = (mills >= 1) & (mills <= 999) & (inst % 2 == 1)  # the UP token; DOWN is its mirror
uniq, idx = np.unique(inst[keep], return_inverse=True)
rec = np.zeros(int(keep.sum()), dtype=[('inst','<u4'),('price','<u2'),('hint','u1'),('pad','u1'),('size','<u8')])
rec['inst'], rec['price'], rec['hint'], rec['size'] = idx, mills[keep], hint[keep], hund[keep]
rec.tofile(out); print('wrote', len(rec))
