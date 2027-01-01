# 0053: A strategy's account is kept in the book, where it can die

Status: accepted (2026-12-29), and built.

Testing 25 strategies needed a backtest. The first one multiplied weights by
returns, as most do, and reported 28,562% a year for a strategy that had
lost more than everything on 8 September 2025. Below nothing, a rebalance to
"short" buys, and the arithmetic goes on.

## What was decided

1. **The account is a ledger account that cannot go below nothing.**
   `laicai replay` books each day's gain, loss, funding and fee.
2. **The margin is a reservation.** Money held against positions is there
   and cannot be spent. When the book refuses it, the account is closed.
   There is no second rule for ruin that could disagree with the first.
3. **Strategies stay outside.** A tape says what was wanted at each close.
   laicai does not know why, so a rule in any language can be replayed.
4. **It says whether the account lived,** on the last line, and counts luck
   in weeks. It gives no advice and sends no order.

## What it costs

Contracts settle in cash every day and nothing else is modelled: no
borrowing of shares, no order book, no fills in parts. Selling at ruin is at
the day's close, or with `--worst` at its worst moment, and a real
liquidation can be worse than the first and is seldom as bad as the second.

## What would change it

A strategy whose fills matter more than its margin belongs in `laicai gym`
or `laicai lag`, which play real orders.
