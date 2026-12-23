# Working on laicai

Notes for coding agents (and humans who like checklists).

## Shape

A Cargo workspace under `crates/`. `core` is the root. `book`, `lens`,
`seal` and `flow` depend on it alone and know nothing of each other;
`gate` adds `book` and `flow`; `wire` is the only crate that sees them
all; `sim` drives `wire`; `laicai` is the binary. Keep it that way: a new
edge between the middle crates needs a reason in the design document. The
architecture and its reasons: `docs/design/0001-architecture.md`.

## Commands

- `cargo test --workspace` (about two minutes; the simulator tests are
  the slow part)
- `cargo clippy --workspace --all-targets` must print nothing
- `cargo run --release -p laicai -- sim --seeds 200` before anything that
  touches book, gate, flow, seal or wire
- `scripts/prove.sh <crate>` after touching code with a `proofs.rs` beside
  it (core, book, seal); it needs Kani and says how to get it
- `cargo run -p laicai -- demo` to see the whole thing work

## Rules that bite

- Floats are a compile error. Use `Money`, `Rate`, `Units`, `Ppb`.
- Anything the simulator drives must be deterministic: time and
  randomness are arguments, collections that are iterated are ordered.
- Changing what laicai promises means changing `docs/INVARIANTS.md` in
  the same change, with the test that holds the new promise.
- Fixture data is fictional. Never put a real person's or company's data
  in the repository.

## Skills

- `.claude/skills/adding-an-invariant`: the full loop for a new rule.
- `.claude/skills/bisecting-a-sim-seed`: from a failing seed to a test.
