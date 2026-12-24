# 0037: A day's value is worked out, and not handed in

Status: accepted (2026-12-24), and built.

laicai knew one price for each security and no day for it. What a client
was worth on a past day, it could not say; and `performance` measured a
return on a list of values that came with the office file, written by
whoever wrote the file. Those values agreed with the book only if that
person had made them agree. This is what was decided when that ended.

## What was decided

1. **A price has a day.** The office file's `price` is the price on the
   day the file is as of, and `prices` gives others, each with its date.
   The latest of them is the price `nav` uses now, as before. One
   security has one price a day and one currency for all of them.

2. **A day with no price takes the last one before it, and never a
   later one.** A fund priced on Friday is worth Thursday's price on a
   Thursday for which nobody gave one. Friday's price could not have
   been known on Thursday, and a figure made with it is a figure nobody
   could have reported. So giving a price for a day changes no earlier
   day, whatever else it changes. A holding with no price on or before
   the day asked about makes the answer a refusal that names it: valued
   at nothing it would be a wrong figure with a receipt.

3. **A day's value is not kept.** *(Since [0038](0038-what-is-kept-is-a-copy.md) the days a return is measured on are kept, as a copy of what this point describes.)* The book says for any day what was
   held: every movement carries the day it belongs to. So `nav` with
   `on` multiplies the one by the other when asked, and gives the same
   answer each time until the book or a price of that day or before is
   corrected. Keeping the values, and bringing only the ones a
   correction touches up to date, is the next stage; it has to give
   what this gives, and this is what it will be held against.

4. **Values are no longer handed in.** `valuations.known` is refused in
   an office file, with the reason. Two figures for one day, one from
   the book and one from a file, is one too many, and the one from the
   file could not be checked. `valuations.reported` stays: it is what
   the client was told, which is a fact about a letter and not about the
   portfolio. Where laicai's value for a day the client was told of is
   another, `performance` says so, as it did.

5. **A return is measured on the days something is known.** Those are
   the days a price was given for something the client held, the days
   money came from them or went to them, and the days they were told a
   figure. Money that came or went is what the book has between the
   client's cash and their capital or their private holdings. A capital
   call takes cash out of what is valued here, since a private holding
   has no price, so it is counted as money that went and is no loss.
   A dividend, a fee and a trade are results. `performance` says how
   often a holding was valued at an earlier day's price, so that a
   return made mostly of stale prices does not pass for one made of
   fresh ones.

6. **Prices come as files, into the same folder as the banks'.** A file
   of prices is lines of date, ISIN, currency and price under a first
   line that names those four. It is taken whole or not at all: half a
   day's prices would value half a portfolio at today's and half at
   yesterday's. It books nothing. A price for a security and day that
   had another replaces it, and the log says what it was.

7. **The prices a file changed are written into the signed log with
   it.** The journal is the book's and holds no price. Without this a
   server that started again would be worth what the office file says
   and not what it was worth the evening before, unless every file that
   ever came were still in the folder and read in the right order. With
   it, a restart has the prices it had, the folder can be cleared, and
   `reproduce` gives an old answer the prices of its moment: those the
   office file opens with and those that had come by the answer's place
   in the log.

8. **A file that was taken is not taken again.** The folder is read at
   every start, oldest name first, and a file that was corrected since
   is still lying in it. A file is known by what it says, from this run
   or from the log: the same prices in another order, with other line
   ends or between commas are the same file, and change nothing.

9. **No day before the books open is valued, and none is where a
   return begins.** What was held then is not in these books. A booking
   entered late for an earlier day still counts from the opening day
   on, as the book has it.

10. **After a split a holding is not valued until it has a price
    again.** Twice the shares at the price from before would be worth
    twice as much, and nobody has that money. A day on or after a split
    with no price since is refused, by name. The gate marks the units a
    split makes as such from now on; a split booked by an earlier
    version is not known to be one.

## What the review found

Someone who had not written this read it and found nine things. Five
gave wrong figures and are fixed, each with a test: the split of point
10; a cent between `nav` and the last day when a client has foreign
cash at two banks, since one summed and then converted and the other
converted and then summed; a late booking for a day before the opening,
which moved the start of every return and turned what the opening
holdings had gained on paper into performance; days shown as restated
whose figure had not changed; and a price file sent again with other
line ends, which undid a correction. The rest are limits, below.

## What it does not do

- **Exchange rates have no day.** A holding in dollars is valued on
  every day at the one rate the office file has. Until rates are dated
  like prices, a return of a client with foreign holdings shows none of
  the currency's part in it.
- **A price is no finer than the currency's smallest unit.** A fund
  priced at 101.2345 cannot be kept, and a file with such a line is
  refused whole and not rounded. `Money` counts in cents; a price needs
  a type of its own, and that goes to main first and alone.
- **Who sent a file is not checked,** as with the banks' files. Whoever
  can write to the folder can set a price, and with it what every
  client is worth. Nothing is booked by it, and every change is in the
  log with the old price.
- **No price is checked against another, or against the calendar.** A
  price a hundred times yesterday's is taken, and so is a price of
  nothing. A price dated years ahead by a slip of the hand becomes the
  latest one, which `nav` uses, until a file gives that same day the
  right price: there is no taking a price back. The log shows every one.
  A purchase or a sale is not yet held against the day's price either.
- **Money in an office file's `transactions` that is no dividend is the
  client's capital,** as the file reader has always booked it, so
  interest or a bank's fee entered there counts as money that came or
  went and not as a result. Fees and dividends that agents propose are
  results.
- **The return the client was told is linked over the days they were
  told of.** Where money moved on a day between two of those, it differs
  from the return measured now even if no figure changed.
- **The log holds what a file changed, against the prices of that
  moment.** A price corrected by editing the office file is overwritten
  at the next start by a logged file's price for the same day: correct
  with a file. A line for a security the office did not have is not
  kept for the day it is added.
- **A history from an earlier system has nowhere to go.** Values from
  before the day the office file is as of cannot be given, so a return
  begins there at the earliest.
- **An office file that hands in `known` no longer loads.** That is one
  edit, and the error says which.
- **Without `--archive`** there is no log to remember prices in, and a
  restart reads the folder again in the order of the names: name
  corrections so that they sort after what they correct.
