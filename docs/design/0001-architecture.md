# 0001 · The architecture of laicai

*Status: accepted. Supersedes nothing; everything else builds on it.*

## The problem, in one paragraph

A wealth manager's books are the most boring and the most dangerous data in
the building. Boring, because they are mostly integers that must add up.
Dangerous, because a wrong integer is someone's school fees. Now everyone
wants an AI agent to read those books, answer the family's questions,
draft the quarterly letter, and clear the backlog of corporate actions that
a human currently books by hand. Language models are good at all of that
and bad at exactly one thing the books cannot forgive: being reliably,
checkably right. laicai is the piece in between. It lets an agent see what
it should, do what it may, and prove what it said, and it makes the rest
impossible rather than unlikely.

## What must always be true

The invariants are the specification. Each has a name, a one-line
statement and the tests that hold it, in [`INVARIANTS.md`](../INVARIANTS.md).
In short:

- money is never created or destroyed by a booking, on any ledger;
- nothing an agent proposes reaches the posted books without a human who
  is not the proposer;
- text from outside never steers a booking on its own;
- an agent sees one client, and only through the tools its capability names;
- every answer an agent receives can be checked later by someone who
  trusts nothing but a public key;
- a crash loses at most the last, unacknowledged command, and never
  invents one.

Everything below exists to keep those six sentences true.

## Five shapes we considered

We sketched five architectures seriously enough to find where each breaks.

**A. A thin MCP proxy over the existing database.** The agent gets
read-only SQL views and a "propose" endpoint. Cheapest by far, and it is
what most teams ship first. It fails on four of six invariants: isolation
is a `WHERE` clause someone will forget, answers carry no provenance,
memo text flows straight into the model, and "read-only" says nothing about
what the model *writes* into a client letter.

**B. An event-sourced ledger with a booking agent and guardrail prompts.**
Better history, same weakness: the guardrails are themselves model calls.
A defence that works 98 % of the time against an adversary who gets
unlimited tries is not a defence. (`MCPSecBench` measures exactly this
across seventeen attack types; prompt-level defences leak on most of them.)

**C. A verifiable ledger database at the core.** In the spirit of
`GlassDB`: every read comes with a proof against a signed digest. Superb
provenance, and an honest answer to "was this number real". But it proves
the *storage*, not the *accounting*: a perfectly verifiable record of a
dividend booked without its withholding tax is still wrong. And the full
system is heavy for a component that must run beside every agent.

**D. A full dual-model quarantine.** `CaMeL`'s design: a privileged planner
that never sees untrusted data, a quarantined reader that never acts, and
an interpreter tracking capabilities through every value. The strongest
injection story in the literature, and a research system's weight to carry.

**E. A deterministic gateway.** A small, exact core (ledger, look-through,
accounting gate, audit log) behind a capability-scoped MCP face, with the
whole thing runnable as a deterministic function of a seed so it can be
simulated under faults.

| | A | B | C | D | E |
|---|---|---|---|---|---|
| Accounting invariants enforced in code | no | partly | no | no | **yes** |
| Answers provable to a third party | no | no | **yes** | no | **yes** |
| Injection cannot steer bookings | no | no | no | **yes** | **yes** |
| Isolation is structural | no | no | partly | partly | **yes** |
| Fits beside one agent, one process | **yes** | **yes** | no | no | **yes** |
| Testable under deterministic simulation | no | no | partly | no | **yes** |

E wins, and it does so by borrowing the one idea each loser got right:
C's signed digests and freshness proofs live in the audit log; D's
"untrusted data travels as an opaque handle" lives in the vault; B's
append-only history lives in the journal. A's simplicity lives in the
deployment story: one binary, stdin and stdout.

## The shape

