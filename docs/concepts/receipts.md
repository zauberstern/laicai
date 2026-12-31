# Receipts

Every answer laicai gives an agent is written to a log, and the agent gets
a receipt. Years later, someone who trusts nothing but laicai's public key
can check that this exact answer was given, at that point in the log, and
was the latest answer to that question at the time.

## A tree of hashes

The log is a [Merkle tree](https://en.wikipedia.org/wiki/Merkle_tree), the
same structure [Certificate Transparency](https://certificate.transparency.dev/howctworks/)
uses to keep every TLS certificate on the internet in public view
([RFC 9162](https://www.rfc-editor.org/rfc/rfc9162)). Each answer is a
leaf; each inner node hashes its two children; the root is a fingerprint
of everything. After every append laicai signs the root with ed25519:
that is a *signed tree head*.

A receipt carries:

- an **inclusion proof**: the handful of sibling hashes needed to walk from
  the answer up to the root (about twenty for a million answers);
- the **signed head** it climbs to;
- a **freshness proof**: each head also commits to a map from
  question to latest answer, an idea from
  [GlassDB](https://arxiv.org/abs/2207.00944). The receipt shows that its
  answer was the map's entry for its question.

## Rewriting history

Two signed heads can be connected by a *consistency proof* showing the
later tree contains the earlier one unchanged. If anyone edits an old
entry, no such proof exists. `laicai verify-log` replays an archive, checks
every head and proof, and names the offset of the first byte that does not
fit.

## Numbers in prose

Receipts make one more check cheap. `verify_claims` takes an agent's draft,
finds every number in it, and asks whether some figure the agent was
actually served is that number at the precision written. It reads
`1.234,56` the German way and `1,234.56` the English way, understands
`Mio.`, `Mrd.`, `bps` and friends, and ignores dates, years and ISINs.

A true figure can still be the wrong one. If the agent was given 2,100.00 for the
tenth and writes that this was the value on the fifteenth, the answer lists it
under `for_another_day`, with the day it was given for.
