# 0054: An order is signed as text, with a number that only rises

Status: accepted (2026-12-29), and built.

Whoever could write to the input of `laicai pay` could pay from any account
in the house. A key for each payment kept an order from being done twice, but
nothing said who had given it.

## What was considered

| Idea | For | Against | |
|---|---|---|---|
| Leave it to whatever stands in front | Nothing to build | The file between the two is the weak place, and nobody can check afterwards who said what | No |
| A signature over the order's fields | No text to keep | Both sides have to write the same fields in the same way, and every new field is a chance to differ | No |
| One signature over a file | Few signatures | Orders of many parties are mixed in one file | No |
| A capability, as agents get one | It is there already | It says who may ask, not what they asked for | No |
| **A signature over the order's exact text** | Nothing to normalise; the text is the evidence | A line is longer, and the text is JSON within JSON | **Yes** |

## What was decided

1. **All sign or nobody does.** A house file has a key for the house and for
   every party, or none at all. With one missing, that party's orders would
   be the ones to forge.
2. **What is signed is the text**, and with it the house's cell, its key and
   the day it opened, who signs, and the signer's number. A line cannot be
   moved to another house, another signer or another number, and not to a
   house that begins anew on another day.
3. **Each signs what is theirs.** A party: its payments, what it takes out,
   its limits and what it keeps. The house: the time, money that came in, who
   is suspended, and the end of the day. A party's word is not proof that
   money came in for it.
4. **Numbers only rise.** They may leave gaps, so nobody needs to know what
   became of the last order to give the next, and the time in milliseconds
   will do. No gap is wider than ten million million: with no limit, one slip
   or one stolen key could use up all the numbers, and a new key would not
   bring them back. The highest that was heard is in the journal, written in
   one piece with the mark that the order began.
5. **An order that broke off may be done once more**, if it is the very same
   and nothing came since. Otherwise a crash between hearing and doing would
   lose it.
6. **A bad signature is an answer, not a stop.** One party's broken line must
   not hold up everybody else's day. It leaves nothing in the journal. A line
   that is no signed order at all does stop the run: then it is the wrong
   file.
7. **Every order in such a house does its work once**, whether it has a key
   or not. So the house never has to ask whether a file should be done again.
   It looks at every line each time and not only at those behind the last mark,
   because one that was refused for its signature may be good since. That
   costs checking the signatures again.

## What it does not do

- Whoever runs the house can still keep an order back, or do one party's
  before another's. A payment's `till` limits how long it can be kept.
- A number that was passed over is lost. An order kept back until the same
  signer's next one was done cannot be done any more; it has to be signed
  again.
- The journal has 96 bits of each order's digest and not its text or its
  signature. Keep the files: with them anybody who has the house file of that
  day can run it again and compare the balances.
- Two journals of one house, opened on the same day, each do an order once. A
  house that begins anew needs a new day, cell or key.
- Keys are in the house file, so whoever can change that file can change
  them. There is no list of old keys; a new key takes effect at the next
  start.

## What would change this

A party that wants an answer signed by the house. Then the answers would go
into the log that everything else is in, and the house could stand behind
`serve`.
