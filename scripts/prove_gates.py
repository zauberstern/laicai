#!/usr/bin/env python3
"""Proves the proofs can fail.

A proof about code nobody could break is a proof about nothing. Each check
here plants a defect in a copy of the tree, runs the one proof that should
object, and expects it to. The tree you are working in is not touched.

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
]


def main():
    survived = 0
    with tempfile.TemporaryDirectory() as scratch:
        tree = pathlib.Path(scratch) / "laicai"
        tree.mkdir()
        for name in ("Cargo.toml", "Cargo.lock"):
            shutil.copy(ROOT / name, tree / name)
        shutil.copytree(ROOT / "crates", tree / "crates")
        for what, crate, file, code, broken, proof in DEFECTS:
            path = tree / "crates" / crate / file
            original = path.read_text()
            if original.count(code) != 1:
                sys.exit(f"{file}: expected exactly one {code!r}; the code moved, update scripts/prove_gates.py")
            path.write_text(original.replace(code, broken))
            done = subprocess.run(
                ["cargo", "kani", "-p", crate, "--harness", proof, "--output-format", "terse"],
                cwd=tree, capture_output=True, text=True,
            )
            path.write_text(original)
            # Not any failure will do: a defect that does not compile was
            # not caught by the proof, nor was one it had no memory for.
            caught = (done.returncode != 0 and "VERIFICATION:- FAILED" in done.stdout
                      and "out of memory" not in done.stdout)
            survived += not caught
            print(f"  {'ok  ' if caught else 'FAIL'}  {what}: {proof}", flush=True)
            if not caught:
                print(done.stdout[-2000:], done.stderr[-2000:], file=sys.stderr)
    if survived:
        sys.exit(f"{survived} defect(s) went unnoticed")
    print("every proof tried can fail")


if __name__ == "__main__":
    main()
