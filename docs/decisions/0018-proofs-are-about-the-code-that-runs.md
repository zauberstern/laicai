# 0018: Proofs are about the code that runs

Status: accepted (2026-12-23). [0068](0068-what-a-stranger-can-check.md) adds proofs of the
gate's arithmetic, of a policy and of the two-thread market.

The first design named Verus and promised proofs later. They are here
now, for four pieces of code, and checked by
[Kani](https://model-checking.github.io/kani/) in CI:

- **The book's arithmetic** (`crates/laicai-book/src/book/proofs.rs`).
  Every change to a balance goes through one of three functions: value
  moves, a reservation settles, a reservation lapses. For any two accounts that satisfy their constraints and any amount, all 128
  bits of each, a step moves the same amount on both sides and leaves
  both constraints standing. That is the inductive step for M1 and M3.
- **Rounding and the largest-remainder split**
  (`crates/laicai-core/src/money/proofs.rs`). Rounding for every quotient
  and remainder; the split between two and three parts, where every
  leftover unit goes to the part with the largest remainder. That the
  division before them is right is taken as given.
- **The two Merkle verifiers** (`crates/laicai-seal/src/tree/proofs.rs`).
  In trees of up to eight leaves, no path makes a verifier accept a leaf
  that is not there or an old root that was not the root.

- **The order book** (`crates/laicai-market/src/orders/proofs.rs`), since
  2026-12-31. Any order that comes to any book of up to two waiting orders does what
  it would do to a plain sorted list, and so does a cancel in one of up to
  three. While it is proven, the sorted tree and the table of numbers are
  replaced by short lists that behave the same; the orders' own links are
  the real ones.

We chose Kani over Verus because it reads the Rust that ships. Verus
wants the code written in its own dialect, and Lean or Rocq want a model
of it; either way the thing proven and the thing run could drift apart.
What we gave up is generality. Kani unrolls loops, so anything with a
loop is proven up to a size and not beyond. Where a proof has a bound,
the proof says so.

Two pieces of code changed shape to be provable. The verifiers are
generic over the hash, so the proof can replace BLAKE3 by the one thing
assumed of it, that different pairs join to different hashes. And the
decisions made after a division were split from the division, because a
solver will do the first for all of `i128` and will not finish the
second.

What is **not** proven, and should not be said to be: that the book finds
the right two accounts, and when a reservation is due, and restores both
accounts when a chain fails (`tests/exhaustive.rs` and the simulator hold that); that BLAKE3 has no
collisions, that a signature cannot be forged, or that a payload is
hashed into its leaf as it should be; that the compiler and Kani are right; larger trees; and the
journal.

Cost: an hour of machine time, in parts, when these crates change, and a tool that
brings its own compiler. `scripts/prove_gates.py` plants defects and expects a
proof to object to each.

We would change our minds if Kani could not follow a Rust edition we
need, or if a proof without a bound became worth a second language.
