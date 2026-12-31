#!/usr/bin/env python3
"""Proves the proofs can fail.

A proof about code nobody could break is a proof about nothing. Each check
here plants a defect in a copy of the tree, runs the one proof that should
object, and expects it to. The tree you are working in is not touched.

    scripts/prove_gates.py                all of them
    scripts/prove_gates.py laicai-gate    those of one crate

Needs Kani; see scripts/prove.sh.
"""

import pathlib
import shutil
import subprocess
import sys
import tempfile

ROOT = pathlib.Path(__file__).resolve().parent.parent

# (what is broken, crate, file, the code, what it becomes, the proof)
DEFECTS = [
    ("a settlement credits more than it debits", "laicai-book", "src/book/moving.rs",
     "cr.credits_posted = grow(cr.credits_posted, settled)?",
     "cr.credits_posted = grow(cr.credits_posted, held)?",
     "settling_moves_what_was_settled_and_frees_the_rest"),
    ("exactly half always rounds down", "laicai-core", "src/money.rs",
     "r < rest || (r == rest && q % 2 == 0)",
     "r <= rest",
     "rounding_goes_where_it_says"),
    ("a lapsed reservation posts what it held", "laicai-book", "src/book/moving.rs",
     "    cr.credits_pending -= held;\n",
     "    cr.credits_pending -= held;\n    cr.credits_posted += held;\n",
     "a_reservation_can_always_be_released"),
    ("leftover units go to the last parts and not the largest remainders", "laicai-core", "src/money.rs",
     "remainders.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));",
     "remainders.reverse();",
     "leftovers_between_two_all_go_out"),
    ("the last leaf of a lopsided tree is joined on the wrong side", "laicai-seal", "src/tree.rs",
     "if f & 1 == 1 || f == s {\n            r = node(p, &r);",
     "if f & 1 == 1 {\n            r = node(p, &r);",
     "inclusion_is_sound_for_3"),
    ("the old root is not followed up the tree", "laicai-seal", "src/tree.rs",
     "            fr = node(c, &fr);\n",
     "",
     "consistency_is_sound_for_4"),
    ("whoever comes first in line now still stands behind the one that traded", "laicai-market", "src/orders.rs",
     "                facing.front.first = behind;\n                self.slab[behind as usize].ahead = NONE;\n",
     "                facing.front.first = behind;\n",
     "a_buyer_meets_the_best_and_then_the_first_of_2_beside_a_free_place"),
    ("when the last in line is cancelled its price loses the end of the line", "laicai-market", "src/orders.rs",
     "level.last = ahead;",
     "level.last = behind;",
     "a_cancel_moves_nobody_else_of_2"),
    ("an order put back goes behind those that came after it", "laicai-market", "src/orders.rs",
     "self.slab[ahead as usize].order.number > order.number {",
     "self.slab[ahead as usize].order.number < order.number {",
     "an_order_put_back_stands_by_its_number_among_1_beside_a_free_place"),
    ("of an order that traded in part all of it waits, and not what is left", "laicai-market", "src/orders.rs",
     "!self.taken(order.number) {\n            self.insert(Order {\n                quantity: plan.rests,\n                ..*order",
     "!self.taken(order.number) {\n            self.insert(Order {\n                quantity: order.quantity,\n                ..*order",
     "a_planned_rest_of_a_buyer_is_done_among_0_beside_a_free_place"),
    ("an order for nothing is taken", "laicai-market", "src/orders.rs",
     "        if order.quantity == 0 {\n            return Err(Refused::NoQuantity);\n        }\n        if order.price == 0 {\n            return Err(Refused::NoPrice);\n        }\n        if self.taken(order.number) {\n            return Err(Refused::NumberTaken);\n        }\n        self.insert(order);",
     "        if self.taken(order.number) {\n            return Err(Refused::NumberTaken);\n        }\n        self.insert(order);",
     "who_asks_for_nothing_or_names_no_price_is_refused"),
    ("of two leaves one is not looked at, and the proof says what it was", "laicai-seal", "src/tree.rs",
     "join(right, start + k, size - k, proof, node)?",
     "join(&right[right.len().min(1)..], start + k, size - k, proof, node)?",
     "joined_is_sound_for_neighbours"),
    ("a sale at a loss gives back all it cost", "laicai-gate", "src/gate/rules.rs",
     "cost_back: released.min(net)",
     "cost_back: released",
     "a_sale_accounts_for_every_cent"),
    ("a dividend forgets the tax in what it pays out", "laicai-gate", "src/gate/rules.rs",
     "Ok((gross - withheld, withheld))",
     "Ok((gross, withheld))",
     "a_dividends_legs_are_its_gross"),
    ("what is reserved already counts as free", "laicai-gate", "src/gate/rules.rs",
     "account.debits_posted.saturating_add(account.debits_pending)",
     "account.debits_posted",
     "what_the_gate_finds_free_the_book_reserves"),
    ("an amount of less than nothing is taken", "laicai-gate", "src/gate/rules.rs",
     "    if amount <= 0 {",
     "    if amount == 0 {",
     "what_is_not_there_is_not_taken"),
    ("a trader's money is spent and still there", "laicai-market", "src/tandem/certain.rs",
     "self.0 = left.unwrap_or(self.0);",
     "self.0 = left.map_or(self.0, |_| self.0);",
     "a_certain_order_is_set_aside"),
    ("an order is counted at half of what it may move", "laicai-market", "src/tandem/certain.rs",
     "cash.saturating_add(units).saturating_mul(4)",
     "cash.saturating_add(units) / 2",
     "a_certain_order_is_set_aside"),
    ("orders are counted again after one that was too large", "laicai-market",
     "src/tandem/certain.rs",
     "self.0 = left.unwrap_or(0);",
     "self.0 = left.unwrap_or(self.0);",
     "a_certain_order_is_set_aside"),
    ("an order given up frees more than it held", "laicai-market", "src/tandem/certain.rs",
     "self.0 = self.0.saturating_add(held);",
     "self.0 = self.0.saturating_add(held).saturating_add(held);",
     "giving_up_is_taken_and_frees_what_was_held"),
    # The proof itself: Kani calls each of these successful.
    ("a proof whose assumptions contradict each other", "laicai-gate", "src/gate/proofs.rs",
     "kani::assume(cost >= 0 && net > 0);",
     "kani::assume(cost >= 0 && net > 0 && net < 0);",
     "a_sale_accounts_for_every_cent"),
    ("a proof that says nothing of what it reaches", "laicai-gate", "src/gate/proofs.rs",
     '    kani::cover!(sold > held);\n',
     "",
     "the_last_unit_takes_the_last_cent"),
    ("a proof that assumes what cannot be after saying what it reaches", "laicai-gate", "src/gate/proofs.rs",
     '    kani::cover!(sold > held);\n',
     '    kani::cover!(sold > held);\n    let no = |c: i128| kani::assume(c < 0 && c > 0);\n    no(cost);\n    assert!(cost == 1);\n',
     "the_last_unit_takes_the_last_cent"),
]

