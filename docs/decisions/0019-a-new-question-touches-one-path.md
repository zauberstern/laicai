# 0019: A new question touches one path

Status: accepted (2026-12-23). Since
[0072](0072-the-freshness-map-is-hashed-once-for-each-head.md) the path is
hashed when a head is signed.

Every signed head commits to a map from question to latest answer. The
map was a Merkle tree over the sorted list of its entries, rebuilt when a
head was signed after it had changed. The design said that was linear in
the number of distinct questions and "has not been needed" to be better.
It was needed: after 15,000 different questions a call took 5.2 ms where
the first took 0.07, and since one writer answers everyone, one curious
agent slowed them all.

No cleverer bookkeeping saves the sorted list. A key inserted in the
middle moves every entry after it, and the tree's shape follows position,
so half of it changes on average. The commitment itself had to change.

It is now a binary trie over the key's bits, with the bits that decide
nothing left out. Keys are BLAKE3 digests, so the trie is balanced
without anything balancing it, and an agent who wanted to deepen one path
by a level would have to double the hashes it computes to find such a
question. A new question rehashes one path from leaf to root. A proof is
the forks on that path: the bit each parts on, and the other side's hash.

What this costs:

- **The archive has a second format.** A head written since carries its
  own frame tag. An archive in the first format still audits, a log begun
  in it carries on in the second, and a file of each is kept in the
  repository to hold us to that.
- **Receipts changed shape.** `fresh` was a rank, a size and a path; it
  is now `bits` and `path`. `site/verify.js` reads the new one. There has
  been no release, so there is nobody holding the old.

With an entry now also logged for each question asked (who, for which
client, through which tool), a call hashes two paths and still signs once.
The published latencies in `docs/BENCHMARKS.md` were measured before both
changes and on another machine; they have not been measured again.

Related: PATRICIA (Morrison, JACM 1968); the sparse trees of Certificate
Transparency's relatives, CONIKS and Trillian, solve the same problem at
fixed depth.
