# 0001 · The architecture of laicai

*Status: accepted, and kept true to the code. The first version, with the
longer argument for each part, is in the history of this file.*

A wealth manager's books are integers that must add up, and a wrong one is
someone's school fees. Now an AI agent is to read them, answer the family's
questions and book what a person used to book by hand. Models are good at that
and bad at the one thing books cannot forgive: being checkably right. laicai
stands in between. An agent sees what it should, does what it may, and can
prove what it said.

## What must stay true

- No booking creates or destroys money.
- Nothing an agent proposes is posted without a person who is not the
  proposer.
- Text from outside never steers a booking on its own.
- An agent sees one client, through the tools its capability names.
- Whoever holds a public key can check every answer later.
- A crash loses at most what nobody was told, and invents nothing.

[`INVARIANTS.md`](../INVARIANTS.md) has these in full, each with its tests.
Everything below is there to keep them.

## Five shapes that were considered

| | Proxy over a database | Event-sourced, guarded by prompts | Verifiable database | Two models, one in quarantine | **A deterministic gateway** |
|---|---|---|---|---|---|
| Accounting rules enforced in code | no | partly | no | no | **yes** |
| Answers a third party can check | no | no | yes | no | **yes** |
| Injected text cannot steer a booking | no | no | no | yes | **yes** |
| Clients are kept apart by structure | no | no | partly | partly | **yes** |
| One process beside one agent | yes | yes | no | no | **yes** |
| Can be simulated from a seed | no | no | partly | no | **yes** |

The last won by taking the best idea of each: signed digests from the
verifiable database (`GlassDB`), opaque handles for untrusted text from the
quarantine (`CaMeL`), an append-only history, and one binary.

## The shape

```
            agent (any MCP client)
                     │  JSON-RPC, over stdio or HTTP
   ┌─────────────────▼──────────────────┐
   │                wire                │  the only crate that knows MCP
   └──┬─────────┬──────────┬─────────┬──┘
      │         │          │         │
 ┌────▼───┐ ┌───▼────┐ ┌───▼───┐ ┌───▼───┐
 │  lens  │ │  gate  │ │ flow  │ │ seal  │  look-through · accounting rules ·
 └────┬───┘ └───┬────┘ └───┬───┘ └───┬───┘  vault and policy · signed log
      │     ┌───▼────┐     │         │
      │     │  book  │     │         │      double entry, two-phase, journal
      │     └───┬────┘     │         │
   ┌──▼─────────▼──────────▼─────────▼──┐
   │                core                │  money, ids, digests, canonical JSON
   └────────────────────────────────────┘
```

`gate` also asks `flow` whether the rules allow it. `market` stands beside `gate`, on `book`
and `core`. `proof` stands alone on `core`, because it checks the others and
may borrow no idea from them
([0015](../decisions/0015-a-figure-can-be-worked-out-again-by-a-stranger.md)).
`sim` drives the whole from a seed, and `laicai` is the binary.
`scripts/arch.py` fails the build if a crate reaches where it should not.

Parts that share much knowledge live close together, and parts that live apart
share little (Khononov, *Balancing Coupling*). `book` does not know what an
account is for; `seal` logs bytes and knows nothing of money.

## The parts

**core.** Money is an integer count of minor units with its currency. Rates,
units and proportions are integers with a fixed scale. Floating point does not
compile, every rounding has a name, and a hash made for one purpose cannot pass
for another.

**book.** TigerBeetle's model on purpose: accounts with four totals, transfers
that post or first reserve, and chains that succeed whole. Two things are
added. Every account belongs to a client, and no transfer crosses between
clients. Every transfer has the day it counts for beside the moment it was
booked, so a correction is a new fact with an old date. The journal is synced
before anything is acknowledged, cuts off what a crash left, and refuses to
open on damage. The signed log says how long it has to be
([0016](../decisions/0016-the-log-is-the-commit-record.md)). Settled history
can live on disk, and can always be built again from the journal
([0017](../decisions/0017-settled-history-lives-on-disk.md)).

**lens.** Funds hold funds that hold companies. The graph is flattened once,
and a client's exposure is then one pass of multiplying and adding. Values are
never divided on the way, so the exposure of a sum is the sum of the
exposures, and a change can be applied as a change. Funds that own each other
are solved as a linear system
([0045](../decisions/0045-a-ring-of-funds-is-solved.md)).