# What Kani says of a proof that fails, and scripts/prove_crate.py of a hollow one.
# Not any failure will do: a defect that does not compile was
# not caught, nor was one a proof had no memory for.
OBJECTIONS = ("VERIFICATION:- FAILED", "things it says it does", "does not say what it reaches", "never gets to an assertion")


def main():
    # Only the crates named, or all of them.
    chosen = [d for d in DEFECTS if len(sys.argv) == 1 or d[1] in sys.argv[1:]]
    survived = 0
    with tempfile.TemporaryDirectory() as scratch:
        tree = pathlib.Path(scratch) / "laicai"
        tree.mkdir()
        for name in ("Cargo.toml", "Cargo.lock"):
            shutil.copy(ROOT / name, tree / name)
        for name in ("crates", "scripts"):
            shutil.copytree(ROOT / name, tree / name)
        for what, crate, file, code, broken, proof in chosen:
            path = tree / "crates" / crate / file
            original = path.read_text()
            if original.count(code) != 1:
                sys.exit(f"{file}: expected exactly one {code!r}; the code moved, update scripts/prove_gates.py")
            path.write_text(original.replace(code, broken))
            done = subprocess.run(
                ["scripts/prove_crate.py", crate, proof],
                cwd=tree, capture_output=True, text=True,
            )
            path.write_text(original)
            said = done.stdout + done.stderr
            caught = (done.returncode != 0 and "out of memory" not in said
                      and any(words in said for words in OBJECTIONS))
            survived += not caught
            print(f"  {'ok  ' if caught else 'FAIL'}  {what}: {proof}", flush=True)
            if not caught:
                print(done.stdout[-2000:], done.stderr[-2000:], file=sys.stderr)
    if survived:
        sys.exit(f"{survived} defect(s) went unnoticed")
    print("every proof tried can fail")


if __name__ == "__main__":
    main()
