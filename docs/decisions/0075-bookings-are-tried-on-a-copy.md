# 0075: Bookings are tried on a copy, and a copy is never promoted

Status: accepted (2026-12-31), and built.

An agent that wants to know what a sale would leave the client with had two ways:
work it out itself, which is what laicai exists to avoid, or propose the sale, which
reserves money and asks a person to look at a question.

AgileLog (Bhat et al., SOSP 2026, <https://arxiv.org/abs/2604.14590>) gives agents a
cheap fork of a shared log to try things on, and promotes the fork that turned out
well.

## Decision

`what_if` copies one client's accounts and books up to sixteen events there, by the
gate that every proposal goes through. It answers with the cash, the holdings, the
net asset value and the guidelines, now and then. The type that holds the copy gives
away no command, so nothing tried can reach the book.

Three things differ from the paper:

- **No promotion.** A person approves bookings one at a time, with what the gate and
  the documents say about each. A fork taken over whole would go round that.
- **The copy leaves out what waits for approval.** A waiting booking can hold an
  amount read off a sealed document. Whoever can try as often as they like would find
  that amount by halving. So a trial can pass where the real proposal is refused, and
  `others_wait` says when that may be.
- **The figures are no facts.** `verify_claims` rejects a letter that quotes
  them as what the client has.

## What it costs

The copy is of the client's own accounts, not of the book, so other clients cost
nothing. The time is in [the server's figures](../benchmarks/server.md).

## What would change our minds

A deployment where agents may post small bookings themselves. Promoting a copy
would then save asking twice.
