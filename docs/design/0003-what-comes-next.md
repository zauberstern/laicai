# 0003 · What is built next, and in what order

*Status: a plan. Each stage is struck off here by the change that builds it.*

laicai answers questions about a book and books six kinds of event. An
office that tried to run on it would stop on its first morning: it could
not record a purchase, could not take in what its banks sent overnight
without a restart, and would get back half a megabyte when it asked what
a large client holds. This is the order in which that is put right, and
what each stage has to show before the next one starts.

The order is by what an office meets first, and by what the later stages
need from the earlier ones.

| | Stage | It is done when |
|---|---|---|
| 1 | **Purchases and sales** | A purchase goes from an agent's proposal to a person's approval, changes units, cost and cash together, and is the same after a restart. *Built: [0034](../decisions/0034-a-trade-is-a-booking-and-opens-what-it-needs.md).* |
| 2 | **Short answers** from `nav` and `custody` | A client with 2,000 holdings gets an answer under 10 KB by default, and can page through the rest. `exposure` already has `top`. *Built: invariant A9.* |
| 3 | **The bank's own files, without a restart** | A day's files from two made-up banks (MT535 holdings, MT536 movements, MT940 cash) load into a running server; loading them twice changes nothing; each difference from the book comes back as a proposal that says why. *Built: invariants F1 to F5; the proposal is the agent's to make from the file's movements, see below.* |
| 4 | **Capital-call notices, and a list of known bank details** | The reader takes a call notice as it takes a dividend notice, and a notice whose bank details differ from the ones on file waits for a second person. *Built: [0036](../decisions/0036-a-strange-account-takes-two-people.md), invariant P6a.* |
| 5 | **Dated prices and a daily value** | The office keeps a price for each day it was given one, and `performance` is worked out from laicai's own daily values and no longer from a series it is handed. *Built: [0037](../decisions/0037-a-day-is-valued-and-not-handed-in.md), invariants W1 to W6.* |
| 6 | **One plan for prices, values and performance** | A corrected old price redoes the days and clients it touches and nothing else, and the planner that chooses between redoing and patching does so for the chain as a whole. *Built: [0041](../decisions/0041-what-is-kept-is-a-copy.md), invariant W7.* |
| 7 | **A second and third machine that must agree** | A booking is acknowledged once two of three machines have it; what counts as agreement is one function, so that FlexiRaft's quorums are a setting. *Built: [0039](../decisions/0039-kept-means-on-enough-machines.md), invariants D12 and D13.* |
| 8 | **Records as tables** | A DuckDB extension reads the journal and history files where they lie. *Built: [0040](../decisions/0040-records-as-tables.md), invariant D14.* |

## Why this order

**Trades first**, because everything after assumes holdings that change.
The reconciliation of stage 3 can only propose what stage 1 can book.

**Short answers second**, because it is small and every later stage is
tried against a large office, where the long answers are in the way.

**Bank files before notices**, because the file reader of stage 3 is
where a line from outside first enters a running server, and stage 4
uses the same door for a different kind of paper.

**Prices before the planner.** The planner of stage 6 is Enzyme's joint
planning: it has something to plan only when a price feeds a value and a
value feeds a return. Today's planner chooses for one view, and measured
on 223 cases it was within a tenth of the best choice in 174; batching
changes across views and a cost model fed by its own history come with
the chain, since a single view gains about 2.5% from them.

**Machines and tables last.** They change how laicai is run and not what
it can say, and they share ground with the exchange work, which has its
own plan for them.

## What each stage leaves out

1. Trades in a currency other than the security's, a check of the price
   against the market (stage 5 has the prices and not yet the check), lots other than average cost,
   and trade lines in the office file (a trade reaches the book as a proposal, from a bank's file since stage 3 or typed). Coupons,
   interest, currency exchange and transfers between banks follow as
   kinds of their own.
3. camt.053 (since built, see [0004](0004-moving-money.md)), OpenWealth and Interactive Brokers Flex, each a reader of
   its own once the first three have shown the shape. laicai does not
   turn a difference into a proposal by itself: `reconcile` names the
   difference, the file of movements explains it, and an agent proposes
   each movement through a plan. A movement that is neither a purchase
   nor a sale against payment (a transfer between banks, a corporate
   action, a reversal) is counted and left to a person until its kind
   exists. A file with several messages, several accounts or several
   pages, and a holding counted by face amount, are refused whole. Who
   sent a file is not checked. Cash movements of an MT940 are not
   read, only its closing balance. Files are not kept across a restart
   unless they are still in the inbox, where they are read again.
4. Bank details that are not IBANs, a check on distributions, and a
   way to change the accounts on file other than editing the office
   file.
5. Exchange rates with a day, prices finer than a cent, a check of one
   price against another, against the calendar or of a trade against
   the day's price, a way to take a price back, and
   values from before the office file's first day. A day's value is
   worked out each time it is asked for; keeping it, and redoing only
   what a correction touches, is stage 6.
6. `nav` with `on`, which is one day and still worked out when asked;
   the exposure view, which plans for itself as before; keeping
   anything across a restart; and costs that know one currency from
   another.
7. Changing the members of the group while it runs, taking over
   without a person, checking a replica's copies as they grow, and
   a line between the machines that is encrypted or knows who is at
   its other end.

## How it is built

One stage, one pull request, in this order. Each follows
`finishing-a-change`: used through the binary on a file, restarted, and
only then called done. A stage that changes what laicai promises changes
`docs/INVARIANTS.md` in the same pull request and teaches the simulator
the new rule.
