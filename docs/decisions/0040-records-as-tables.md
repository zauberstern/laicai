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
   | `laicai_journal(journal)` | the journal as a whole: how many commands, accounts and postings, whether every invariant holds, and the digest of the book it replays to |
   | `laicai_accounts(journal)` | an account and what stands in it |
   | `laicai_transfers(journal)` | a transfer the journal holds, taken or refused, and if refused, why |
   | `laicai_postings(journal, history := dir)` | a settled movement, with the day it happened and the moment the book learned of it |

   Nothing is exported and nothing is copied: a query reads the files a
   server is writing, as they are at that moment.

2. **The book's own code does the reading.** The journal is opened on a
   copy in memory and replayed, exactly as `check-journal` does it.
   The digest `laicai_journal` shows is the one `check-journal`
   prints, and `extensions/duckdb/check.sh` holds the two against each
   other. A table cannot come to a figure the server would not.

3. **Reading changes nothing.** The journal's file is read, never
   opened for writing: a torn tail is counted and left for the server.
   The store that reads settled history also writes it, so the
   extension gives it a directory whose every write goes to memory;
   a test compares the directory before and after.

4. **With `history`, settled pages are read from the disk** and what the
   journal holds beyond their checkpoint is replayed onto them. The
   rows are the same as without it, which is the test. History that
   belongs to another journal is refused.

5. **Whole numbers, with their unit beside them.** An amount is the
   book's integer: cents for euros, millionths for units of an
   instrument. `unit` says which (`EUR`, `inst:7`) and `decimals` how
   many of the last digits follow the point. Amounts and totals are
   `HUGEINT`, which DuckDB adds up exactly; it sums the unsigned type
   as a floating-point number, and the book takes nothing that does
   not fit. Identifiers are `UHUGEINT`, days are `DATE`.

6. **The crate is outside the workspace,** in `extensions/duckdb`, with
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
  a gate and it downloads two hundred crates.
