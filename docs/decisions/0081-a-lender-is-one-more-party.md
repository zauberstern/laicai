# 0081: A lender is one more party in the circle

Status: accepted (2026-12-31). Builds on
[0047](0047-a-clearing-carries-its-proof.md).

A little cash from outside can cancel far more debt than its own sum, if it goes to
the right people. Whom?

## Decision

**The lender owes everybody and holds the sum.** Then "whom to lend to" is the
question that a clearing answers already, with the same search, the same proof that
nothing better can be done, and the same checker.

**What a party's first cent would do is read off that proof.** It is the longest
way along which debts are still open, so every party's figure comes from one pass and
needs no clearing of its own.

**Asking moves nothing.** `--cash-helps` books no payment and proposes none. Whoever then
brings the money says so with `--cash`, and a person approves it as ever.

## What was not taken

The protocol the idea comes from, which lends on a blockchain, and its price for the
risk. laicai does not know whether a lender gets their money back.
