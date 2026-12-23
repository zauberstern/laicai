# Rechecking a net asset value

A [receipt](receipts.md) proves that a figure was given. This is about
whether the figure was right.

```sh
laicai recheck examples/recheck/pack.json --trust examples/recheck/trust.json
```

```text
confirmed: Familie Sommerfeld on 2025-01-02 is worth 447229.96 EUR
  cash                                       133300.00 EUR
  DE000ALP0012           900.000000           40950.00 EUR
  …
if these signed the truth:
  prices     Kursblatt Nord
  rates      Kursblatt Nord
  register   Familie Sommerfeld
  statement  Bankhaus Falkenried
  …
```

The last part is the point. The auditor no longer has to believe the
office, its software or laicai's log. They have to believe the parties
listed, each about the one thing it knows.

## What is in a pack

A claim, `{"client", "as_of", "currency", "nav"}`, with `cash` and
`positions` if those should be checked too. Any system can have made it.
Then the documents:

| `kind` | Signed by | Says |
|---|---|---|
| `register` | the client | every account they have, as `keeper` and `account` |
| `statement` | that bank | the `cash` and `positions` in one account |
| `prices` | a price source | the price of each ISIN |
| `rates` | a price source | exchange rates into the reporting currency |

All are for the claim's day. Amounts are strings, and a member the format
does not have is refused, because its signer said something the auditor
would never be told. So is a text that two JSON readers could take two
ways, such as an object with one name twice. A price has no more decimal
places than its currency, so one quoted to four places does not fit yet.

Each document travels as `{"document", "key", "signature"}`. The bytes
signed are the line `laicai-signed-v1`, a newline, and the document as
[canonical JSON](https://www.rfc-editor.org/rfc/rfc8785), with Ed25519.
`laicai sign` does it with the key in `LAICAI_SIGNER_SEED`; so does any
other Ed25519 tool. `laicai pack --claim <file> <signed>...` puts the
pieces together.

## Whose word counts

The auditor writes the trust file: a key, a name, and what it `signs`. The
keys should come from their owners, not from whoever sent the pack. A
bank's key signs statements under that bank's name and nothing else; it
cannot set prices or speak for another bank.

## The sum

1. Units of a holding are added over all accounts, multiplied by the
   price, and rounded half to even to the price currency's minor unit.
2. That is converted to the reporting currency and rounded the same way.
3. Each account's cash in each currency is converted and rounded by itself.
4. Everything is added. A missing price or rate is a refusal.

Another system may round differently and be a cent or two away. The
command then names each figure that differs, and a person decides.

## What it cannot show

- **That the signers told the truth.** A wrong balance, properly signed,
  is confirmed.
- **An account the client left off their own list.** Nobody else in the
  pack knows about it.
- **What else the maker of the pack could have put in it.** If a bank
  signed two versions of a statement, or the client two registers for one
  day, the maker chose. If the trust file accepts two price sources and
  they disagree, the maker chose between those too. The verdict names the
  source, so accept one for each thing, or ask for the other's figures.
- **Holdings nobody prices.** Private funds and buildings are not part of
  the claim here, as they are not part of `nav`. Nor are short positions
  or accrued interest.
- **Anything, without signatures.** We have not found a custodian that
  publishes statements signed in this form. An administrator can sign
  what they read off a bank's statement, under a key the auditor lists by
  the bank's name. That proves who copied the figures, and the trust file
  is where the auditor accepts it.

The pack holds every position the client has. Send it as you would send
the statements themselves.

The checker exists twice, in `crates/laicai-proof` and in
[`site/recheck.js`](../../site/recheck.js), written in different languages
with separate arithmetic. The tests change, drop and repeat every field of
the example and require the same verdict from both.
