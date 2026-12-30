# Several banks

A family rarely banks in one place. There is the house bank, the bank an
uncle insisted on, and the one in Zürich that nobody quite remembers
opening. Each sends a statement in its own layout on its own day, and
the question the family asks, *what are we worth?*, is addressed to none
of them.

Most systems answer by adding the statements up. laicai does it the
other way round: the book is the truth, and each bank is a place where
part of it is kept.

## Where a thing is kept is part of its account

An account's number says whose it is, which ledger it is in, what it
holds, and at which custodian. Three hundred shares at one bank and
seven hundred at another are two accounts and one holding. The holding
is valued once, at one price. What each bank keeps of it is shared out
by the largest-remainder method, the same one that splits a dividend, so
that the banks add up to the cent, to what the client's cash and listed
holdings are worth, however awkward the split.

That is a promise with a test, and a property test at that:
a holding cut among banks any way at all loses no cent
([A6](../invariants/holdings.md)).

A booking names its bank too. A dividend paid in Hamburg lands in
Hamburg's cash, and a capital call paid from Zürich leaves Zürich's.

## A statement is a claim to be checked

`reconcile` takes what a bank says it holds and sets it against the
book, line by line. It can find three different things, and it does not
blur them:

- a **position** where the units differ,
- **cash** where the balance differs,
- an **unknown instrument**, something on the statement the book has
  never heard of.

A statement that matches comes back with no breaks. The simulator hands
the book its own figures a few thousand times and expects silence, then
removes one position and expects exactly one break.

laicai does not fetch the statement. Getting a custodian's export into
the shape `reconcile` reads is the part that is different at every bank,
and it is yours to write.

## Try it

[`examples/three-banks.json`](../../examples/three-banks.json) is a
family with three custodians, one of them in dollars, and a holding
split across two.

```sh
laicai check-office examples/three-banks.json
```
