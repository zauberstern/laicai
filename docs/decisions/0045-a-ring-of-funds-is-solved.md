# 0045: A ring of funds is solved

Status: accepted (2026-12-25), and built.

Funds hold funds, and some of those hold them back. Looking through such
funds by walking down never ends, and laicai refused every graph that had
a ring in it: one filing out of twelve thousand, and nobody had an
exposure. But the question has an answer. If fund A holds half of B, and
B a fifth of A, then a euro in A passes through B, a tenth of it comes
back, a hundredth after that, and what stays outside adds up. Input and
output tables have been solved this way since Leontief, and cross-held
companies since Brioschi and others; what is decided here is how laicai
does it without giving up an exact answer.

## What was decided

1. **A ring is one step.** The strongly connected components of the graph
   are found (Tarjan), each is worked out together, and the rest goes a
   level at a time as before. A graph without rings never looks for one.

2. **Its lines are the exact solution, rounded once.** For the funds of a
   ring, `x = Wx + b`: `W` is what they hold of each other and `b` what
   they hold outside, from lines already finished. The solution is a
   fraction with a denominator of up to thirty bits for each fund. It is
   rounded to whole parts per billion by the largest remainder, ties to
   the lower issuer, which is how every other fund is rounded, and so
   it adds to one billion.

3. **From below first, and to the end only where that leaves a doubt.**
   Kleene's elimination needs no subtraction that matters, so in fixed
   point, rounded down, every line comes out at or a little under the
   true one, and what all of them together lack of one bounds the error
   of each. That settles nearly every line. Where the last part to be
   handed out could go to either of two issuers, the two are worked out
   modulo enough 62-bit primes to tell any two such fractions apart, and
   compared by their digits in mixed radix. There is no floating point
   anywhere and no iteration that stops when it looks finished.

4. **Only a ring that holds nothing else is refused.** Funds that hold
   nothing but each other have no bottom: every distribution over issuers
   solves their equations, and picking one would be making it up. All of
   them are named, and none that merely holds one.

5. **The answer says so.** A line that went round a ring cannot be
   checked by adding up filings. `exposure`, `breakdown`, `check_trade`
   and `overview` name the funds, ring by ring, under
   `funds_holding_each_other`. An answer without rings has no such field.

6. **A corrected filing touches what depends on it.** `Graph::amend`
   works out again the funds that changed and those that hold them, at
   any remove, finds rings among only those, and leaves a graph equal to
   the one built from nothing. If the correction is refused the graph is
   as it was.

7. **Filings come into the folder prices come into,** as lines of date,
   fund, ISIN and weight. A later day replaces an earlier one, whichever
   file comes first, and a second file for a day corrects the first. A
   file is taken whole or not at all. What it says is written into the
   signed log, with the lines for securities the office does not have,
   which count once it has them. So a restart and `reproduce` have it. A file refused for
   closing a ring is logged as refused and not tried again: at the next
   start it might pass, and undo what corrected it. At a restart the
   latest filing of each fund stands, all of them at once; if someone
   has changed the office file so that they cannot, the server does not
   start and says which funds, since any choice between the two would be
   an exposure nobody filed.

## What it was held against

The rules were written down before the code, and 27 of the 28 quarters
were opened after it was reviewed. A second program that shares no code,
in Python with fractions, worked out all 199,120,186 lines of the public
fund filings from 2019 Q4 to 2026 Q3, and six graphs with rings of up to
three hundred funds planted among real ones. No line differs. The times,
and where laicai loses, are in [Benchmarks](../benchmarks/funds.md#funds-that-hold-each-other).

SciPy came within a third of the first version that worked, so the whole
flattening was gone over: weights in half the memory, totals read back
through a bitmap and not a sort, funds that hold no fund copied and not
added up, and the constituents looked up on every core. Graphs without
rings gain the same.

## What it does not do

- **A large ring takes time, and the server waits for it.** The work
  grows with the cube of the ring: on one core 8 ms for a hundred funds that all hold
  each other, under two seconds for eight hundred. Where lines tie
  exactly though the issuers are held differently, as when every fund
  holds every other in the same share, it grows with the fourth power:
  0.15 s for a hundred, 15 s and 300 MB for three hundred, and the memory
  grows with the cube. No size is refused, so an office with thousands
  of funds that hold each other alike would run out.
  The longest ring in seven years of filings has four funds.
- **Each fund is rounded before the funds that hold it see it,** as
  before, so a line at the end of a chain can be a part per billion or
  so from the one with no rounding on the way. That is the price of
  every fund adding to exactly one billion.
- **What a fund holds has one state, the latest.** `nav` can be asked for
  a past day and `exposure` cannot; the day of a filing decides which
  one stands and nothing else.
- **Who sent a filing is not checked,** as with prices and the banks'
  files, and a filing dated years ahead by a slip stands until one for
  that day or a later one replaces it.
- **The same file twice is one file.** To go back to an earlier filing of
  the same day after correcting it, give it a line for something it holds
  none of, with a weight of 0: the log remembers what it has taken.
- **Short positions and leverage are not looked through.** A weight is
  from nothing to all of the fund, and a fund's weights come to no more
  than all of it.
