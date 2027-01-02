# Your own office

An office file, banks' files, prices, and what funds hold. [The rest of the manual](../RUNNING.md).

## Your own office

Without `--office` it serves the fictional demo office. With it, it
serves the office in a file: clients, their opening cash and holdings,
instruments, and what the funds among them hold. It goes on with what
came after: the lines of the custodians' statements, memos and all, and
the notices they sent. What third parties wrote in either reaches an
agent only as a handle.
[`examples/office.json`](../../examples/office.json) is the demo office in
that format, and the reader is strict: amounts are strings, an unknown
key is an error, and every error names its place. A client whose assets
sit at several banks lists them bank by bank;
[`examples/three-banks.json`](../../examples/three-banks.json) is a family
with three, one of them in dollars, a buyout fund part-way through its
life, a young fund under water and a farm nobody has valued.

```sh
laicai check-office examples/office.json
laicai serve --listen 127.0.0.1:7878 --office examples/office.json \
    --archive answers.log --journal books.journal
```

A spreadsheet can write one too. Give `scripts/office_from_csv.py` a
clients, an instruments and a holdings CSV, with the columns its `--help`
lists, and it writes the office file. It needs only Python's standard
library; funds and items of the file beyond those three tables are
written by hand. `--fx USD=EUR:0.92` sets a rate between two currencies;
columns may be parted by semicolons as Excel writes them. A file must be
UTF-8: in Excel, save it as CSV UTF-8.

```sh
scripts/office_from_csv.py --as-of 2025-01-02 --fx USD=EUR:0.92 \
    examples/spreadsheet/clients.csv \
    examples/spreadsheet/instruments.csv \
    examples/spreadsheet/holdings.csv > my-office.json
laicai check-office my-office.json
```

[`examples/spreadsheet`](../../examples/spreadsheet) is a fictional set of
the three tables.

A line added at the end of a client's `transactions` is booked at the next
start; a notice under `documents` is not booked until an agent proposes
it and a person agrees.

Three commands read an office file and serve nothing. `check-office` also names
exchange rates that contradict each other. `owners` says who controls each
company, through however many others, and who owns a quarter of it or more.
`leans` says how much of each client's securities is behind one fund, at any
depth:

```sh
laicai owners --office examples/office.json
laicai leans --office examples/office.json
```

In the demo office, Europa Substanz Fonds turns out to be behind 65.85% of
the Adlers' securities.

## A bank's files

A custodian's own files need no restart. Give each custody entry in the
office file the account number the bank uses, and the server a directory
to watch:

```json
{ "at": 2, "account": "4400-118-07", "cash": { "EUR": "12500.00" }, "holdings": [] }
```

```sh
laicai serve --listen 127.0.0.1:7878 --office examples/three-banks.json \
    --archive answers.log --journal books.journal --inbox incoming/
cp examples/inbox/*.fin incoming/
```

It reads SWIFT MT535 (statement of holdings), MT536 (statement of
transactions) and MT940 (the closing balance of a cash account), and
camt.053, which takes MT940's place in ISO 20022
([an example](../../examples/iso20022/nordsee-20261223-cash.xml)); one
message a file and one account a file. It lists the directory, takes
every file that has lain unchanged for two seconds or
has changed since it was last taken, and says on standard error what
became of it: filed with a client, already known, or not read and why.
It never moves or deletes a file; clearing the directory is yours. Up
to 256 files are looked at before every request. If there are
more, it rests after each look for twenty times as long as the look took,
a second at most, and an answer given meanwhile does not know of a file
that came. Tens of thousands of files still slow it down. A file is recognised by
its content, so a second copy under another name changes nothing, and
after a restart the files still in the directory are read again and
logged once. A file taken out of the directory is gone from the next
start on; what was proposed from it stays.

The directory is trusted as the office file is: laicai goes by the
account a file names and does not check who sent it. Let only the
banks' transfer write there.

