# 0072: The freshness map is hashed once for each head

Status: accepted (2026-12-31), and built (`laicai-seal/src/fresh.rs`).

Each signed head commits to a map from every question to its latest answer
([0019](0019-a-new-question-touches-one-path.md)). An entry changed one path in
that map, and every fork on the path was hashed at once. But since one signature covers a whole flush
([0058](0058-nobody-at-the-door-keeps-the-others-out.md)), nobody asks for the map
between two entries of it, and all of them share the forks near the root. AlDBaran (2025), which
keeps a blockchain's state in memory, hashes them once for all.

## Decision

**An entry marks the forks above it as stale, and signing hashes each stale fork
once.** A proof is only given when nothing is stale. The hashes, the
heads and the archive are the same as before, bit for bit.

**No threads.** The paper shares this out over many cores. A flush of 256 answers has
about 3,000 forks to hash, which takes about half a millisecond on one.

## What it bought

With a million questions in the map, entries of 256 bytes, medians of eight rounds in
turn:

| Entries for one signature | Before | After |
|---|---:|---:|
| 1 | 25.7 µs | 23.5 µs |
| 16 | 139 µs | 133 µs |
| 256 | 1.95 ms | 1.74 ms |
| 10,000, into an empty log | 24.8 ms | 6.3 ms |

Of the hashes 39% are gone at 256, but only 11% of the time. The rest is
memory: every entry still walks down a path that is not in the cache. The server
with 256 clients gave 9% more answers a second, with 64 clients 4% (six rounds).
With one client there is nothing to share, and no difference beyond noise.