```
            agent (any MCP client)
                     │  JSON-RPC, over stdio or HTTP
   ┌─────────────────▼──────────────────┐
   │                wire                │  frames · versions · pin · guards
   └──┬─────────┬──────────┬─────────┬──┘
      │         │          │         │
 ┌────▼───┐ ┌───▼────┐ ┌───▼───┐ ┌───▼───┐
 │  lens  │ │  gate  │ │ flow  │ │ seal  │  look-through · accounting ·
 └────┬───┘ └───┬────┘ └───┬───┘ └───┬───┘  labels & policy · audit log
      │     ┌───▼────┐     │         │
      │     │  book  │     │         │      double entry · two-phase · journal
      │     └───┬────┘     │         │
   ┌──▼─────────▼──────────▼─────────▼──┐
   │                core                │  money · ids · digests · canonical JSON
   └────────────────────────────────────┘
```

`gate` also asks `flow` about labels. `sim` drives the top of this stack
with a seed; `laicai` is the binary.

Crate boundaries follow Khononov's rule of thumb from *Balancing Coupling*:
components that share a lot of knowledge should live close together, and
components that live far apart should share little. `book` and `gate`
share the chart of accounts, so `gate` owns it and `book` stays oblivious
to what an account is *for*. `seal` knows nothing about money at all; it
logs bytes. `wire` is the only crate that knows MCP exists, so when the
protocol changes again (it changed shape twice in eighteen months) the
blast radius is one directory.

`market` came later too and sits beside `gate`: it depends on `core` and
`book`, and only the binary depends on it.

`proof` came later and stands apart from the picture: it depends on
`core`, and only the `laicai` binary depends on it. It works a client's net asset value out
again for somebody who does not trust the rest of this diagram, so it may
not borrow the book's, the lens's or the log's idea of anything
([0015](../decisions/0015-a-figure-can-be-worked-out-again-by-a-stranger.md)).

## The components, and the decisions inside them

### core: integers all the way down

Money is an `i128` count of minor units tagged with an ISO 4217 currency.
Rates carry ten decimal places, unit quantities six, proportions nine
(parts per billion). The workspace lints *deny* floating-point arithmetic;
there is no `f64` to be tempted by. Every rounding is explicit and named,
banker's rounding by default, and allocation uses the largest-remainder
method so that splitting 100.00 three ways gives 33.34, 33.33, 33.33 and
never loses the cent. Hashes are BLAKE3 in key-derivation mode with one
context string per purpose, so a hash made for one job can never be
passed off as another. JSON that gets hashed is canonicalised by RFC 8785
and may contain integers only; a float in a hashed document is an error,
not a rounding.

### book: TigerBeetle's ledger, shape for shape

The book copies the data model of TigerBeetle deliberately: accounts with
four running totals, transfers between two accounts on one ledger,
two-phase transfers (reserve, then post or void, or let lapse), and linked
chains that succeed or fail together. Payment-systems literature calls
this the split between provisional and final settlement (Turner and
Wunnicke, *Managing the Risks of Payment Systems*); laicai maps it
directly: an agent's proposal is provisional, a human's approval makes it
final. Keeping the shape identical means a deployment can move its books
onto a TigerBeetle cluster later without changing what an account is.

Two additions. Every account belongs to a *cell* (a client), and a
transfer between cells is refused by the book itself, so isolation is a
property of the data rather than of every query. And every transfer
carries an effective date beside the book's own timestamp, making the
ledger bitemporal: a restated dividend is a new fact with an old date,
and `laicai report` gives a client's cash and units for any day, as known
at any moment. `laicai reproduce` goes the rest of the way for an
archived answer, by replaying the journal to that moment and asking
again. Prices are the exception: the book does not hold them, so both
rely on the office file the answer was given from.

