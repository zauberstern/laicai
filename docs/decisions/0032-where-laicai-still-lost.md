# 0032: What to do where laicai still lost

Status: accepted (2026-12-23), and built.

After [0031](0031-rows-are-packed-by-column.md) laicai posted payments
faster than every other engine in the race and still lost in six places:
restart, the audit of the signed log, statements, single payments behind a
socket, disk space, and flattening the fund market. This is what was tried
for each, what was built, and which one is still lost.

## What was considered

| Where | Idea | |
|---|---|---|
| Statements | Each movement names the place of the account's last one before it, and the account names its latest. A statement is then a walk, and asks no run whether it has any | **Yes** |
| | A sorted copy of the latest movements of every account | No: more to write for every payment, and right for one length of statement only |
| Disk space | A page keeps, for each field, the least value and how far each row is above it, in as few bits as that takes (frame of reference: Goldstein et al., ICDE 1998). Any row can be read alone | **Yes** |
| | A general compressor over whole pages | No: a row can then be read only by unpacking the page it is in |
| | Keep a transfer in the journal alone, and only its place elsewhere | Not now: a third less, and one copy less to notice damage by |
| Restart | Build the table of accounts on every core | **Yes** |
| | Answer before the accounts are read | No, as in 0031. An answer about an account that was paid since the last checkpoint needs those payments done again first, so it would be tens of milliseconds and not SQLite's few |
| The log | It writes down its own digest now and then. A restart hashes the file and, if that agrees, takes over what was checked when it was written | **Yes** |
| | Check signatures in batches, on every core | No: a few times as fast, where the other is thirty |
| Single payments | A thread that had something to do a moment ago looks for more before it sleeps (Bos, *Rust Atomics and Locks*, ch. 9) | **Yes** |
| | io_uring | No, as in [0030](0030-five-upgrades-chosen-by-measurement.md) |
| Fund market | A level of the graph at a time, shared out over the cores | **Yes** |

## What was built

1. **Pages packed to the bit** (`packed.rs`). Every value of a field has the
   same width, so where the hundredth is follows from arithmetic. Where rows
   are movements by account, the account is written once for each stretch.
   Merges work a field at a time over rows of plain numbers, without which
   this was half as fast as what it replaced.
2. **Movements chained by account.** The link is part of the row and under
   the page's digest. The book's self-check holds every link to the order
   the movements are in.
3. **The journal's batches packed the same way**, accounts too. A packed
   field can be all zeros, and a sector of zeros is how the journal
   recognises a crash, so a byte that is not zero follows every 255.
4. **The log's own digest**, in the entry that names the journal's
   position. It comes after what it covers and under the next signed head,
   so whoever can write the file and has no key gains nothing. If anything
   does not agree the whole log is audited as before.
5. **Watching before sleeping**, for up to 200 µs, by at most half the
   cores and only on machines with four or more, and on a connection only
   once it has shown a capability.
6. **The graph and the account table on every core**, with the same result
   to the bit however many there are.

## What it came to

One machine, the build before against the build after:

| | Before | After |
|---|---:|---:|
| A statement of ten movements, history on disk, 10 M real payments | 26 µs | 7 µs |
| On the disk, history and journal | 1,000 MB | 640 MB |
| Back from a kill, 2.2 M accounts, history on disk | 368 ms | 250 ms |
| Auditing a log of 200,000 answers at a restart | 4.2 to 5.4 s | 0.12 to 0.17 s |
| Flattening an invented fund market the size of the SEC's | 3.4 s | 0.55 s |
| Durable answers a second from `laicai serve`, one agent | 3,659 | 4,708 |
| Payments a second in full batches, history on disk, taking turns | 1.69 M | 1.63 M |

DuckDB flattens the same invented market in 3.1 s. The real one could not be
fetched where this was measured, so the published figures for it are still
those of the old build. The [race](../benchmarks/ledger.md#the-same-race-on-real-payments)
was run again in full.

**Still lost: restart, to SQLite.** It reads what it is asked for and
nothing else. laicai reads every account first, because it then posts from
memory, and that is where the lead in the race comes from.

*Since then:* [0035](0035-one-account-before-the-rest.md) found a way after
all. One account can be asked for before the rest is back.

## What it costs

- **Loading with history on disk is 4% slower**, seven rounds against
  seven. The writer packs each batch for the journal, and the threads behind
  it pack history tighter and link it.
- **There is no way back.** An older laicai refuses the new journal as
  undecodable, and the new history as damaged. It misreads neither.
- **The first start after the upgrade builds history again** from the
  journal: 10 s for 10 million payments. It needs the room for both, and the
  old files go only when the new ones count. If the journal is damaged
  before the last checkpoint, which until then went unnoticed, that start is
  refused and nothing has been touched.
- One more encoding in the journal to read for ever.

## What would change our minds

A book with so many accounts that they do not fit in memory. Accounts would
then have to be read when they are asked for, and restart would come with it.