**gate.** What an agent proposes becomes transfers here and is held to the
accounting rules: withholding is there, no more capital is returned than was
paid, a sale takes its share of the cost. The types keep the order. Only `check`
makes a `Checked`, only that makes a `Reserved`, and only that can be approved.
An account's id is computed from client, asset, bank and purpose, so there is
no table of accounts to drift. A circle of debts
([0047](../decisions/0047-a-clearing-carries-its-proof.md)) and a payment
house ([0054](../decisions/0054-a-payment-waits-or-is-final.md)) are here too:
they are bookings that a rule has to allow.

**flow.** What a stranger typed goes into a vault, and the agent gets a handle. A
proposal that rests on such text is marked, and a reviewer has to read it. Who
may do what is a Cedar policy that a compliance officer can read, and an agent
comes in with a signed capability for one client, some tools and a short time.

**seal.** Every answer, decision and refusal is an entry in a Merkle log with
signed heads (RFC 9162). A receipt proves that the answer is in the log and was
the latest one to its question. `verify_claims` finds the figures in a draft and
holds them to the ones that were served.

**wire.** The road of a request: read within a size limit, checked against its
capability, answered, stripped of fields its tool did not declare, given
pseudonyms, searched for anything sensitive, logged, signed, sent. One thread
has the books and another the disk, and the first goes on while the second syncs
([0065](../decisions/0065-the-books-go-on-while-the-disk-syncs.md)). Other
machines get a flush while that sync runs
([0071](../decisions/0071-a-flush-goes-out-before-this-disk-has-it.md)). Everybody
who waits for the disk shares one flush and one signature
([0011](../decisions/0011-one-writer-many-agents.md),
[0058](../decisions/0058-nobody-at-the-door-keeps-the-others-out.md)). People
decide through a door that no agent's token opens
([0012](../decisions/0012-a-person-has-their-own-door.md)).

**market.** An order that waits is an open reservation in the book, so there is
one record and nothing to reconcile after a crash
([0033](../decisions/0033-an-open-order-is-an-open-reservation.md)). Matching
(`orders.rs`) knows no money, and settling (`venue.rs`) is all that does. The
gym ([0044](../decisions/0044-agents-train-in-the-real-book.md)), the lag
([0052](../decisions/0052-a-lag-is-judged-by-orders.md)) and the replay of a
strategy ([0053](../decisions/0053-an-account-can-die.md)) use the same book.

**sim.** The gateway, its records and a payment house as a function of a seed, after FoundationDB and
TigerBeetle: honest and invented claims, poisoned memos, careless reviewers, a
clock that leaps, a disk that tears and flips bits. As it goes it checks
the starred promises. A failing seed replays exactly.

**Outside the workspace.** `extensions/duckdb` shows the records as tables
([0040](../decisions/0040-records-as-tables.md)), `extensions/gym` is the
Python end of the gym, and `extensions/fuzz` feeds strangers' bytes to every
reader. None holds a rule of its own.

## Not built, on purpose

| | Why not |
|---|---|
| A writer for each core | One writer is held up by the disk long before the processor. Clients share nothing, so the book could be split without changing a rule. |
| A vote on who takes the bookings | Records can be held by enough machines before anyone is answered ([0039](../decisions/0039-kept-means-on-enough-machines.md)). Who serves next is a person's word. |
| `io_uring` | The limit is the flush, and no way of asking for it makes it shorter. Sharing it does. |
| The market, clearing and payment house behind the server | They run from the command line, and the market and the clearing are not in the simulator yet. Doors for traders and parties are changes of their own. |
| Fees in the market, orders that lapse at a time, one balance for a trader in several instruments | Each is a change of its own. |
| Proofs of the gate's rules | The arithmetic is proven, the rules are tested. They are the next candidates. |
| Reading each bank's own export | The part most particular to each bank. SWIFT MT535, MT536, MT940 and camt.053 are read. |
| Proof of a figure to someone who may not see the inputs | `laicai recheck` proves it to whoever may. |

## What is assumed

- Prices and reference data are right when they are loaded.
- One process holds the book, and is its only writer.
- The operator keeps the notary's and the issuer's seeds safe.
- Withholding rates on file are the statutory ones. Another rate may be a
  treaty's, so it goes to a person and is not refused.
- Fractions of a micro-unit after a split are not paid for.
