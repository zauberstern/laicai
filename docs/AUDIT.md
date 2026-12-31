# For whoever wants to break this

Nobody outside the project has audited laicai yet. Everything it says
about itself was written by the people and models who built it, which is
the weakest kind of evidence there is. This page is for the reader who
wants to change that: where to push, what holds each part up today, and
where we already know it to be thin. Exploitable findings go through
[`SECURITY.md`](../SECURITY.md); everything else is a welcome issue.

## An hour with it

```sh
cargo build --release -p laicai && alias laicai=target/release/laicai
laicai serve --listen 127.0.0.1:7878 --demo-keys \
    --office examples/office.json --archive answers.log --journal books.journal
laicai token --cell 1 --demo-keys               # an agent's credential
laicai token --cell 1 --reviewer ben --demo-keys   # a person's
```

The two files that server writes are the evidence it offers. Damage
them, swap them for older copies, restart on them, and see whether
`verify-log`, `check-journal`, `witness`, `follow` and `reproduce` tell
you.

## Where to push, and what is there now

| If this is wrong | Everything after it is wrong | Held up by |
|---|---|---|
| `laicai-book/src/book.rs` | money | proofs of the arithmetic; every history of four commands; property tests; the simulator |
| `laicai-book/src/journal.rs` | what survives a crash | tests and injected faults; no proof |
| `laicai-seal/src/tree.rs` | every receipt | proofs for up to eight leaves; property tests; a second verifier in JavaScript |
| `laicai-flow/src/capability.rs`, `policies/default.cedar` | who may do what | tests; the policy is validated against a schema, and a solver has proved that it keeps the floor |
| `laicai-gate/src/gate.rs` | what a person is shown to approve | tests, mutation testing, the simulator; proofs of the arithmetic, not of which accounts it is given |
| `laicai-wire/src/gateway.rs`, `guard.rs` | what an agent can see | tests, the attack board, the simulator |
| `laicai/src/listen.rs`, `laicai-wire/src/http.rs` | a hand-written HTTP server | tests with hostile clients on real sockets; a fuzzer over every reader (`make fuzz`), run for half an hour and not continuously; two readings by a model that had not written it |

## Questions we would ask

- Can a journal and an archive that do not belong together, or one of
  which is older, be served from without anybody noticing?
- Can an agent make a reviewer's brief say something that is not what
  will be posted?
- Can one agent slow or starve the others through calls that are each
  allowed? It could; [0058](decisions/0058-nobody-at-the-door-keeps-the-others-out.md)
  says what holds it now.
- Can text from a sealed memo reach an agent through an error, a refusal,
  a timing or a count?
- Is there a sentence in [`INVARIANTS.md`](INVARIANTS.md) whose named
  tests would still pass if it were false? That is the finding we would
  learn the most from.

## What is trusted, and not checked

The seeds and whoever holds them; the office file, with its prices and
rates; the machine's clock; the compiler, Kani, cvc5 and the crates in
`Cargo.lock`; that BLAKE3 has no collisions and ed25519 no forgeries. The
[threat model](THREAT_MODEL.md) says what follows from each.
