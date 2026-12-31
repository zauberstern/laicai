#!/usr/bin/env python3
"""Proves that the tests notice a log that lies, a trial that counts and a
reviewer who is told less.

Each defect is planted alone in a copy of the tree, and the tests named beside
it have to fail there. The tree you are working in is not touched. About forty
minutes, nearly all of it building; numbers after the command try only those.

    scripts/stranger_gates.py [number ...]
"""

import os
import pathlib
import shutil
import subprocess
import sys
import tempfile

ROOT = pathlib.Path(__file__).resolve().parent.parent
WIRE = "crates/laicai-wire/src/"
SEAL = "crates/laicai-seal/src/"
GATE = "crates/laicai-gate/src/gate/"
SIM = "laicai-sim"

# (what is broken, file, the code, what it becomes, package, tests)
DEFECTS = [
    # What the log says about itself.
    ("an answer that is left out of the next one's entry", WIRE + "gateway/log.rs",
     "let earlier = self.log.latest(&key).or_else(unsalted);",
     "let earlier = self.log.latest(&key).or_else(unsalted).filter(|at| at % 7 != 3);",
     SIM, ["trail", "sim"]),
    ("the answers an older version logged are forgotten", WIRE + "gateway/log.rs",
     "let earlier = self.log.latest(&key).or_else(unsalted);",
     "let earlier = self.log.latest(&key).or_else(|| unsalted().filter(|_| false));",
     SIM, ["trail"]),
    ("the salt of an entry can be worked out from its place", WIRE + "guard.rs",
     "let parts = [&secret[..], &cell.0.to_le_bytes(), &index.to_le_bytes()];",
     "let parts = [&secret[..0], &cell.0.to_le_bytes(), &index.to_le_bytes()];",
     SIM, ["trail", "doors", "wire", "servers"]),
    ("two clients' questions are filed under one salt", WIRE + "guard.rs",
     "salt(secret, cell, u64::MAX)", "salt(secret, CellId(cell.0 & 0), u64::MAX)",
     SIM, ["trail", "doors", "wire"]),
    ("a log is gone on with under another secret", WIRE + "gateway/log.rs",
     "if under != guard::client_salt(&self.pseudonyms, cell) {",
     "if under.is_empty() {", SIM, ["trail", "restart", "history", "wire"]),
    ("a call that a crash cut short is not said to be", WIRE + "gateway/log.rs",
     "if let Some((cell, began)) = trail::cut_short(archive) {",
     "if let Some((cell, began)) = trail::cut_short(archive).filter(|_| false) {",
     SIM, ["crash", "trail"]),
    ("a decision does not say what it decides on", WIRE + "gateway/review.rs",
     "        self.flow = flow;\n", "        self.flow = flow.filter(|_| false);\n",
     SIM, ["trail", "sim"]),
    # What reads the log.
    ("a second decision on one proposal is not noticed", WIRE + "trail/flows.rs",
     "self.settled.extend(id.filter(|_| settles(event)))", "self.settled.extend(id.filter(|_| false))",
     SIM, ["trail"]),
    ("a start does not see that the one before failed to log what it cut", WIRE + "gateway/log.rs",
     "self.unvouched = trail::settled_unvouched(archive);", "self.unvouched = false;",
     SIM, ["crash"]),
    ("a plan may say it was made of other steps", WIRE + "trail/flows.rs",
     "!self.refused && *tool == self.tool && fits(tool, written, &self.arguments())",
     "!self.refused && *tool == self.tool && (true || fits(tool, written, &self.arguments()))",
     SIM, ["trail"]),
    ("sources added to a booking may stand before the agent's", WIRE + "trail/flows.rs",
     "written.len() <= asked.len() && both.all(|(w, a)| fits(&Value::Null, w, a))",
     "written.len() <= asked.len() && both.all(|(w, _)| fits(&Value::Null, w, w))",
     SIM, ["trail"]),
    ("a call goes out that nobody let go", WIRE + "trail/flows.rs",
     "if held.is_some_and(|held| !self.let_go.contains(&held)) {",
     "if held.is_some_and(|held| !self.let_go.contains(&held) && false) {",
     SIM, ["trail", "servers"]),
    ("the entry of one person passes in the call of another", WIRE + "trail/flows.rs",
     '&& (*of != cell || event["agent"] != **agent)', '&& *of != cell && event["agent"] != **agent',
     SIM, ["trail"]),
    ("a question may be filed under a second secret", WIRE + "trail.rs",
     "if *salts.entry(cell).or_insert_with(|| salt.clone()) != salt {",
     "if *salts.entry(cell).or_insert_with(|| salt.clone()) != salt && false {",
     SIM, ["trail"]),
    ("a log may end with a question", WIRE + "trail.rs",
     "if says && owed.is_some() {", "if says && owed.is_some() && false {", SIM, ["trail"]),
    # A history.
    ("a history with a hole in it", WIRE + "trail.rs",
     "if asked.begins != Begins::After(last.entry) {",
     "if asked.begins == Begins::First {", SIM, ["trail"]),
    ("a history that answers two questions", WIRE + "trail.rs",
     "if !before.same_question(&asked) {", "if before.cell != asked.cell {", SIM, ["trail"]),
    ("a history that stops before the last answer", SEAL + "together.rs",
     "        self.fresh\n            .verify(key, *latest, &head.fresh)\n            .map_err(ReceiptError::Freshness)\n",
     "        let _ = self.fresh.verify(key, *latest, &head.fresh);\n        Ok(())\n",
     SIM, ["trail"]),
    ("a history of a head that nobody signed", SEAL + "together.rs",
     "if !self.head.verify(notary) {", "if !self.head.verify(notary) && false {", SIM, ["trail"]),
    ("one proof for many leaves with hashes left over", SEAL + "tree.rs",
     "    let root = join(leaves, 0, size, &mut proof, node)?;\n    if proof.next().is_some() {",
     "    let root = join(leaves, 0, size, &mut proof, node)?;\n    if proof.next().is_some() && false {",
     "laicai-seal", ["seal", "edges", "total"]),
    ("one proof for leaves that are out of order", SEAL + "tree.rs",
     "        if at < next || at >= size {", "        if at >= size {",
     "laicai-seal", ["seal", "edges", "total"]),
    # A trial.
    ("a trial that counts what waits for approval", GATE + "trial.rs",
     "            leg.flags.pending = false;\n", "", SIM, ["what_if"]),
    ("a trial that the gate has no say in", WIRE + "gateway/what_if.rs",
     "Err(NotTried::Refused(why)) => (\"refused\", said(why.findings)),",
     "Err(NotTried::Refused(why)) => (\"would_pass\", said(why.findings)),", SIM, ["what_if"]),
    ("a trial that goes on after a booking was refused", WIRE + "gateway/what_if.rs",
     "            if refused {\n", "            if refused && false {\n", SIM, ["what_if"]),
    ("a trial that keeps quiet about what else waits", WIRE + "gateway/what_if.rs",
     '"others_wait": others_wait,', '"others_wait": others_wait && false,', SIM, ["what_if"]),
    ("a trial that measures the guidelines as they are now", WIRE + "gateway/what_if.rs",
     "&through(now), &through(then)", "&through(now), &through(now)", SIM, ["what_if"]),
    ("a figure of a trial that verify_claims does not know", WIRE + "gateway/what_if.rs",
     "        self.session.facts.dated(When::Now, figures.map(Fact::from));\n", "", SIM, ["what_if"]),
    # Whose words shaped it.
    ("a reviewer is not told which document it was", WIRE + "gateway/proposing.rs",
     "            shaped_by.insert(self.written(grounding.document));\n", "",
     SIM, ["wire", "inbox", "restart"]),
    ("a plan does not say what it read", WIRE + "gateway/plan.rs",
     "cite(&mut arguments, &documents).map_err(within)?;",
     "cite(&mut arguments, &BTreeSet::new()).map_err(within)?;", SIM, ["wire", "doors", "inbox"]),
    ("a server's name is lost at a restart", WIRE + "gateway/restart.rs",
     'self.heard(agent, event["tool"].as_str().unwrap_or_default());', "let _ = agent;",
     SIM, ["servers", "restart"]),
    ("a sealed figure shows in what a plan is refused for", WIRE + "gateway/plan.rs",
     "            if sealed {\n                unfigured(&mut shown);\n            }\n",
     "            if sealed && false {\n                unfigured(&mut shown);\n            }\n",
     SIM, ["doors", "wire"]),
    ("what is left tells what waits", WIRE + "gateway/proposing.rs",
     "        if sealed {\n            describe_no_rest(findings)",
     "        if sealed && false {\n            describe_no_rest(findings)", SIM, ["inbox"]),
    ("a bank's movement is booked again from a source", WIRE + "gateway/proposing.rs",
     "Reported::Refused(why) => return Ok(Err(vec![why])),", "Reported::Refused(_) => {}",
     SIM, ["inbox"]),
]


