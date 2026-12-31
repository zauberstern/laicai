# What laicai promises

181 promises, each with a number and the tests that would fail if it stopped
being true. If you find a way to break one that no test catches, that is the
most valuable report this project can receive (see
[`SECURITY.md`](../SECURITY.md) if it is exploitable).

| | About | Numbered | How many |
|---|---|---|---:|
| [The books](invariants/books.md) | Money, bookings, what is on the disk, and coming back from it. | M, B, D, X | 39 |
| [Agents and people](invariants/agents.md) | Who may ask, who may decide, what is kept from whom, and other vendors' servers. | P, I, V | 37 |
| [Evidence](invariants/evidence.md) | Receipts, the signed log, claims, and rechecking a figure without us. | E, R | 23 |
| [What a client has](invariants/holdings.md) | Banks' files, prices, valuations, funds inside funds. | F, W, A, L | 34 |
| [Markets and trading](invariants/markets.md) | The order book, the gym, a slow market, a strategy's account. | K, T, Q, S | 30 |
| [Clearing and payments](invariants/clearing.md) | Debts around loops, and a payment house. | C, H | 20 |

A star means that the simulator checks the promise in every run, mostly after
every tick and the dearest checks every few. A test
([`documents.rs`](../crates/laicai/tests/documents.rs)) holds these pages to
the code: every test they name exists.
