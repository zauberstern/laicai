# 0041: What is kept of a client's days is a copy, brought forward by what a change touches

Status: accepted (2026-12-24), and built.

Since [0037](0037-a-day-is-valued-and-not-handed-in.md) a day's value is
worked out from the book and that day's prices, and a return is linked
from those values. It was worked out each time somebody asked: every
holding, on every day, from the first movement in the book. An office
with two thousand holdings and a year of daily prices pays for half a
million valuations to hear the same figure twice. This is what was
decided to stop that, and it replaces point 3 of 0037, which said that
nothing is kept.

## What was decided

1. **The days and the return are kept, and what is kept decides
   nothing.** For each client anyone has asked about, laicai keeps the
   value of each day and the return linked up to it. The book and the
   prices remain what is true. What is kept is a copy of what they give,
   and a copy that could differ from them would be a second opinion
   with a receipt. So the promise is one sentence, W7: what is kept is
   what working it out afresh gives, to the last digit. The simulator
   holds the one against the other all through every run.

2. **A change is known by where it shows, not by who reported it.** A
   price that is set or replaced is written to a list inside the table
   of prices, which nothing can change without going past it. A booking
   shows in the settled totals of the client's accounts, which only
   grow. Nothing has to remember to say that it changed something, so
   nothing can forget.

3. **A change touches what it can reach and nothing else.** A price
   for a day reaches that day and the days after it up to the
   security's next price, for the clients who have ever had a movement
   in the security. A booking reaches its own day and every day after
   it. A client who never had the security is not valued again at all.
   Where the days are valued one at a time, which is the cheapest way
   for a few of them, a day outside the stretch is not valued either,
   and the return is linked again from the first day whose figure
   really changed: a correction that is taken back before anyone asks
   values its days and links nothing. A sweep values every day, because
   that was cheaper than the days it had to.

4. **Changes wait until somebody asks, and are then taken together.**
   Ten corrections of one day value it once. A client nobody asks
   about costs nothing, whatever comes in.

5. **There are three ways to bring a client forward, and the cheapest
   for values and return together is taken.** The days that may differ
   can be valued one at a time, each reading its balances from the
   start of the book. All days can be valued in one sweep that carries
   the balances along, and the result compared with what was kept, so
   that the return is linked only from the first day that differs. Or
   the sweep is taken as it is and the return linked from the first
   day. The first is cheapest for a few days, the second for many, the
   third when the first day is among them and comparing could save
   nothing. The choice is one choice for the chain, after Enzyme (Yadav
   et al., SIGMOD 2026): what the values pass on decides what the
   return has to redo, so a way is priced with both.

6. **What must be done again comes before what is cheap.** Nothing is
   kept across a change in what a value means: an exchange rate, the
   day the books open, a security's currency or name. Nothing is kept
   across a restart either. The first question after it sweeps.

7. **The estimates learn, by counting and not by timing.** Each way's
   count of the balances and movements it really read is held against
   what was estimated, and the next estimate is scaled by it, by no
   more than four times either way: a book
   whose corrections all lie late, where a day valued by itself reads
   nearly everything, comes to prefer the sweep sooner. Nothing is
   timed. The same history gives the same choices on every machine, and
   a seed of the simulator is still a pure function of its number.

8. **An answer says what it cost.** `performance` answers with
   `refresh`: the way taken (`kept`, `patched`, `swept`, `rebuilt`,
   `first` after a start, `definition` after a change of meaning), the
   days valued and the days linked again. It is the one part of an
   answer that depends on what was kept, so `reproduce` and a restart
   leave it out of what must be the same.

## What this leaves out

- **`nav` with `on` is still worked out when asked.** It is one day.
- **The exposure view plans for itself,** as before. It is a view of
  now and takes nothing from a day's value, so there was no chain to
  plan with. The two do share that a change is taken when somebody
  asks.
- **A change still reads the client's movements once,** to see from
  which day they differ. What it saves is the valuing, which is the
  larger part. A question with nothing booked since the last reads no
  movement and values nothing; it does add up the client's accounts
  and go once through the office's securities, to see that nothing
  changed and that a value means what it did.
- **The history the estimates learn from is one for all clients,** and
  is kept in memory like the rest.
- **Nothing in a running server changes what a value means** today:
  rates, the opening day and the securities come from the office file
  at the start. The rule of point 6 is there for the day one of them
  can change while it runs.
- **How the days were brought forward counts among the figures an
  agent may cite** from an answer, though a restart would give others.
- **What is kept is kept in memory.** A restart begins again, so the
  first question for each client after it costs what every question
  cost before.
- **The costs are counted in balances read.** A security in another
  currency costs one conversion more than one that is not, and the
  count does not know it.
