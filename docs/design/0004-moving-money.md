# 0004 · Moving money, held against the books on it

*Status: a critique and a design, and all ten parts of it are built. The
rules it rests on are in decisions
[0054](../decisions/0054-a-payment-waits-or-is-final.md) and
[0055](../decisions/0055-an-order-is-signed-as-text.md).*

laicai could keep books, match orders and cancel debts. It could not run a
payment day. This page holds what there was against three books about how
money is moved, says what was missing, and designs the ten changes that
were worth most.

## What was read

- Masashi Nakajima, *Payment System Technologies and Functions* (2011):
  settlement risk, netting, the hybrid systems, and how CHIPS, TARGET2 and
  CLS work. Read nearly whole.
- Robert Townsend, *Distributed Ledgers* (2020): the chapters on escrow,
  Project Jasper and what a ledger can take over from the parties to a
  contract.
- Hellwig, Karlic and Huchzermeier, *Build Your Own Blockchain* (second
  edition): read in parts, for Merkle trees, payment channels, stablecoins
  and what goes wrong in contracts.

Beside them, Bech and Soramäki on [resolving gridlock](https://publications.bof.fi/handle/10024/47308)
(2001), and what banks are told about the [end of
MT940](https://prowidesoftware.com/solutions/iso20022-migration).

## The critique

**What stood up.** A two-phase transfer is a reservation, and a posted one is
final. Linked chains are whole or not at all. A clearing of debts is proved to
be the most. The log's hashes are BLAKE3 with a purpose bound into each, so
the length extension that the chain book warns of does not arise.

**What did not.** Each line is a thing the books treat as basic.

| The books ask | laicai had |
|---|---|
| Can a payment settle finally, one at a time, with money that is there? | Only as an office's booking, which a person approves |
| What happens to one that cannot? | It was refused. There was no queue |
| Two banks each wait for the other. Who unties it? | Nobody. Netting cancelled debts, but a payment was not a debt |
| Are both legs of a trade sure to happen? | In the market, yes. For two parties who had agreed elsewhere, no |
| What is urgent? What may wait until ten? | No priority, no time |
| How much of my money may go to one other bank? | No limit, and nothing kept back |
| How does the day end? | It did not |
| A member fails at noon. Now what? | A clearing of everybody, which mixes the failed party's debts into loops through others |
| You say you hold our money. All of it? | A receipt for each answer, and no way to see that no account was left out |
| How much money does the day take? | Not known |
| Can it read what the bank will send? | MT940, which banks are moving away from |

## The ten

1. **A payment settles at once and for good, or waits in the ledger.** The
   money came in first and nobody is lent any, so there is nothing to
   unwind. One that waits is an open reservation with all its terms in it.
   There is no queue beside the book.
2. **What is stuck is let go together, and it is the most.** After every
   event the house looks for the largest set of waiting payments that can
   settle in one instant with the money there is, each payer's in their
   order. A checker that shares no search with the solver proves it.
3. **Two legs or neither,** money against money or money against units, each
   given by its own payer. They find each other by their exact terms.
4. **Priority, order, and time.** Ten priorities. Nobody overtakes within
   one. A payment may have a time before which it does not go and one after
   which it is let go. The payer can take it back or change its priority.
5. **Limits, and money kept back.** So much more to one other, or to all of
   them, than comes back today. So much of the balance only for what is
   urgent.
6. **A day that closes.** The house says who has to bring what for
   everything to settle. What still waits at the close is let go, and
   nothing that settled is undone.
7. **Closing out a party that fails.** `pay` suspends it. `net --close-out`
   sets off only what it and each other owe each other.
8. **A total everybody can check.** The house signs what it holds. Every
   party gets a proof that its own balance is in it.
9. **camt.053,** read as strictly as MT940.
10. **The day's figures, and a plan.** What settled and when, how long it
    waited, how much money it took, and what the same day would take with
    less or with more.

## Why the most is one answer

Say each payer's waiting payments stand in a line, and a set settles some
first part of every line. If two such sets can each settle, so can the one
that goes as far down each line as either of them does: a payer pays no more than it did in one of the two, and is paid at least as much. So there is one
set that goes at least as far down every line as any other. It is found by
starting with everything and, as long as somebody is short, taking out the
last payment in that party's line. Each is taken out only when it could not
have settled with all that was left, so the order in which they went *is*
the proof. Limits, money kept back and the legs of a trade keep this true.
It takes time in proportion to the payments.

That is why some things people ask for are not here. A rule that lets a
small payment pass a large one makes two sets fight over the same money, and
then there is no largest set, only an opinion. CHIPS's ceiling on how much
a bank may *receive* does the same.

## Set aside

| | Why not |
|---|---|
| Passing over a large payment that is stuck | There is then no one best answer. The payer can change the priority instead, and it is their decision |
| A ceiling on a balance, as in CHIPS | The same |
| Short positions and haircuts, as in CLS | The house would be owed money. It holds only what was brought |
| Splitting large payments | The payee is owed one sum and would get two |
| Hash locks across two houses | Two books, two operators and a time limit that one of them can miss. A chain in one book has none of that |
| Members of members | A second house does it, as a party of the first |
| Signatures that a quantum computer cannot forge | The log's formats can take a second signature. Nothing here is secret for long enough to need it now |
| pain.001 and pacs.008 in | Orders are JSON lines. A reader of its own can write them |
| Splitting balances in the signed total | Hides one more thing (see below) and makes every proof longer |
| Tools for agents | An agent that moves money for good, with nobody approving, is what laicai is against |

## What it does not do

- A house file without keys has unsigned orders. Whoever can write to that
  house's input can pay from any account in it, as with `laicai market`. With
  a key for the house and for every party, it does only what is
  [signed](../running/clearing.md#signed-orders).
- A signature says that a party's key gave the order. Who holds that key, and
  what happens when it is stolen, is not something a house can see.
- Whether a payment is final in law, and whether a close-out stands against
  a liquidator, depends on the contract and the country.
- A proof that a balance is in the total shows the other sums on its way up,
  and the first of them can be what one other party has. It does not say whose.
- It shows that a balance is counted. It does not show that the money is there.

## What it came to

On twenty days of real payments, [with the method
here](../benchmarks/clearing.md#a-payment-day): in a house of 400 parties the day
settles whole with 73% of the money it takes when nobody waits. With that
money and every payment made one by one, 32% of the value would never have
settled.
