#!/usr/bin/env python3
"""Proves each gate fails when it should.

A gate that cannot fail is not a gate, it is a decoration. Each check here
plants a defect, expects the gate to object, and takes the defect out again,
also when interrupted. Run it on a tree you are not in the middle of editing.
"""

import contextlib
import json
import pathlib
import subprocess
import sys

ROOT = pathlib.Path(__file__).resolve().parent.parent
failures = 0


def run(*cmd):
    return subprocess.run(cmd, cwd=ROOT, capture_output=True, text=True)


def expect(what, should_pass, passed):
    global failures
    ok = passed == should_pass
    failures += not ok
    print(f"  {'ok  ' if ok else 'FAIL'}  {what}")


def clippy_is_silent():
    done = run("cargo", "clippy", "--workspace", "--all-targets", "--quiet")
    return done.returncode == 0 and not done.stderr.strip()


def sim_passes():
    return run("cargo", "run", "--quiet", "--release", "-p", "laicai", "--", "sim", "--seeds", "8").returncode == 0


@contextlib.contextmanager
def planted(path, text):
    """A file that exists only inside the block."""
    path.write_text(text)
    try:
        yield
    finally:
        path.unlink()


@contextlib.contextmanager
def without(path, needle):
    """A source file with one line of logic taken out, put back afterwards."""
    original = path.read_text()
    if original.count(needle) != 1:
        sys.exit(f"{path.name}: expected exactly one {needle!r}; the rule moved, update scripts/gates.py")
    path.write_text(original.replace(needle, ""))
    try:
        yield
    finally:
        path.write_text(original)


print("No floats")
expect("the clean tree passes", True, clippy_is_silent())
float_test = """#[test]
fn a_tenth_and_a_fifth() {
    let cents = 0.1 + 0.2;
    assert!(cents > 0.0);
}
"""
with planted(ROOT / "crates/laicai-book/tests/gate_plant.rs", float_test):
    expect("float arithmetic in a test is rejected", False, clippy_is_silent())

print("Crate edges")
expect("the real dependency graph passes", True, run("python3", "scripts/arch.py").returncode == 0)
metadata = json.loads(run("cargo", "metadata", "--format-version", "1", "--no-deps").stdout)
for package in metadata["packages"]:
    if package["name"] == "laicai-lens":
        package["dependencies"].append({"name": "laicai-book", "kind": None})
with planted(ROOT / "target/gate-metadata.json", json.dumps(metadata)):
    doctored = run("python3", "scripts/arch.py", "target/gate-metadata.json")
    expect("the lens reaching into the book is rejected", False, doctored.returncode == 0)

print("The simulator")
expect("eight seeds pass on the real rules", True, sim_passes())
# Forget the rule that a dividend from a taxed security must show its tax.
rule = "self.findings.push(Finding::WithholdingMissing { expected });"
with without(ROOT / "crates/laicai-gate/src/gate.rs", rule):
    expect("a missing accounting rule is caught within eight seeds", False, sim_passes())

print("The attack board")
attacks = ("cargo", "run", "--quiet", "--release", "-p", "laicai", "--", "attacks")
expect("every attack is stopped", True, run(*attacks).returncode == 0)
# Let a figure be backed by a fact of any kind, as it once was.
kind = "t.wants.agrees(f.kind) && "
with without(ROOT / "crates/laicai-seal/src/claims.rs", kind):
    expect("a figure in the wrong currency gets through without the kind check", False, run(*attacks).returncode == 0)
# Show a vendor's tool for its name alone, whatever it now says.
pin = " if *approved == pin(&tool)"
with without(ROOT / "crates/laicai-wire/src/proxy.rs", pin):
    expect("a rewritten tool description gets through without the pin check", False, run(*attacks).returncode == 0)

print("The recheck")
proof = ("cargo", "test", "--quiet", "-p", "laicai-proof")
expect("the clean crate passes", True, run(*proof).returncode == 0)
# Believe a pack that leaves out one of the client's banks.
missed = """    if let Some((keeper, account)) = register.difference(&inputs.statements).next() {
        return Err(Refused::MissingStatement(format!(
            "{client} lists account {account} at {keeper}, and there is no statement for it"
        )));
    }
"""
with without(ROOT / "crates/laicai-proof/src/recheck.rs", missed):
    expect("a left-out bank goes unnoticed without the register check", False, run(*proof).returncode == 0)

print()
if failures:
    sys.exit(f"{failures} gate(s) cannot fail")
print("every gate can fail")