The journal frames every command with its length, a digest and a link to
the frame before it, and syncs before the command is applied (in a market,
before any order of the round is answered). Small batches
go into space zeroed beforehand, because a sync that also records a new
file size takes about twice as long. A crash leaves some sectors of a write
and zeros for the others, and that is cut off. A frame that is whole and
fails its checksum, or has a gap although a later batch follows it, is
damage, and the journal refuses to open rather than guess. That distinction is the central lesson of
protocol-aware recovery (Alagappan et al., FAST 2018). A journal that
simply lost its end looks like a crash from the inside, so the signed log
keeps the journal's position and a restart compares them ([decision
0016](../decisions/0016-the-log-is-the-commit-record.md)). A failed
`fsync` poisons the journal for good, because after a failed sync the
kernel may already have dropped the dirty pages and a retry that
"succeeds" proves nothing (Rebello et al., ATC 2020).

In memory, accounts and transfers lie in arrays in the order they came,
which grow a block at a time, and an index of eight bytes a row finds them.
A standard map copies every row when it doubles, and the batch that finds
it full waits ([decision
0030](../decisions/0030-five-upgrades-chosen-by-measurement.md)).

What is settled never changes, so it need not stay in memory. With
`serve --history`, transfers and movements leave it in stretches of 32
thousand for files that are sorted, written once and merged in the
background: a log-structured merge tree (O'Neil et al., 1996) whose files
are B+-trees. Each parent page holds its children's digests, so what is
read is what was written, up to a checkpoint the signed log names. In a
page the rows are packed by column, and a column that is the same in all
of them is written once ([decision
0031](../decisions/0031-rows-are-packed-by-column.md)). The
accounts and the open reservations stay in memory, because every transfer
needs them. A command's reads of the past happen before it changes
anything, so a disk that fails leaves the book as it was. The files are
derived: delete them and they are built again from the journal
([decision 0017](../decisions/0017-settled-history-lives-on-disk.md)).

Expiry deserves a sentence because the property test found a real bug
there. Events inside one batch get consecutive timestamps, so a deadline
can fall *between* two transfers of the same batch. The book now evaluates
deadlines at batch boundaries only. Every replica draws the line in the
same place, which is all determinism needs.

### lens: look-through as sparse linear algebra

A family that holds a fund that holds a fund holds, in the end, slices of
companies. The look-through graph is flattened once into a CSR layout
(offsets, issuers, weights in parts per billion) in topological order, so
computing a client's exposure is a single pass that multiplies values by
weights and accumulates per issuer. Kepner and Gilbert's framing of graph
algorithms as semiring operations gives the extension point: the same
propagation computes reachability, maximum depth or minimum weight by
swapping the semiring.

Funds may hold each other, and then there is no such order. A ring of
them is taken as one step: what its funds hold in the end is the solution
of a small linear system, found exactly and rounded once ([decision
0045](../decisions/0045-a-ring-of-funds-is-solved.md)).

Exactness takes care. A fund's weights may sum to less than one (cash,
derivatives, unknowns); the remainder goes to an explicit `UNMAPPED`
issuer rather than vanishing, and each flattened instrument's weights are
apportioned to sum to exactly one billion. Values are accumulated as
`value × weight` without dividing, so the view is *linear*: the exposure of
a sum is exactly the sum of the exposures. That linearity is what makes
incremental maintenance correct.

Incremental maintenance follows DBSP: the change in a join is the change in
one side joined with the old other side plus the new first side joined
with the change in the other. A trade is a change in holdings; a fund
rebalancing is a change in the graph; both reduce to a delta. Deciding
*whether* to apply a delta follows Databricks' Enzyme: a small cost model
compares the delta, a rebuild of the affected clients, and a full
recomputation, and correctness rules come first (a new rule set or a new
kernel version forces a full rebuild, whatever the cost). A property test
holds the line: after any sequence of trades, rebalancings and
redefinitions, the incremental view equals the full recomputation, to the
unit.

### gate: accounting rules, not suggestions

The gate turns a proposal into transfers and checks them:

- a dividend's net and withholding legs sum to its gross, and withholding
  is present when the security's statutory rate says it must be (absent
  is a refusal, different is a review, since treaty rates exist);
- a return of capital never exceeds the remaining cost basis, *counting
  reservations already open*, so two proposals cannot each pass alone and
  overdraw together;
