# 0002 · What we took from the literature, and what we left

*Status: living. Update it when a source changes the code.*

A reading list proves nothing; this is the ledger of what each source
actually changed in laicai, and, just as important, what it offers that we
have not used. "Left" is not "rejected": most of those lines are work
waiting for a reason.

## Agents and their attackers

**CaMeL, *Defeating Prompt Injections by Design*** (Debenedetti et al., 2025)
- Took: untrusted data never enters the model's context. Memo text lives
  in a vault and travels as a handle; a proposal that cites one is tainted.
- Left: the heart of CaMeL, a privileged planner whose program is run by
  an interpreter that tracks capabilities on every value. laicai does not
  run the agent, so it cannot interpret its plan; it can only guard the
  boundary. An agent that guesses a memo's intent from amounts and dates
  is outside what we stop.

**FIDES, *Securing AI Agents with Information-Flow Control*** (Costa et al., 2025)
- Took: the rule that low-integrity input cannot cause a consequential
  action without endorsement (here, a reviewer's attestation). A proposal
  carries one mark for it.
- Left: variable hiding with a quarantined model that inspects hidden
  values under constrained output, and labels joined on every combination.
  laicai had those until 2026-12-30 and nothing read them.

**AirGapAgent** (Bagdasarian et al., CCS 2024)
- Took: data minimisation before the model sees anything. Each tool
  declares its fields; everything else is dropped.
- Left: *contextual* minimisation, where a separate minimiser decides
  per task what is appropriate to share. Ours is a static allow-list.

**MCPSecBench** (Yang et al., 2025)
- Took: its seventeen attack classes as the checklist for the threat
  model, one row each.
- Left: we have not run its playground against laicai. That would turn a
  table of claims into measurements.

**Cedar** (Cutler et al., OOPSLA 2024)
- Took: the language and its deny-overrides semantics; `forbid` rules for
  the lines nothing may cross; failing closed on any error.
  Policies are validated against a schema when loaded
  ([0003](../decisions/0003-policies-are-validated-against-a-schema.md)).

**SymCert** (FMCAD 2026)
- Took: Cedar's symbolic compiler with a solver behind it. `laicai
  check-policy --prove` shows that a policy keeps the floor for every name
  there could be, and each counterexample is asked of Cedar again
  ([0068](../decisions/0068-what-a-stranger-can-check.md)).
- Left: checking the solver's proof when it finds nothing. We trust cvc5 there.

**Conflux** ([arXiv 2611.08768](https://arxiv.org/abs/2611.08768))
- Took: a proposal carries the names of whoever influenced it, not one
  mark ([0069](../decisions/0069-a-reviewer-hears-whose-words.md)).
- Left: names that are dropped again when a task ends.

**Let Me Speak Freely?** (Tam et al., EMNLP 2024) and **ExtractConf** (Kumar, 2026)
- Took: constrain the proposal, not the reasoning; and treat disagreement
  between two independent readings of a document as the signal to route to
  a person.
- Left: ExtractConf's actual engine, a classifier fusing disagreement,
  model uncertainty, OCR and layout signals into a calibrated confidence.
  We use the one binary signal that needs no model.

## Storage and its failures

**Protocol-Aware Recovery** (Alagappan et al., FAST 2018)
- Took: recovery must know the protocol. A frame with sectors missing is a
  crash if nothing that came after it was finished. If something was, or if
  the frame is all there and wrong, it is corruption, and guessing loses
  acknowledged data. Each frame says its place in its batch for this, which
  is their identifier stored apart from the entry.
- Left: the replicated half, CTRL, which repairs a corrupted entry from
  peers. One node has no peers.

**Can Applications Recover from fsync Failures?** (Rebello et al., ATC 2020)
- Took: after a failed `fsync` the page cache cannot be trusted and a retry
  proves nothing. The journal poisons itself.
- Took: direct I/O does not remove the failure cases, one reason not to
  move the journal to it.
- Left: nothing we know of.

**FoundationDB** (Zhou et al., SIGMOD 2021)
- Took: the system as a deterministic function of a seed, tested in
  simulation with injected faults, and the habit of proving the simulator
  can fail.
- Left: `BUGGIFY`, fault points compiled *into* the production code paths,
  and swizzle-clog style network faults. Our faults come from outside: the
  disk, the clock, the agent and the reviewer.

**Tamias** (SOSP 2026)
- Took: one tape for every choice of a run, that a fuzzer changes by the code
  it reached. In our simulator that reached 0.2% more than chance did
  ([0070](../decisions/0070-a-run-can-be-written-down.md)).
- Left: steering the order in which real threads run.

**High-Performance DBMSs with io_uring** (Jasny et al., PVLDB 2026)
- Took: its first guideline, to establish that I/O is the bottleneck
  before reaching for io_uring. With large batches it is 8% of the time.
  With single transfers it is nearly all, and there the paper finds that
  linking a write to its fsync gains nothing over issuing them in turn. So
  we made the sync itself cheaper ([decision
  0030](../decisions/0030-five-upgrades-chosen-by-measurement.md)).
- Left: everything else, on purpose.

**Viewstamped Replication Revisited** (Liskov & Cowling, 2012) and **FlexiRaft** (Yadav & Rahut, CIDR 2023)
- Took: the constraint they impose on a single node today. The book is a
  deterministic state machine over a command log, with time as an input,
  so it can be replicated later without redesign.
- Left: replication itself.

## Proof and provenance

**Efficient Data Structures for Tamper-Evident Logging** (Crosby & Wallach, 2009)
- Took: the history tree, logarithmic inclusion and consistency proofs.
  A log is only tamper-evident if someone other than the logger remembers
  its heads, so there is a witness to run elsewhere
  ([0005](../decisions/0005-witnesses-countersign.md)).
- Left: gossip. Two witnesses do not talk to each other, so a notary that
  shows each of them its own history is caught only when somebody compares
  what they hold.

**GlassDB** (Yue et al., PVLDB 2023)
- Took: freshness. Each head commits to a map from key to latest entry.
- Left: its two-level persistent tree, deferred verification and batching.
  Ours is a trie over hashed keys, and we sign every call.

**Jolt** (Arun, Setty, Thaler, EUROCRYPT 2024) and **Verus** (Lattuada et al., SOSP 2024)
- Took: the aim, not the tools. The book's arithmetic, rounding and the
  Merkle verifiers are proven with Kani, on the code that runs
  ([0018](../decisions/0018-proofs-are-about-the-code-that-runs.md)).
- Left: Verus itself, whose proofs have no bound on size, and Jolt:
  nothing runs in a zkVM.

**VeruSAGE** ([arXiv 2512.18436](https://arxiv.org/abs/2512.18436))
- Took: the gate's arithmetic proven, and its list of how models cheat at
  proofs. Every proof says what it means to reach, and one that does not
  reach it fails ([0068](../decisions/0068-what-a-stranger-can-check.md)).
- Left: its benchmark of proofs written by models, and Verus.

**DeterV** (PLOS 2026)
- Took: prove what each thread does alone, and let the order between them
  follow. So the ledger is proven to take what the matcher calls certain.
- Left: a proof of the channel between the two threads.

## Views and kernels

**DBSP** (Budiu et al., VLDB 2023)
- Took: the rule for incrementalising a bilinear operator, applied to
  holdings joined with flattened weights, and the insistence that the
  incremental result equal the batch result exactly.
- Left: the general circuit model, and incremental *recursion*. A change
  to the fund graph re-flattens the affected funds from scratch.

**Enzyme** (Yadav et al., SIGMOD 2026)
- Took: refresh as a planning problem with correctness rules first and a
  cost model second.
- Left: change-set batching across many views and its statistics-driven
  costing; our cost model is two constants.

**Parsing Gigabytes of JSON per Second** (Langdale & Lemire, 2019)
- Took: the lesson that framing must be decided before parsing; lines are
  bounded before any JSON work.
- Also: loops over bytes without a branch on what they hold, which the
  compiler then does many at a time. That is how a row finds out whether it
  still fits its page.
- Left: SIMD parsing. Messages are kilobytes.

**Cache-Conscious Structure Layout** (Chilimbi, Hill & Larus, PLDI 1999) and
**Weaving Relations for Cache Performance** (Ailamaki et al., VLDB 2001)
- Took: where the time goes when the instructions do not change, and the
  cure of the first: put what is touched together into one cache block. A
  transfer in memory is one line and names its accounts by row number
  ([0046](../decisions/0046-a-transfer-is-one-cache-line.md)).
- Left: columns within a page, which is the second. It helps a scan of a
  few fields; a market writes whole transfers and reads next to none. The
  pages on disk are by column already.

**Resizable Arrays in Optimal Time and Space** (Brodnik et al., WADS 1999),
as told in Tarjan & Zwick's *Optimal resizable arrays* (2022)
- Took: an array that grows by adding blocks and never moves an item, so
  that a book of ten rows takes the room of sixteen.
- Left: its bound on wasted space. Our blocks double until they are 4,096
  rows and stay that size, which finds a row with one shift.

## Markets and payments

**The LOB-Impact Benchmark** (arXiv 2610.27100, 2026)
- Took: its test. An agent buys in a hundred steps and the price is
  followed until long after. The recorded days in `laicai gym` fail it, as the
  paper says a replay must, and the market that reacts (`--impact`) was added
  for that.
- Left: its neural markets. All of its generative models fail their own test,
  and one would bring floats and a graphics card into a game that replays to
  the byte.

**Online Queue-Position Estimation** (arXiv 2612.36065, 2026)
- Took: that a guess of who cancelled can be marked where every order is
  published, and that a cancel's size against what came lately is the best
  sign there is. `laicai gym measure` marks our two guesses.
- Left: its trained estimator, which does better there than a fixed rule.
  We have not tried one: a fixed rule needs no training day of each venue.

**An Efficient Liquidity Savings Mechanism** (Duffie, Singh & Wang, 2026), as
told in its slides
- Took: the question what a day could have settled at best. We answer it with
  the netting solver there was, and its proof.
- Left: its mechanism, which splits payments. A house here settles each whole
  and in its sequence, as whoever sent it expects.

**The Verified Limit Order Book** (arXiv 2612.29770, 2026)
- Took: the claim worth proving, that the book does what a plain list of
  orders would. [`orders/proofs.rs`](../../crates/laicai-market/src/orders/proofs.rs)
  proves it with Kani of the Rust that ships, for any book of up to two or
  three waiting orders.
- Left: its prover, Rocq, and with it proofs for any number of orders. That
  would be a second order book, written to be proved.

**The World's Fastest Matching Engine** (arXiv 2606.01183, 2026)
- Took: its public benchmark, in which laicai is right and
  [last of four](../benchmarks/market.md#the-public-benchmark-where-laicai-comes-last).
- Left: its engine, which is not published.

**Risk-Based Auto-Deleveraging** (arXiv 2603.15963, 2026) and a later paper on
fairness in it (2612.40535)
- Took: the rule that cuts whoever carries the most for what they are worth
  first, until all who are cut carry the same. `laicai deleverage` works it out
  to the unit and holds a venue's own plan to it.
- Left: its choice of how much to cut, and its models of how prices move.

**Trading in the Sunshine or in the Shade** (arXiv 2606.15715, 2026)
- Took: that a venue which runs slow orders in public shows whole orders, so what
  they do to a price can be measured. We did it again on seven weeks of our own and
  [found much the same curve](../benchmarks/gym.md#a-market-that-answers).
- Left: its comparison with orders hidden in parts, which needs guesses about who
  gave which.

**Combinatorial Arbitrage in Prediction Markets** (arXiv 2610.23517, 2026)
- Took: the question which prices contradict each other when bets are tied by
  logic. `laicai odds` answers it for bets of which at most, at least or
  exactly one is won, and for one that follows from another, with the orders that prove it.
- Left: ties of any other shape, which need a general solver, and finding the
  ties by having a language model read the questions. Here a person or the venue says them.

**Deepening the Secondary Market** (arXiv 2605.02436, 2026)
- Took: that a little cash from outside goes a long way in a clearing.
  `laicai net --cash-helps` says whose, and whom to lend a sum.
- Left: its protocol on a blockchain and its price for the lender's risk.

**FinVerify** (arXiv 2611.20423, 2026)
- Took: that a true figure can be quoted for the wrong period. `verify_claims`
  marks one that stands beside another day than it was served for.
- Left: its verdict by a language model, which is an opinion, and what laicai
  signs is not one. Its checks of definitions and of companies compared are
  therefore missing here.

## The books

**Balancing Coupling in Software Design** (Khononov): crate boundaries
follow knowledge shared, and the design record states each crate's secret.

**Release It!** (Nygard): bounded input (bulkhead), fail fast on policy
errors, a cap on open reservations (back-pressure), a poisoned journal
rather than a limping one. A second reading added a limit on what a vendor's
server is sent in a day before a person looks. Left: no circuit breaker around a
vendor, which would add a state to explain and protect only who called it.

**Managing the Risks of Payment Systems** (Turner & Wunnicke): provisional
versus final settlement became propose versus post. Its three mistakes of a
payment order, the wrong beneficiary, the wrong amount and the same order
twice, are each shown to whoever approves. Left: finality rules across
institutions.

**Distributed Ledgers** (Townsend): the framing of a ledger as an
information and commitment device shaped why receipts matter. No mechanism
from it is implemented.

**Systems Performance** (Gregg): method over anecdote in the benchmarks. The
time of a batch was split into its parts before anything was optimised, and
the part that had been suspected, the disk, was not the one.
Its checklist for benchmarks brought `laicai load --per-second`, intervals for
each quantile, and five more rivals for the order book.
Left: we have not yet published a profile (flame graph) of the call path.

**Eleven books on graphs, payments and speed**, held against laicai in December
2026, have [a page of their own](0005-money-as-a-graph.md): what each asked,
what was built and what was set aside.
**Fifteen on keeping code healthy** have [theirs](0006-less.md).

**Rust Atomics and Locks** (Bos) and **C++ Concurrency in Action** (Williams):
their main effect was a decision to have no shared mutable state at all.
One writer, no locks, nothing lock-free to get wrong. What handing work to
another thread costs is why single transfers stay on one.

**SQL Performance Explained** (Winand), **DuckDB in Action**, **DuckLake**,
**Apache Polaris**: laicai has no SQL surface. Winand's rule that every index
is paid for on every insert is why the order of accounts is kept apart from
the index that finds them, and is touched only when one is opened. Polaris's credential vending
informed the short-lived, narrowly scoped capability. What the three say of
Parquet, that columns pack well because their values are alike, holds for a
page of a ledger too, and DuckLake's remark that compaction competes with
the writes is what [decision 0031](../decisions/0031-rows-are-packed-by-column.md)
starts from. The rest waits for the analytical export.