A filed file books nothing. `transactions` lists it among `documents`
with its bank. `reconcile` with `document` sets a statement against the
book and says which lines differ and what the book has there; the
file's own figures are for the person who opens it. `read_document`
with `movement` reads one movement of an MT536 so that a plan can hand
it to `propose_booking`. A purchase or a sale read this way waits for a
person, and a movement that is booked or waits is not proposed again. With
`--history` one that was booked long ago can be: compare it with the
[limits](../../README.md#current-limits). A reversal, a corporate
action, a transfer free of payment or a bond counted by face amount is
not read yet: enter those by hand.

[`examples/inbox`](../../examples/inbox) is one day from two of the three
banks of `three-banks.json`: the first bought twenty units that the book
does not know of yet.

## Prices

An instrument's `price` in the office file is what it cost on the day the
file is `as_of`. Give the days since as `prices`:

```json
{ "id": 1, "isin": "DE000RHW0017", "name": "Rheinwerk AG", "price": "120.00", "currency": "EUR",
  "prices": [{ "date": "2025-03-31", "price": "116.00" }, { "date": "2025-06-30", "price": "124.50" }],
  "issuer": 1 }
```

and from then on drop each day's prices into the directory the banks'
files go in. A file of prices is text: a first line that names the four
columns, and a line for each price.

```text
date;isin;currency;price
2026-12-23;DE000RHW0017;EUR;131,40
2026-12-23;US00ATLAS005;USD;226,10
```

Semicolons or commas part the columns, whichever the first line uses;
between semicolons a price may have a decimal comma. A file is taken
whole or not at all, and standard error says which line stood in the
way. A line for a security the office file does not have is counted and
left. A price finer than a cent is refused: laicai cannot keep one yet.

`nav` values every holding at its latest price. `nav` with `on` says
what the client was worth at the close of a day: what the book has for
that day, each holding at the last price given for that day or one
before it, and `oldest_price` is how far back it had to reach.
`performance` is measured on these values, on every day a price was
given for something held or money came or went; `carried_forward` counts
the times a holding was valued at an earlier day's price, and `values`
lists the days. A client with no `valuations` on file is measured when
the question says how money is timed, `"flows_at": "close"` or `"open"`.

To correct a price, drop a file with the right one for the same security
and day. The log keeps both, and what the client was told for a day
(`valuations.reported`) is set against the new value when `performance`
is asked. With `--archive`, the prices that came are in the log: the
directory can be cleared, and a restart has them. Without it, the
directory is read again at every start in the order of the names.

The first `performance` for a client after a start values every day
once. After that the days are kept: a question asked again values
nothing, a corrected price values its day and the days up to the
security's next price, and a booking its day and those after. `refresh`
in the answer says which it was (`kept`, `patched`, `swept` or
`rebuilt` where valuing every day in one go was cheaper, `first` after a
start, `definition` if what a value means has changed) and how many days were valued and linked
again. The figures do not depend on it.

After a split, give the security a price for the day of the split: until
it has one, that day and those after it are refused and not valued at
the old price. A price is not checked against the one before it or
against the calendar, so a slip in a year stands until a file gives that
same day the right price.

## What funds hold

A fund's `holds` in the office file is what it held on the day the file
is `as_of`. When it files anew, drop the filing into the same directory:
a first line that names the four columns, and a line for each thing a
fund holds, with its share of the fund.

```text
date;fund;isin;weight
2026-12-31;DE000EUF1003;IE00WQETF011;0,50
2026-12-31;DE000EUF1003;DE000ALP0012;0,25
```

The lines for a fund are all it holds from then on, and what they leave
out of the whole is reported as unmapped. The date is the day the fund
held this. A filing for a later day replaces one for an earlier day,
whichever file comes first; a second one for the same day corrects the
first. A file is taken whole or not at all. Only the funds it changes,
and the funds that hold those, are looked through again. As with prices,
the filings are in the log, and a restart has them.

Funds may hold each other. What each of them holds in the end is then
solved for, and answers that went through them name them under
`funds_holding_each_other`. What cannot be looked through is funds that
hold nothing but each other: a file that would leave such a ring is
refused, and so is an office file that has one, with their names. A file
refused for that is not tried again; if two funds' filings only make
sense together, put them in one file. An office file that is `as_of` a
later day than a logged filing is newer than it. If you change
the office file so that it and the logged filings together leave funds
holding nothing but each other, the server does not start and names them.
Take the change back, or, if a filing is what is wrong, start without one
of those funds in the office file, file the correction, and put the fund
back.

The directory is trusted here too. Whoever can write a file there can
say what a security is worth.