- a split keeps whole units, pays cash for the fraction at the post-split
  price, and conserves value to within half a cent (property-tested
  across ratios and prices);
- the client must actually hold the security, at the bank the event is
  said to have happened at.

The gate owns the chart of accounts, and an account's id is computed,
not allocated: client, ledger, instrument, custodian and purpose packed
into 128 bits. Where an asset is kept is therefore part of the book and
not a column beside it. A share at two banks is two position accounts on
one ledger, so one balance check covers both, a client's accounts are one
contiguous range of ids whichever banks hold them, and a custodian's
statement can be held against the book line by line with no mapping
table to drift. Cost basis and income stay with the client: they belong
to the holding, not to whoever keeps it this year.

A promise to a private fund is kept the same way. Five accounts per
commitment: money paid in and money sent back, and beside them the
promise itself, split into what has been drawn and what can still be
called. The uncalled account may not go below zero, so a call for more
than was promised is an overdraft, refused by the same rule that stops
cash being spent twice, and a call waiting for approval holds its share
of the promise as a pending transfer holds cash. Nothing about private
assets needed a second engine.

What such a holding is *worth* is not the book's to know. The manager's
figure is stored with its date and quoted with it; `lens` carries it
forward by the calls and distributions since and computes the internal
rate of return. No closed form exists for that rate, so every
implementation searches. Ours searches in sixty-four-bit binary fixed
point over a daily factor at or below one, rounding every product both
ways, and returns the two rates the true one lies between. Descartes'
rule of signs and Norstrøm's criterion decide beforehand whether there
is exactly one rate to find; if not, the answer is that there is not.

The gate also routes. Following `ExtractConf`, a proposal may carry a
second reading of the same source document; if the two disagree, a person
decides. The gate knows whose each reading is, and one reader agreeing
with itself is sent to a person as well, because it is still one reader.
A proposal that cites a sealed memo is marked as steered
by untrusted text and can only go to review. Above a materiality
threshold, everything goes to review. "Routine" never means "posted":
routine proposals are reserved exactly like the rest and merely flagged as
safe to approve in bulk.

Readings may be produced however the agent likes. The "Let Me Speak
Freely" result (Tam et al., EMNLP 2024) is that forcing a model into a
rigid output format while it reasons costs accuracy, so laicai asks only
that the *final* proposal fit the schema; the reasoning before it is the
agent's business.

The types make the order unskippable: only `check` makes a `Checked`, only
a `Checked` makes a `Reserved`, and only a `Reserved` can be approved.

### flow: what may be read, and what may steer

Every value has a confidentiality (public, one client, or restricted) and
an integrity (trusted or untrusted). Combining values joins their labels,
and labels only ever tighten; this is FIDES's model reduced to the two
questions a gateway must answer. Memo lines, counterparty names and
anything else a third party typed are stored in a vault, and the agent
gets a handle like `memo:1:7`. It can cite the handle; it can never read
the text. That is the quarantine half of CaMeL without the second model.

Authorisation is Cedar. The policy is a text file compliance can read,
deny-by-default, with `forbid` rules that hold the lines no `permit` may
cross: agents never post, nobody approves their own proposal, untrusted
text never posts unreviewed. Cedar's semantics are mechanised in Lean,
which matters for a component whose one job is to say no correctly.
Policy reasons are sorted before they are returned, because Cedar reports
them as a set and determinism does not get a day off.

Agents authenticate with short-lived, ed25519-signed capability tokens
naming one client and a set of tools, in the manner of the credential
vending Apache Polaris does for table access. There is no other way in.

### seal: the log that makes lying expensive

Every answer an agent receives is appended to a Merkle log (RFC 9162's
tree, the one Certificate Transparency runs on; Crosby and Wallach showed
the same structure gives logarithmic proofs for tamper-evident logging),
and the log's head is signed after every append. The agent gets a receipt:
an inclusion proof, the signed head, and a freshness proof. Freshness is
`GlassDB`'s contribution: each head also commits to a map from
"question" to "latest answer", so a receipt proves not only that an answer
was given but that it had not been superseded when it was given.

