# 0076: An entry names what came before it

Status: accepted (2026-12-31), and built.

The log could prove each answer and that it was the latest. It could not prove two
things an auditor asks for: that these are *all* the answers there were, and
which question led to the booking a person approved.

## Decision

Two numbers go into the entries, under the signature that is there anyway:

- **`earlier`**: before each answer, the entry of the last answer to the same
  question, or `null`. The proof that an answer is the latest was there before.
  Followed back from it, no answer can be missing in between.
- **`flow`**: the entry that a call or a booking began with, after What You See Is
  What It Does (Meng and Jackson, 2025, <https://arxiv.org/abs/2508.14511>). A
  person's decision names what the agent's proposal began with, also after a restart.

A question is filed under a secret of the client, so that nobody can guess at it from a
receipt. With another secret the same question would be a new one, and the last
answer under the old secret would pass for the last of all. So a server refuses to go on
with a log whose secret it does not have.

`laicai history` puts the answers in a file with one proof for all.
`laicai verify-log` works out what every `earlier` has to be, so a server that
leaves an answer out, or says nothing where it should, has signed the evidence
against itself. Only a log that never names an earlier answer passes, as one of an
older version. Then no history is called whole.

It can check `flow` only against the rest of the log:

- A plan or an overview ends with its own entry, and before that stand the
  steps it is made of, asked by the same agent for the same client. Of an argument that
  refers to an earlier step, or a source that the gateway added, the log
  does not say more than what it became.
- A booking is posted or declined once, and what is posted was proposed. If a crash
  took the decision off the books, or an operator put back older ones, the
  log says so, and a person can decide again.
- What went to another vendor's server is what was let go, if a person had to.

The rest is the server's word: that a call stood alone and was not a step of a plan
that was then refused, that a reviewer was told a proposal no longer waits, or
that there was a call at all. Who was told something that the log does not have can
show the receipt.

A crash can leave the first half of a plan on the disk. The next start finds that
and writes `cut short`, with the entry that the plan began with. If only the first
step is there, it reads like a call of its own.

## What it costs

A history of 1,000 answers out of a log of 22,014 entries has 4,103 hashes, four for
each answer. Single receipts would have about 29 for each, and would not show that none is missing.
On a four-core machine it takes 0.2 seconds to write and 0.03 to check.

## What was not taken from the papers

- **Smaran's vector commitments** (SOSP 2026) prove a span of history in a size
  that does not grow. They need pairings, and secret numbers that somebody has
  to have thrown away at the start. A client's lawyer has to believe our
  proof with BLAKE3 and Ed25519 alone, and has to read the answers anyway, which
  are longer than the hashes.
- **The paper's rules between concepts.** It moves everything one part does
  because of another into rules of their own. In laicai the policy is
  that already, and the rest of the gateway is a sequence that is easier to
  read as one.

## What would change our minds

Histories of millions of answers that are checked on a telephone.
