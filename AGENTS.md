# Working on laicai

Notes for coding agents (and humans who like checklists).

## Shape

A Cargo workspace under `crates/`. `core` is the root. `book`, `lens`,
`seal`, `flow` and `proof` depend on it alone and know nothing of each other;
`gate` adds `book` and `flow`; `wire` is the only crate that sees them
all; `sim` drives `wire`; `laicai` is the binary. Keep it that way: a new
edge between the middle crates needs a reason in the design document. The
architecture and its reasons: `docs/design/0001-architecture.md`.

## Commands

- One test: `cargo test -p laicai-gate --test gate <part of its name>`
- `make quick` while working: format, clippy, crate edges, hooks, tests
  and forty simulator seeds, in one to three minutes
- `make verify` before the pull request if the change touches book, gate,
  flow, seal or wire. Commit first: `make gates` plants defects in the
  tree and takes them out again
- `make fuzz` after touching anything that reads bytes from outside; a new
  reader goes into `crates/laicai-sim/tests/strangers/readers.rs`
- `make crowd` after touching what lies between a socket and the gateway: the
  queue, syncs, replicas, restarts
- `scripts/prove.sh <crate>` after touching code with a `proofs.rs` beside
  it (core, book, seal, gate, market) or a policy (flow); it needs Kani or
  cvc5 and says how to get them. A new proof says with `kani::cover!` what it
  reaches
- `cargo run -p laicai -- demo` to see the whole thing work

## Done means

The behaviour happens through the `laicai` binary, on data it loaded from
a file, and still holds after a restart. Tests alone have been wrong about
this before. `finishing-a-change` is the list.

## Rules that bite

- Floats are a compile error. Use `Money`, `Rate`, `Units`, `Ppb`.
- Anything the simulator drives must be deterministic: time and
  randomness are arguments, collections that are iterated are ordered.
- Changing what laicai promises means changing its page in
  `docs/invariants/` in the same change, with the test that holds the new promise.
- Fixture data is fictional. Never put a real person's or company's data
  in the repository.
- A gate is never edited to get to green. `scripts/hooks/gate-lock.sh`
  lists them and blocks the edit tools; going round it with a shell command
  is the same thing. If a gate is wrong, stop and ask.

## Several branches at once

- One branch, one worktree, one concern. Merge main often; never rebase a
  branch someone else has pulled.
- Decision numbers and the CHANGELOG are where branches collide. Take a
  decision number last, just before the pull request.
- A change to a crate's public types that another branch may be using goes
  to main first, alone and small.

## Skills

- `.claude/skills/finishing-a-change`: from "it seems done" to a pull
  request.
- `.claude/skills/adding-an-invariant`: the full loop for a new rule.
- `.claude/skills/bisecting-a-sim-seed`: from a failing seed to a test.
- `.claude/skills/writing-tests-that-catch`: which defects no test catches,
  and tests that do.
- `.claude/skills/making-it-faster`: proposals for hot code, and the judge
  that keeps the few that are.
