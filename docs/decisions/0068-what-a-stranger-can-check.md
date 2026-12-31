# 0068: What a stranger can check without taking our word

Status: accepted (2026-12-31), and built. It goes on from
[0018](0018-proofs-are-about-the-code-that-runs.md), which left the gate's
rules and the policy without a proof, and from
[0062](0062-the-matcher-runs-ahead-of-the-ledger.md), whose second thread was
held by random histories alone.

Three claims mattered most and rested on tests: that no policy file lowers the
floor, that the ledger takes what the market calls certain, and that the gate's
arithmetic adds up. Three papers of 2025 and 2026 each say how such a claim is
proved about code that runs.

## Decision

**A policy is proved for every name there could be.** `laicai check-policy
<file> --prove` compiles the file to logic with Cedar's own symbolic compiler
(`cedar-policy-symcc`, after SymCert) and lets the solver cvc5 look for a
request that breaks a promise. The promises are in
`crates/laicai-flow/policies/promises.cedar`. It also says who may do what,
always, never or sometimes, with a request for each answer, and it finds rules
that end in an error for some request. Each request the solver finds is put to
Cedar's ordinary authorizer before it is shown. Requests to post that the gateway cannot make,
such as a server's words marked as trusted or an agent proposing for another client, are left out. Without cvc5 the command fails.

**What the market calls certain is proved to be taken.** The arithmetic of
"certain" moved out of `tandem.rs` into `tandem/certain.rs`, unchanged. Kani
takes any accounts and amounts, 128 bits of each, through one step of an
order at a time, with the ledger's own functions, and shows that every
step is taken and leaves things fit for the next. So by induction it holds for
any number of orders. DeterV splits its proof the same way: what each thread
does is proved alone, and the order between them follows.

**The gate's arithmetic is proved.** The figures of a dividend, a sale and a
call are functions of their own in `gate/rules.rs`. What the gate finds free the
book can reserve, for any account a proposal is booked to.

**A hollow proof fails.** VeruSAGE found that models which write proofs also
cheat at them. Kani calls a proof successful whose assumptions contradict
each other. So each proof says with `kani::cover!` what it means to reach,
`scripts/prove_crate.py` fails one that does not reach it or has an assertion nothing gets
to, and refuses stubs. What a proof assumes, and
that it asserts something, a person still has to read: some only show that nothing
panics. That
holds for the older proofs too. `scripts/prove_gates.py` plants seventeen
defects, three of them in a proof itself, and expects an objection to each.

## What is not proved

- That `tandem.rs`, `gate.rs` and `venue.rs` call these functions at the right
  moment with the right figures. A person read that, and the tests, the
  one-thread market and the simulator hold it.
- That the parts of an order cost no more than the whole, that a key is new,
  and anything about the channel between the two threads.
- What the gate finds free is proved to be there for one leg at a time, and as
  long as no total is too large to count (38 digits). The book refuses it then.
- A sale's share of the cost beyond seven bits, and a split beyond 4,294 units:
  a solver does not finish a 128-bit division.
- Cedar's symbolic compiler and cvc5. The first is proved against a model of
  Cedar in Lean by its authors, the second is taken on trust. A request it finds
  is checked, "there is none" is not.
- That a request reaches Cedar with true facts about who asks. That is
  the gateway's to do.

## What it costs

`cedar-policy-symcc` holds `cedar-policy` at one exact version, so the two are
raised together. It brings its own async runtime, and the binary is 14% larger
(14.7 MB stripped). The solver is not part of laicai and `serve` never
needs it.

CI runs the new proofs only once their crates are in `prove.yml`.

## What was read

SymCert (FMCAD 2026), DeterV (PLOS 2026) and VeruSAGE
([arXiv 2512.18436](https://arxiv.org/abs/2512.18436)), through extracts and
not from cover to cover.

## What would change our minds

A policy that people write and the solver cannot settle in a minute. Then the
check would have to say so and fall back on the table it had.
