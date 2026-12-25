# 0040: The records are tables in DuckDB, read where they lie, by a crate outside the workspace

Status: accepted (2026-12-24), and built.

Everything laicai knows is in two places: the journal, and the settled
history beside it. To ask them anything that no tool answers, such as
what moved through one account in March or which transfers were
refused and why, a person had `report` and `check-journal`, or had to
write Rust. Auditors and controllers write SQL.

## What was decided

1. **A DuckDB extension reads the files where they lie.** After `LOAD`
   there are four table functions:

   | Function | A row is |
   |---|---|
   | `laicai.journal(journal)` | the journal as a whole: how many commands, accounts and postings, whether every invariant holds, and the digest of the book it replays to |
   | `laicai.accounts(journal)` | an account and what stands in it |
   | `laicai.transfers(journal)` | a transfer the journal holds, taken or refused, and if refused, why |
   | `laicai.postings(journal, history := dir)` | a settled movement, with the day it happened and the moment the book learned of it |

   Nothing is exported: there is no second set of files to keep in
   step. Each table in a query reads the files as they are when the
   query is planned, into memory.

   The typed tables are macros over four functions that give text
   (`laicai_journal_text` and so on). They live in a database of their
   own, in memory and called `laicai`, so that loading the extension
   saves nothing into the user's database and works in one opened to
   be read only. Where a database of the user's own already has that
   name, as a file called `laicai.duckdb` does, the extension says so
   and does not load: open that file under another name.

2. **The book's own code does the reading.** The journal is opened on a
   copy in memory and replayed, exactly as `check-journal` does it.
   The digest `laicai.journal` shows is the one `check-journal`
   prints, and `extensions/duckdb/check.sh` holds the two against each
   other. A table cannot come to a figure the server would not.

3. **Reading changes nothing.** The journal's file is read, never
   opened for writing: a torn tail is counted and left for the server.
   The store that reads settled history also writes it, so the
   extension gives it a directory whose every write goes to memory;
   a test compares every byte of the directory before and after.

4. **With `history`, settled pages are read from the disk** and what the
   journal holds beyond their checkpoint is replayed onto them. The
   rows are the same as without it, which is the test, and runs with
   a byte changed give an error and no rows where a changed page is
   read. History whose
   checkpoint the journal does not reach, or does not continue, is
   refused.

5. **Whole numbers, with their unit beside them.** An amount is the
   book's integer: cents for euros, millionths for units of an
   instrument. `unit` says which (`EUR`, `inst:7`) and `decimals` how
   many of the last digits follow the point. Amounts and totals are
   `HUGEINT`, which DuckDB adds up exactly; it sums the unsigned type
   as a floating-point number, and the book settles nothing that does
   not fit. Identifiers are `UHUGEINT`, days are `DATE`. A day that is
   no day of the calendar, and the amount of a refused transfer too
   large for the type, are empty cells: one odd row does not take the
   table with it.

6. **`transfers` is what was asked, `postings` what settled.** A row
   of `transfers` is a transfer as the journal holds it, with the
   refusal if there was one: its `amount` is the command's, so the
   posting of a reservation "in full" says zero there and the amount
   in `postings`; `asked_at` is the time of its batch; a reservation's row
   does not say what became of it.

7. **The crate is outside the workspace,** in `extensions/duckdb`, with
   its own lock file. Two rules of the workspace cannot hold for it.
   DuckDB calls an extension through a C entry point, which is unsafe
   code, and the workspace forbids unsafe code everywhere. And DuckDB's
   Rust bindings bring some two hundred crates, Arrow among them, that
   the `laicai` binary must not carry or answer for. The crate depends
   on `laicai-core` and `laicai-book` and on nothing else of laicai. It
   denies unsafe code but for the one module holding the entry point,
   which DuckDB's macro writes; no line of unsafe code is written here.
   To keep that so, values cross as text and DuckDB casts them.

   The architecture check (`scripts/arch.py`) reads the workspace, so
   it does not see this crate. That is said here rather than left to be
   found: the alternative is to add the crate to the check's table and
   lift the ban on unsafe code for it, which is a change to a gate and
   the maintainer's to make.

## What this leaves out

- **One moment for a whole query, and a server that never interferes.**
  Each table reads for itself, so a query that joins two of them while
  a server writes compares two moments; ask of files at rest, or of a
  replica's copy, where totals have to meet. With `history` under a
  running server, a query can fail when the server merges runs away
  while they are read, and the error then speaks of damage that is not
  there: ask again. Pages carry digests, so this gives errors and
  never wrong rows. A journal read in the middle of a write shows the
  half-written batch as a torn tail.
- **What the log vouches for.** Like `check-journal` without
  `--archive`, the tables show a last batch that nobody was told of
  and a restart would drop.
- **A journal that ends exactly where another's checkpoint stands** is
  not told from the right one: the two are tied by what follows the
  checkpoint.
- **Files nobody should trust.** The files are the operator's own. A
  journal larger than memory, or a history directory made to claim
  billions of rows, ends DuckDB's process and not just the query.
- **DuckDB's own file access.** The files are read by laicai's code,
  not through DuckDB: paths are local ones, and DuckDB's settings that
  fence file access in do not apply.
- **Prepared statements.** The rows are made when a query is planned,
  so a statement prepared once shows the files as they were then.
- **Other platforms.** `package.py` and `check.sh` are written for
  Linux on x86-64; elsewhere give `package.py` the platform's name
  and the library its own file name.
- **Names.** The book knows accounts by number, cell, unit and purpose.
  Which client a cell is, which security an instrument, is in the
  office file, which DuckDB reads itself (`read_json`), and joining
  the two is a query.
- **Speed for large books.** A query replays the whole journal, as a
  restart without history does, and hands DuckDB the rows as text.
  Eighty thousand postings take a fifth of a second. Nothing is
  pushed down: `WHERE` is applied by DuckDB after the rows are made.
- **The signed log.** Receipts are checked by `verify-log`; they are
  not a table yet.
- **A signed build.** The file is unsigned, so DuckDB must be started
  with `allow_unsigned_extensions`. `package.py` writes the footer
  DuckDB reads, for Linux on x86-64 unless told otherwise.
- **Continuous integration.** `make tables` runs the crate's tests and
  lints. It is not part of `make verify`, since the workflow files are
  a gate and it downloads two hundred crates. What only DuckDB can
  show (the types, more rows than it takes at a time, `history` handed
  on, a database opened read-only) is in `check.sh`, which needs
  DuckDB's Python package and is run by hand.