The archive stores entries and heads in order; `laicai verify-log` replays
it and checks every head. Flipping one bit anywhere is caught.

Receipts make one more check possible: `verify_claims`. It finds every
number in an agent's draft, reads ambiguous ones in both German and
English conventions (`1.234` is either), and asks whether some served
figure, rounded to the precision the text shows, is that number. "4,2 Mio. €"
passes against 4 213 775,12; "4,3 Mio. €" does not. Dates, years and
identifiers are skipped on purpose, because a checker that cries wolf
gets switched off.

### wire: MCP, bounded

The gateway speaks the 2026-07-28 revision of MCP, where the handshake is
gone and every request carries its version, and still accepts the older
`initialize` for clients that have not moved. Request lines are capped at
one mebibyte, read through a bounded reader, so an absurd message costs an
error rather than the process. This is Nygard's bulkhead, applied at the
frame. Each tool's output passes three guards: fields not declared for the
tool are dropped (`AirGapAgent`'s minimisation), client identifiers are
replaced by keyed pseudonyms stable within a client, and the final bytes
are searched for every string marked sensitive. If one is found, the
answer is withheld. That last guard has never fired in a simulation run,
which is how it should be: it exists for the day someone adds a field and
forgets.

The tool definitions are hashed into a pin published with every listing,
so a client can notice if the tools it was approved to use start
describing themselves differently.

Four later decisions live here, each with its own record. Many agents
are served over HTTP by one writer, in turns, and answers waiting on the
same disk flush share it and one signature
([0011](../decisions/0011-one-writer-many-agents.md),
[0058](../decisions/0058-nobody-at-the-door-keeps-the-others-out.md)). A
person decides through a door no agent's token opens
([0012](../decisions/0012-a-person-has-their-own-door.md)). An agent
that must act on a document writes a plan over handles, and the gateway
reads the document and fills in the figures, so that what the document
says never passes through the model
([0013](../decisions/0013-the-agent-writes-the-plan-the-gateway-reads-the-mail.md)).
And the same log can stand in front of other people's MCP servers, whose
tools are shown only while their definitions match the ones a person
approved
([0014](../decisions/0014-other-peoples-tools-are-pinned-before-they-are-shown.md)).

### gate: debts that run in loops

If A owes B, B owes C and C owes A, the smallest of the three debts can be
taken off all of them and nobody is worse off or has paid anything.
`laicai net` finds the most that can be cancelled that way in a whole
circle of parties, proposes it, and books it once a person has approved
it. A circle is one cell and one currency, for the reason a venue is.

The question is a maximum circulation: every debt is an arc, and what is
cancelled has to flow in loops. `netting::clear` turns it round and looks
for the least that has to be *left*, which is a cheapest flow from those
who owe more than they are owed to those of whom the opposite is true. It
is Ford and Fulkerson's primal-dual method, on a graph that is first cut
down to its strongly connected parts, because a debt on no loop is never
cancelled. The answer comes with a level for every party, which is the
dual solution of the linear programme, and `netting::verify` reads those
levels in one pass over the debts and believes nobody. The search can be
replaced by any other without anything here having to be trusted again
([0047](../decisions/0047-a-clearing-carries-its-proof.md)).

A clearing too long for one chain of transfers is a sum of loops, like
any circulation. `netting::split` takes the loops off one by one and
fills chains with them, so the book is fair after every chain and a crash
between two leaves nothing to mend but the rest to book
([0049](../decisions/0049-a-large-clearing-is-several-fair-ones.md)).

A debt that is open is an open reservation, from what its debtor owes to
what its creditor is owed, as an order is in the market
([0033](../decisions/0033-an-open-order-is-an-open-reservation.md)). A
clearing settles as much of each reservation as is cancelled, reserves
the rest again under the same number, and then sets off, for every party,
what it is let off against what it lets others off. The accounts are
flagged so that neither side can be set off for more than was settled
there, which the book refuses by itself. After a fair clearing both sides
of every party stand at nought, and that is checked on a copy before the
clearing is written.

All of this is in `gate` and not in a crate of its own because it is a
kind of booking: an agent proposes it, the policy is asked, a person
approves it, and the chart of accounts is `gate`'s. Who proposed and who
approved is in the signed log and not in the book, and the log comes
first ([0016](../decisions/0016-the-log-is-the-commit-record.md)).

The payment house is in `gate` too, under `paying`. It moves money where
the circle cancels debts: a payment is a posted transfer or an open
reservation, and a release of several is one chain
([0004](0004-moving-money.md)).

### market: an order book that is nothing but reservations

`laicai market` lets several traders buy and sell one instrument for one
currency. A venue is one cell, and its traders are accounts in it, so the
rule that value never crosses cells is untouched: an exchange is what
happens inside a cell.

The usual design keeps an order book in memory and a ledger beside it,
and then has to keep the two in step through every crash. Here there is
one store. An order that waits is an open reservation in the book: a
buyer's cash or a seller's units, moved into escrow provisionally. Its
price and its number ride on the reservation, and its number is the
book's timestamp of the transfer that first reserved it, which is its
place in the queue. A restart replays the journal and reads the order
book off the open reservations
([0033](../decisions/0033-an-open-order-is-an-open-reservation.md)).

An arriving order is one linked chain, and the book takes the chain whole
or refuses it whole. An order that only waits is one reservation of the
whole order at its own price, and the book is the judge of whether the
trader can cover it. An order that trades asks the same question of the
trader's account first, with the book's own arithmetic. If the answer is
yes, the trader pays each waiting order it meets directly; each of those
settles its reservation into escrow for what trades and reserves the rest
again under the same number; escrow pays the arriving trader once; and
only what is left of the arriving order is reserved. If the answer is no,
the whole order is reserved first as if it were to wait, and the book
judges that chain as it always did, so a refusal is still the book's.
The market's question chooses between two chains and nothing else. The
book checks every transfer of either, and a property test walks both
ways through the same histories and holds them to the same answers
([0038](../decisions/0038-an-order-that-trades-pays-directly.md)).
Matching is price then time, at the waiting order's price, the way
Harris describes a continuous order-driven market in *Trading and
Exchanges*. An order that would meet its own trader's order stops.

The matching itself (`orders.rs`) imports nothing from the book and
decides a trade before anything changes; the settlement (`venue.rs`) is
the only part that knows what money is. `market` depends on `core` and
`book` and nothing else, and only the binary depends on it. It is not in
`gate` because `gate` is about what an agent may propose and a person
approve, and nobody approves a match. It is not in `book` because the book
should stay oblivious to what a reservation is *for*.

Instruments share nothing: each has its own venue, book and journal, and
a trader's cash in one is not their cash in another. So `laicai market`
runs several at once. The orders waiting are taken as a round, sorted by
instrument, and the longest pile goes to the first free thread
(`floor.rs`,
[0043](../decisions/0043-the-longest-queue-goes-to-the-first-free-thread.md)).
How many threads there are shows in the time it takes and nowhere else.

Two limits are the book's own and are reported as such: no total of an
account may pass the largest signed 128-bit number, and one order meets at
most a thousand others, so that its chain stays far inside one journal
frame.

`market::gym` is a training ground for agents. A recorded day is a table
of markets and one run of sixteen-byte acts, named by its digest. A game
is a venue with a book of its own. It starts with whoever was waiting at
that moment, and from then on the recorded orders and the agents' go
through `venue.rs` alike: one queue, one ledger.
A hall is many games that step together over threads; a step moves all of
them or none, and what comes out does not depend on how many threads there
are. `laicai gym serve` puts a hall behind a pipe, `extensions/gym` is the
Python at its other end, and
[0044](../decisions/0044-agents-train-in-the-real-book.md) says why it is
built this way.

`market::lag` asks whether a market that follows another can be caught. It
needs no venue: a day is two lists of quotes on one clock, and an order is a
reservation in a book of its own that is settled, or let go if nothing was
there or the match came back.
[0052](../decisions/0052-a-lag-is-judged-by-orders.md) says why the answer is
in orders and days and not in a median.

### sim: the whole system as a function of a seed

FoundationDB found its bugs by running the database inside a simulator
with a seeded clock, network and disk, for years of simulated time per
night (Zhou et al., SIGMOD 2021). TigerBeetle's VOPR does the same. laicai
is small enough to do it from the first commit. Each tick the simulator
picks, by seed, between honest reads, honest and invented claims,
dividends with and without withholding, a dividend misread as a return of
capital, a fee proposed because a poisoned memo asked for it, a human who
approves, declines, rubber-stamps or forgets, a clock that leaps past
every deadline, and a disk that tears or flips bits in the journal, the
log and the files of history. After every tick it checks the book's
invariants, the audit log, journal replay, and whether anything happened
that never should. A failing seed replays exactly.

To check the simulator itself, we removed the withholding rule from the
gate and ran it: the first seed failed. A simulator that cannot fail is
decoration.

## Performance

Measured, not asserted; numbers and method live in
[`BENCHMARKS.md`](../BENCHMARKS.md). Brendan Gregg's USE method frames
the analysis: for each resource, utilisation, saturation and errors.

One choice deserves its reasoning here. io_uring is the fashionable answer
to database I/O, and the 2026 PVLDB study of it is clear about when it
helps: its first guideline is to check what the bottleneck is. In memory
it is the signature and the policy evaluation. With the journal and the
archive on disk it is the flush, about three milliseconds on the laptop
these numbers come from, and no submission interface makes a flush
shorter. What helps is sharing it: the server answers everything that is
waiting, flushes once, and only then lets the replies go, which took the
durable server from a few hundred requests a second to several thousand.
Blocking I/O on one writer thread is simpler than a ring and, for this
workload, as fast.

## Outside the workspace

`extensions/duckdb` is a crate of its own with its own lock file. It
makes the journal and the settled history tables in DuckDB, depends on
`core` and `book` alone, and is kept out of the workspace because a
DuckDB extension needs a C entry point, which is unsafe code, and two
hundred crates the binary must not carry. The check of the edges above
does not see it; [0040](../decisions/0040-records-as-tables.md) says
why that was chosen and what the other choice is.

`extensions/gym` is a Python package: the two tasks, the benchmark, PPO,
and the environments for Gymnasium and OpenEnv. It holds no rule of the
market. Everything that has to be exact is on the other side of the pipe,
in the workspace.

## Deliberately not yet

- **The market behind the server, and in the simulator.** `laicai market`
  reads orders from a file and answers on standard output. Traders who see
  only their own accounts, a door for orders over the network, a public
  feed of trades, and seeds that tear the market's journal are each their
  own change. So are fees, orders that lapse at a time, and one balance for
  a trader across instruments.
- **Debts paid some other way, netting behind the server, and netting in
  the simulator.** A debt in a circle gets smaller only by a clearing:
  there is no way yet to say that one was paid by bank transfer, so a
  circle should be given only debts that are still open. `laicai net` runs
  from the command line, and an agent has no tool for it yet. Cash that a
  clearing needs is booked as paid when it is approved; laicai does not
  see the money arrive.
- **Signed payment orders, the payment house behind the server, and the house
  in the simulator.** `laicai pay` takes its input's word for who is paying,
  and flushes every line by itself.
- **A vote on who takes the bookings.** Since
  [0039](../decisions/0039-kept-means-on-enough-machines.md) a record
  can be held by enough machines before it is answered, and what is
  enough is one function, FlexiRaft's quorum within a data centre
  among them. Who serves is still the operator's word. The rest of
  this entry is as it was written before that:
  `laicai follow` keeps a standby copy of
  the journal and the archive, appending only what replays and audits
  and still begins with what it copied before. That is replication after
  the fact: an answer given since the last pass is not in the copy. The
  book is a deterministic state machine fed by a journal of commands,
  which is precisely what Viewstamped Replication and Raft replicate,
  and FlexiRaft's flexible quorums would suit two data centres. Until a
  single node's availability is the problem, a consensus layer is
  complexity without a customer.
- **TigerBeetle as the book.** The shapes match on purpose. Swapping the
  embedded book for a TigerBeetle cluster is a backend change, not a
  redesign.
- **More machine-checked proofs.** The book's arithmetic, rounding and
  the RFC 9162 verifiers have them
  ([0018](../decisions/0018-proofs-are-about-the-code-that-runs.md)).
  The gate's rules do not, though they are written as total,
  side-effect-free checks and are the next candidates, and neither does
  the book's bookkeeping of accounts and chains, which is checked
  exhaustively in a small scope: every history of four commands over two
  accounts, against a second model.
- **Dated prices.** The office file has one price per instrument. With a
  price history beside the journal, `laicai report` could value a past
  day and not only count what was held on it.
- **A writer per core.** Cells share nothing: the book refuses a
  transfer between two of them. So the book could be split by cell, one
  writer each, without changing a rule. It has not been, because one
  writer is bounded by the disk long before the processor, and a second
  writer on the same disk buys nothing.
- **io_uring.** The server's bound with a disk is the flush, about three
  milliseconds here, shared by everyone waiting. A faster way of asking
  for the flush does not shorten it. io_uring would earn its place with
  direct I/O and a journal preallocated on a fast device, on Linux,
  measured there; none of which this was developed on.
- **History on disk by default.** `serve --history` keeps settled
  transfers in sorted files and starts from a checkpoint. Without it the
  whole book is in memory and a restart replays the journal, which is
  simpler, and quick enough for a book of a few hundred thousand transfers.
- **A log that need not be read whole.** A restart reads the signed log
  from its first byte. It checks only the signatures since the log last
  wrote down its own digest, so a log of 200,000 answers takes a fifth of
  a second, but that still grows with every answer given.
- **A custodian's own format.** `serve --office` reads an office from one
  strict JSON file: clients, opening cash and holdings, instruments,
  what the funds hold, and the statement lines and notices since. Turning
  a custodian's export into that file is the part most particular to each
  bank and is not here. What a bank sends afterwards as SWIFT MT535, MT536
  or MT940 files, or as camt.053, is taken in while the server runs, with `--inbox`.
- **Zero-knowledge statements.** Jolt-style proofs could let a family
  verify its NAV calculation without seeing other clients' data. The
  receipts already prove provenance. `laicai recheck` proves the
  computation to an auditor who may see the inputs; proving it to
  someone who may not is the next rung, and an expensive one.
- **A faster JSON parser.** simdjson parses gigabytes per second;
  laicai's messages are kilobytes. This used to say that JSON was noise
  beside one signature. It was not: answers were written out three times and
  copied, which cost more than signing did. Now they are written once.
- **An analytical surface.** DuckDB, reading an export of postings and
  receipts, is the natural home for the reports a back office wants.
  The postings are already ordered and bitemporal; DuckLake's catalog
  model would version the exports.

## Assumptions, stated so they can be challenged

- Prices and reference data come from a trusted source outside laicai and
  are correct when loaded. The gate checks bookings against them; it does
  not check them.
- One process holds the book and is its only writer. Agents are many
  and each has a session of its own, but their requests are answered one
  at a time.
- The notary and issuer seeds are kept in a secret store the operator
  trusts. laicai never generates or stores them.
- Withholding rates in reference data are statutory; treaty rates are
  legitimate exceptions a human confirms, which is why a different rate
  is a review and not a refusal.
- Fractions of a micro-unit after a split are not paid for. No custodian
  pays for them either.