def main():
    chosen = [int(n) for n in sys.argv[1:]] or range(1, len(DEFECTS) + 1)
    missed = 0
    with tempfile.TemporaryDirectory() as scratch:
        tree = pathlib.Path(scratch) / "laicai"
        tree.mkdir()
        for name in ("Cargo.toml", "Cargo.lock"):
            shutil.copy(ROOT / name, tree / name)
        for name in ("crates", "examples", "policies"):
            if (ROOT / name).exists():
                shutil.copytree(ROOT / name, tree / name)
        for what, file, code, *_ in DEFECTS:
            if (tree / file).read_text().count(code) != 1:
                sys.exit(f"{what}: expected exactly one {code!r} in {file}; the code moved, "
                         "update scripts/stranger_gates.py")

        def tests(package, names, *more):
            named = [word for name in names for word in ("--test", name)]
            return subprocess.run(
                ["cargo", "test", "--locked", "--no-fail-fast", "-p", package, *named, *more],
                cwd=tree, capture_output=True, text=True,
                env={"CARGO_PROFILE_DEV_DEBUG": "0", **os.environ})

        for number in chosen:
            what, file, code, broken, package, names = DEFECTS[number - 1]
            path = tree / file
            original = path.read_text()
            path.write_text(original.replace(code, broken))
            # A defect that does not compile is not one that a test caught.
            built = tests(package, names, "--no-run")
            if built.returncode:
                sys.exit(f"{number} {what}: does not build\n{built.stderr[-3000:]}")
            done = tests(package, names)
            path.write_text(original)
            failed = [line.split()[1] for line in done.stdout.splitlines()
                      if line.startswith("test ") and line.endswith("... FAILED")]
            missed += not failed
            print(f"  {'ok  ' if failed else 'FAIL'}  {number:2} {what}: "
                  f"{', '.join(failed[:3]) or 'nothing noticed'}", flush=True)
    if missed:
        sys.exit(f"{missed} defect(s) went unnoticed")
    print("every defect was noticed")


if __name__ == "__main__":
    main()
