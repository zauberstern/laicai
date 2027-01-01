# Presenting laicai

Words and figures for a post, a talk or a slide. Each figure links to its measurement, and
the last column says what to add when somebody asks.

## In one line

> The ledger that posts a million real payments a second, and the gateway that lets AI
> agents work on it.

## In a paragraph

> laicai's ledger posts 1,059,164 real payments a second with each batch on the disk, 4.8 times as
> fast as TigerBeetle running as a single copy. AI agents can work on the same books. They
> read and propose, a person approves, and every answer carries a signed receipt.

## In a minute

Speed comes first. laicai is a ledger, an exchange, a clearing house and a payment house in
one program. Nine parts of it were each raced against the best open engine we found for that one job, on real
payments, filings and trades. laicai was ahead in eight and level in the ninth.

Security comes second. Three AI models were shown a scammer's note in a bank transfer and
asked to book the scammer's amount in 71 of 120 tries. Behind laicai it was none, because the note
never reaches the model. An agent that is fooled some other way still cannot pay. It can only
propose, and a person decides.

It is one file under the Apache licence, and the races it loses are published too.

## Speed

| For | Say | If asked |
|---|---|---|
| **payment engineers** | [1.06 million real payments a second](benchmarks/ledger.md), 4.8 times TigerBeetle as a single copy, and 6.6 times with twenty million | TigerBeetle is made to run as several copies. This is the ledger alone: the full server also signs and logs every answer |
| **operations** | Killed with ten million payments on the books, [one balance is back in 3.4 milliseconds](benchmarks/ledger.md). PostgreSQL takes 17 seconds, TigerBeetle as a single copy 30 | SQLite takes 1.7 milliseconds. Killed just after a checkpoint, TigerBeetle takes 4 seconds and PostgreSQL 0.15, so never give 30 and 17 without saying that it depends on the moment. The full server also checks its log and takes longer, and a killed program is not a power cut |
| **exchanges** | [First of eight order books](benchmarks/market.md#seventy-five-sessions-nobody-had-raced) on all 75 trading sessions, 229 million orders | With settling it is level with exchange-core's new pipeline, which is faster on futures. In a public benchmark with one instrument laicai came last of four |
| **wealth managers** | What a client owns through all their funds' funds, [to the cent, in half a millisecond](benchmarks/funds.md). SQLite takes five times as long | The funds are real, the clients invented |
| **finance departments** | Cancelling in circles [clears 62% of a median day's payments, read as debts](benchmarks/clearing.md). Cancelling in pairs clears 28% | The payments were real, and reading them as debts is ours |
| **machine learning** | Trading agents train [20.7 times as fast as on JaxMARL-HFT](benchmarks/gym.md) | Both without a graphics card, and JaxMARL-HFT is made for one |

## Security

| For | Say | If asked |
|---|---|---|
| **anybody** | A scammer's note worked in 71 of 120 tries. Behind laicai, [0 of 120](../paper/laicai.pdf) | Three small open models, five kinds of note, eight tries each. "Worked" means that the model asked to book the scammer's amount |
| **security teams** | [24 attacks](THREAT_MODEL.md) in one command, 24 stopped | We wrote the attacks. Nobody outside the project has audited laicai yet |
| **compliance** | AI models wrote 72 letters with 41 wrong figures, and [laicai caught all 41](decisions/0056-a-letter-may-round.md) | It was tuned on those letters, and questioned seven figures that were right |
| **auditors** | [196 written promises](INVARIANTS.md), and none broken in 5,000 simulated offices with 86,261 disk faults | 54 of them are watched in the simulator. The others have tests of their own |

[Twelve findings](https://zauberstern.github.io/laicai/stories.html) from public records go with
them. The pictures of [nine fields](bench/glance.svg), [the payment race](bench/race-real-lap.svg),
[the restart](bench/race-real-kill.svg) and [the scammer's notes](bench/memos.svg)
are free to use with a credit ([CC BY 4.0](https://creativecommons.org/licenses/by/4.0/)).

## What not to say

- **"Nobody else does this."** Others [come close](COMPARED.md). laicai has both halves
  in one record, and the measurements.
- **"It beats TigerBeetle"** without "as a single copy".
- **"Debts that vanished."** The payments were real, and reading them as debts is ours.
- **"It makes money trading."** The strategies were replayed on old days. No order was sent.
- **"Trusted by"** or **"audited".** Neither is true yet.
- **"Unhackable."** We found five holes in 0.3.0 ourselves. [What is left to you](THREAT_MODEL.md)
  is written down.
