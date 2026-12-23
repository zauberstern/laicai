# 0015: A figure can be worked out again by a stranger

Status: accepted (2026-12-23)

By the end of 2026 an agent can ask QPLIX, Masttro or WealthArc what a
client is worth. Signed receipts for tool calls have more than one
Internet-Draft. laicai's own receipt says the same thing theirs do: this
answer was given, then, by this server. None of it says the answer was
right, and the pages those three products launched with (read on
2026-12-23) describe no way for an outsider to find out.

`laicai recheck` is that way. It takes a claimed net asset value and the
documents under it, each signed by the party that knows: the client for
which accounts there are, each bank for what it keeps, a price source for
prices and rates. It does the sum again and compares.

What was decided along the way:

- **The claim can come from anywhere.** It is four fields. An office that
  reports from another product can have that product's figure rechecked.
- **Keys come from the auditor.** The pack carries keys so a document can
  be matched to one, and a key found only there counts for nothing.
- **The client signs the list of accounts.** Recomputation alone cannot
  see what is missing: leave out a bank and its share of the total, and
  the rest adds up.
- **Plain text is signed,** a fixed first line and canonical JSON, not one
  of our BLAKE3 digests. A bank should need no software of ours.
- **Its own crate, on `core` alone.** It shares money and canonical JSON
  with the rest of laicai, and so could share a bug in those. That is why
  there is a second checker in JavaScript with its own arithmetic, and
  why the tests hold the two against each other.
- **The inputs are shown, not hidden.** Whoever rechecks sees every
  holding. A zero-knowledge proof would hide them and is a much larger
  thing to trust and to build.

What others have come closest with: NAV proofs for tokenised funds
([Orochi](https://orochi.network/blog/nav-verification-gap-tokenized-fund-collateral-permissioned-defi),
[Cachee](https://cachee.ai/blog/posts/2026-05-14-rwa-tokenization-audit-trail-prove-nav-calculation.html))
and a [NAV recomputation over declared inputs](https://ainumbers.co/chaingraph/chains/nav-verification-pack.html).
Their pages do not describe inputs signed by each source, or a check that
no custodian was left out.

What it cost: the scheme needs signatures, and we have not found a
custodian that publishes statements signed in a form a program can check.
Until one does, somebody has to sign on a bank's behalf, and the auditor
has to decide whether that somebody will do.

What would change our minds: a custodian that seals its statements in a
standard format. Then that seal should be read directly, and our envelope
should go.
