# Changelog

Notable changes, newest first. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and versions
follow [semantic versioning](https://semver.org) once we reach 1.0.

## Unreleased

The first cut. Everything is new:

- An exact double-entry book with two-phase transfers, linked chains,
  cells, bitemporal reads and a crash-safe journal.
- Look-through exposure over funds of funds, maintained incrementally.
- An accounting gate for dividends, returns of capital, splits and fees.
- Labels, sealed memos, signed capabilities and a Cedar policy.
- A Merkle audit log with receipts, freshness proofs, an archive auditor
  and a claim checker for numbers in prose.
- An MCP server speaking the 2026-07-28 revision over stdio.
- A deterministic simulator, and the `laicai` command line.

Since then:

- A damaged last record is no longer taken for a crash. One flipped bit
  there used to drop an acknowledged booking and report that every
  invariant held; now nothing opens on it.
- The signed log records the journal's position, and a restart compares
  the two. A booking whose approval never reached the log is taken back,
  on the record. `check-journal` takes `--archive` and `--notary` to make
  the same comparison, and `serve --adopt-journal` accepts a restored file.
- A new journal or archive has its directory synced too, so a power cut
  cannot take away the file's name.
- The journal's frames are chained and know their batch (`LCJ2`).
  Journals in the first format are read and carried on. Do not open a new
  journal with an older build: it would take the new frames for a torn
  tail and cut them off.
- `laicai sim` runs a seed per core.
- The ledger is raced against TigerBeetle, SQLite and PostgreSQL, each
  through its native client (`scripts/race`). The earlier ledger figures,
  which drove the databases from Python, are withdrawn.
- CI runs the site's receipt tests, which a newer Node had been failing
  to find, and splits its thousand simulator seeds over four machines.
  `scripts/sim.sh` does the same over the cores of one.
- The coding agents' hooks see committed work, new files and worktrees,
  and `scripts/test_hooks.py` proves each of them can object.
- `laicai recheck`: works a client's net asset value out again from
  statements, prices and rates signed by the banks and price sources
  themselves, and notices an account that was left out. The claim may
  come from any system. `laicai sign` and `laicai pack` make the files,
  and `site/recheck.js` is a second checker in another language.
- `serve --listen`: MCP over HTTP for many agents, a session each over
  one ledger and one log, with `/metrics` and `/healthz`; `laicai load`
  to measure it.
- The server syncs once for all the answers waiting, and holds each
  reply until its record is on disk. Durable throughput follows the
  number of agents asking instead of the speed of one sync.
- `laicai proxy`: laicai in front of another vendor's MCP server. The
  agent sees only tool definitions an operator pinned, a definition that
  changes is withheld and logged, and every answer gets a receipt.
- `serve --office <file>`: an office read from one strict JSON file in
  place of the built-in fictional one, and `laicai check-office` to
  validate a file. `examples/office.json` is the fictional office in
  that format; `scripts/corpus.py` writes synthetic ones of any size.
- Custodians. A holding and a cash balance are kept at a named bank,
  in the book itself; `custody` shows a client's worth bank by bank,
  adding up to `nav` to the cent, and `reconcile` holds a bank's
  statement against the book line by line. A booking says which bank
  it happened at, and a dividend moves cash only there.
  `examples/three-banks.json` is a family with three.
- Holdings without a price. A commitment to a private fund is in the
  book: what was promised, drawn and is still callable, beside the money
  paid in and sent back. Capital calls and distributions go through the
  gate, and a call beyond the promise is refused, counting calls still
  waiting. `private_assets` reports each holding with the manager's
  last valuation and its date, the multiples, and an internal rate of
  return given as two bounds the true rate lies between; when more than
  one rate fits the cash flows it names none.
- `overview`: the first screen of a client portal in one call. Wealth
  with its listed and private halves, cash against what can still be
  called, worth by bank, the largest issuers, breaches. Its parts are
  asked through the same door as any call, so a session without one of
  them does not get it by asking for the page.
- laicai beside DuckDB, SQLite and PostgreSQL on public data: a quarter
  of the SEC's fund filings for look-through. `scripts/real/bench.sh` downloads, prepares, runs and redraws.
  Results, method and the round laicai loses are in
  `docs/BENCHMARKS.md`.
- What the real filings found. Two funds that own each other: a cycle
  now names the funds in the ring, where it used to name every fund
  stuck behind it as well. A market 650,000 issuers wide: `Graph::exposure`
  reads only the issuers a portfolio reaches, where the dense kernel
  read them all. And flattening a fund of a quarter of a million lines
  is one sort now, not a quarter of a million insertions.
- `laicai follow`: a standby copy of a journal and an archive that
  grows only by what replays, audits and continues what it held.
- The book threads each account's movements together, so one account's
  history is read without anyone else's.
- The journal and archive formats are pinned by files written once and
  kept: a later change that cannot read them fails the build.
- A container file, a systemd unit, and a release workflow that rebuilds
  each binary twice more and compares before attesting it.
- An exhaustive check of the book in a small scope: every history of
  four commands over two accounts, about 119,000 of them, against a
  second telling of the rules.
- A receipt verifier in plain JavaScript (`site/verify.js`), with its
  own BLAKE3, held to the Rust by shared vectors and by the real
  server's answers. The site checks a sample receipt in the browser.
- `laicai check-journal`: replays a journal read-only, checks the book
  it rebuilds and prints a digest of all of it, for comparing copies.
- `verify-log` and a restart check the log's signatures on every core.
- Reviewers have capabilities of their own (`laicai token --reviewer`)
  and an endpoint, `/review`, to see what waits and decide it. Decisions
  are entries in the signed log, with the reviewer's login.
- Four more tools: `breakdown` (by country, sector or currency, net of
  hedges, consolidated across owned entities), `performance`
  (time-weighted and modified Dietz, with restatements explained),
  `check_trade` (a trade against the mandate before it exists) and
  `calculate` (exact arithmetic on figures already served).
- The claim checker knows what a figure measures. A percentage is no
  longer backed by an amount with the same digits, nor euros by dollars.
  It reads bracketed negatives and `TEUR`, and lists dates the session
  never served.
- `propose_booking` takes evidence: where in the source document each
  figure stands. A figure the document does not state there is refused.
- `read_document` and `run_plan`: the gateway reads a dividend notice
  and a plan carries what it read to the gate, so the figures never
  pass through the model.
- Witnesses countersign log heads and keep the evidence of a fork;
  `laicai witness`. A log now continues across restarts.
- Refusals are entries in the signed log.
- `laicai attacks`: twenty-four attacks from the threat model, mounted.
- Policies are validated against a schema when loaded.

- `laicai report`: a client's cash and units for any day, as the book
  knew them at any moment, with what was restated since.
- `laicai reproduce`: an archived answer asked again of the books as they
  stood, from the journal, and compared. The simulator does it to its own
  answers at the end of every run.
- Machine-checked proofs, with Kani, of the book's arithmetic, of
  rounding, and of the verifiers behind receipts and witnesses.
  `scripts/prove.sh` runs them and `scripts/prove_gates.py` shows they
  can fail.

Fixed, each with the test that reproduces it: cash in a currency other
than the one a client reports in was left out of their net asset value;
arithmetic at the edges of
`i128` in rounding, allocation, valuation and look-through; a position
with no exchange rate valued at zero; `31 February` accepted as a date;
a split ratio of zero reaching the gate; a consistency proof from an
empty tree accepting any root; a witness blind to a second freshness
root; a handle with more than one spelling; `.5 million` read as five
million; a concentration breach dropped when the share was beyond
counting; the share of a very large position shown as nothing; unmapped
exposure missing from a short list; a retried partial post taken for a
full one; the ledger audit overflowing on its own sums; `4,3` accepted
for 4.35; the first of two figures under one label of a notice read as
the figure.
