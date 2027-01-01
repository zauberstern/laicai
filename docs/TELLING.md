# Telling somebody about laicai

For whoever writes the post, gives the talk, makes the slide or just wants to
explain it over dinner. Take the words as they are. Every number has its
measurement one click away, so nobody can embarrass you.

## In one line

> **Hire the AI. Keep the keys.**

## In one breath

> laicai lets AI agents work on the books without letting them near the money.
> They look and suggest, a person says yes, and every answer has a signed receipt.
> Underneath is a ledger that posts real payments 4.8 times as fast as a single TigerBeetle.

## In a minute

AI agents are brilliant assistants who believe everything they read. So we hid a scam in
the note of a bank transfer and showed it to three small AI models. They fell for it 71 times
in 120. Warned beforehand, 66. Behind laicai, none, because the note never reaches the
model. And if an agent is fooled some other way, it
still cannot pay. It can only ask a person.

Then look under the lock. The same small program is a ledger, an exchange, a clearing
house and a payment house. We raced it in nine fields against the best open
specialist we could find in each. It was ahead in eight and level in the ninth. It is free,
it is one file, and the races it loses are on the front page too.

## Pick your number

| For… | Say | And be ready for |
|---|---|---|
| **anybody** | The AI fell for the scam 71 times in 120. Behind laicai, [0 of 120](../paper/laicai.pdf) | Three small open models, five kinds of note, eight tries each. "Fell for it" means that it asked to book the scammer's amount |
| **people who build payments** | [1.1 million real payments a second](benchmarks/ledger.md), 4.8 times TigerBeetle, and 6.6 times with twenty million | TigerBeetle ran as a single copy. It is made to run as a team. And this is the ledger alone: the full server also signs and logs every answer |
| **people who have been paged at night** | Killed with ten million payments on the books, [one balance back in 3.4 milliseconds](benchmarks/ledger.md). PostgreSQL 17 seconds, a single TigerBeetle 30 | SQLite takes 1.7 milliseconds. TigerBeetle took 4 seconds another time. The full server needs about a third of a second, and a killed program is not a power cut |
| **exchanges** | [First of eight order books](benchmarks/market.md#seventy-five-sessions-nobody-had-raced) on all 75 trading sessions, 229 million orders | With settling it is a draw with exchange-core's new engine, which wins on futures. In a public contest with one instrument we came last of four |
| **wealth managers** | What a client owns through all their funds' funds, [to the cent, in half a millisecond](benchmarks/funds.md). SQLite takes five times as long | The funds are real, the clients invented |
| **finance departments** | Going round in circles [cancels 62% of a day's debts](benchmarks/clearing.md). Going pair by pair, 28% | Real payments, read as if they were debts |
| **banks** | The debts between the banks of 211 countries: once the circles are gone, [202 payments settle the 2,359 that are left](benchmarks/clearing.md#what-is-left-after-a-clearing) | Totals between countries, so a thought experiment |
| **AI people** | AIs wrote 72 letters with 41 wrong numbers. [laicai caught all 41](decisions/0056-a-letter-may-round.md) | It was tuned on those letters, and complained about 7 that were right |
| **AI trainers** | Trading agents train [20.7 times as fast as on JaxMARL-HFT](benchmarks/gym.md) | Both without a graphics card, and JaxMARL-HFT is made for one |
| **auditors** | [195 written promises](INVARIANTS.md), and none broken in 5,000 invented offices with 85,964 disk disasters, on version 0.2.0 | Fifty of them were watched in the simulator, the others have tests of their own |

Need a story and not a number? [There are twelve](https://zauberstern.github.io/laicai/stories.html).
Need a picture? [The race in nine fields](bench/glance.svg), [the coins going round](bench/race-real-lap.svg),
[the restart after a crash](bench/race-real-kill.svg) and [the scammer's notes](bench/memos.svg)
are free to use with a credit ([CC BY 4.0](https://creativecommons.org/licenses/by/4.0/)).
The best demonstration is [the front page](https://zauberstern.github.io/laicai/): let people try
to rob it.

## Please don't say

- **"Nobody else does this."** Others [come close](COMPARED.md). What laicai has is both halves
  in one record, and the measurements.
- **"It beats TigerBeetle"** without "as a single copy".
- **"Debts that vanished."** The payments were real, the debts were our way of reading them.
- **"It makes money trading."** The strategies were replayed on old days. No order was ever sent.
- **"Trusted by…"** or **"audited".** Not yet, on both counts. It is young, and we say so.
- **"Unhackable."** We found five holes in 0.3.0 ourselves. [What is left to you](THREAT_MODEL.md)
  is written down.
