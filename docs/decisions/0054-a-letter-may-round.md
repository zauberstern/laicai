# 0054: A letter may round, and a name is not a figure

Status: accepted (2026-12-27), and built.

The paper let three small models write 72 letters and checked every figure.
The checker marked 314 of them. By hand, 41 were wrong and 2 were sums the
model had made itself. The other 271 were right, or were not figures at all.
A checker that is wrong six times out of seven is one people learn to click
past.

Where the 271 came from:

| | marks |
|---|---:|
| digits in a name (`Fund 500`, `Emittent 01542`) | 185 |
| a round amount written out (`EUR 985,000` for 985,353.34) | 55 |
| a figure the gateway had shown and not noted down | 9 |
| the rest: spaced thousands, `per cent`, shares rounded twice, "more than" | 22 |

## What was decided

1. **A written-out amount of 10,000 or more is as precise as its zeros
   say.** `985,000 EUR` is backed by whatever rounds to it. Two digits are
   always meant, so `800,000 EUR` is precise to ten thousand. This holds for
   money only.
2. **A name the session was given is not a figure**, where the whole name
   stands. The gateway notes the names in its own answers. `500` alone is
   still checked. A number with a zero in front, as in `Issuer 01542`, may
   stand by itself if a name has it so, since a letter in German writes
   `Emittent 01542`. Any other, `070` for 7, is checked.
3. **Whatever an answer shows is noted down.** `exposure` left out the share
   without an issuer, the share of each breach and the limit; `check_trade`
   left out the limit. A test now walks through the answers and quotes
   every figure back, so that the next one left out fails.
4. **A share may be rounded from the share that was shown.** 10.447 % is
   served as 10.45, and a person makes 10.5 of that.
5. **Only a letter gets this.** `calculate` still wants a figure as it was
   served, and a document read by the gateway is never helped to a figure.
   There, thousands set apart by a gap of any kind are refused: `1 330,00 EUR`
   used to be read as 330.00.

## What it costs

The same 72 letters, checked again, give 50 marks: the 41 wrong figures,
the 2 sums, and 7 that are right. The rules were written with these letters
in view, so other letters will do less well.

Two numbers side by side are still two where that is the honest reading, so
`1 330,00 EUR` passes in a letter when a count of 1 and 330.00 EUR were
served, as it did before.

A wrong round amount now has the chance that `0.98 million` always had.
With one digit of a true amount changed and written out in full, some served
figure happened to back it this often, for ten clients:

| digits meant | before | after |
|---:|---:|---:|
| 2 | up to 0.6 % | 30.0 % |
| 3 | up to 0.6 % | 8.6 % |
| 4 | up to 0.6 % | 1.9 % |
| 5 | up to 0.6 % | 1.1 % |
| 6 | up to 0.6 % | 2.0 % |

The short form had 29.6 %, 6.2 % and 0.5 % for two, three and four digits
before this change and has the same now. The last two rows are what is left
when the changed digit became a zero and so made the amount a rounder one. Asking for three digits would lower
the first row and mark `EUR 980,000` again while `EUR 0.98 million` passes,
which nobody could explain to a client. A letter that has to be exact should
give the cents.
