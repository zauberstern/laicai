#!/usr/bin/env python3
"""Plants small defects in a copy of laicai and says which ones nobody catches.

Every `if` that fits on one line is planted twice: once never true, once
always. The copy is built once, with every defect in it and none switched
on; `LAICAI_DEFECT=<number>` switches one on. A test that would let you take
a check out unnoticed is worth less than it looks, and this finds it.

    scripts/defects.py survey             which defects nothing catches
    scripts/defects.py survey file.rs ... the same for those files only
    scripts/defects.py score tests.rs ... what a new test file is worth

`score` wants the crate a test file belongs to in its path:
`crates/laicai-gate/tests/new.rs`. The file must pass on the real code. It
earns one for each defect it catches that the survey says nobody does, and
the crate's defects that are still missed are listed after those. A survey
takes about forty minutes on four cores, a score a few seconds. The skill
`writing-tests-that-catch` says what to do with them.

Everything lives under target/defects. The working tree is not touched.
"""

import argparse
import concurrent.futures
import hashlib
import json
import os
import pathlib
import re
import shutil
import signal
import subprocess
import sys
import time

ROOT = pathlib.Path(__file__).resolve().parent.parent
WORK = pathlib.Path(os.environ.get("LAICAI_DEFECTS_DIR", ROOT / "target/defects"))
TREE = WORK / "tree"
BUILD = WORK / "build"
# The simulator is what does the catching, and core is where the switch is.
UNPLANTED = {"laicai-core", "laicai-sim"}
CORES = os.cpu_count() or 1

# Rust, for the copy only. A test program notes each way each planted `if`
# went, so that a defect is only tried on programs it could change.
SWITCH = """
/// Lets a planted defect decide.
#[doc(hidden)]
pub fn planted(site: usize, honest: bool) -> bool {
    use std::sync::{LazyLock, atomic::{AtomicBool, Ordering}};
    static ON: LazyLock<Option<usize>> =
        LazyLock::new(|| std::env::var("LAICAI_DEFECT").ok()?.parse().ok());
    static NOTES: LazyLock<Option<std::fs::File>> = LazyLock::new(|| {
        let path = std::env::var("LAICAI_NOTES").ok()?;
        std::fs::File::options().append(true).create(true).open(path).ok()
    });
    static SEEN: [AtomicBool; SITES * 2] = [const { AtomicBool::new(false) }; SITES * 2];
    if let Some(mut notes) = NOTES.as_ref()
        && !SEEN[site * 2 + usize::from(honest)].swap(true, Ordering::Relaxed)
    {
        let _ = std::io::Write::write_all(&mut notes, format!("{site} {honest}\\n").as_bytes());
    }
    match *ON {
        Some(on) if on / 2 == site => on % 2 == 1,
        _ => honest,
    }
}
"""


def copy_tree():
    """The files git knows of, as they stand in the working tree."""
    listed = subprocess.run(
        ["git", "ls-files", "-z", "--cached", "--others", "--exclude-standard"],
        cwd=ROOT, capture_output=True, check=True).stdout.decode()
    if TREE.exists():
        shutil.rmtree(TREE)
    for name in filter(None, listed.split("\0")):
        if (ROOT / name).is_file():
            (TREE / name).parent.mkdir(parents=True, exist_ok=True)
            shutil.copy2(ROOT / name, TREE / name)


def plant():
    """Hands every one-line `if` in the copy to the switch. Returns the sites."""
    sites = []
    for path in sorted((TREE / "crates").glob("*/src/**/*.rs")):
        crate = path.relative_to(TREE / "crates").parts[0]
        if crate in UNPLANTED or path.name == "proofs.rs":
            continue
        lines, const = path.read_text().split("\n"), False
        for at, line in enumerate(lines):
            if "#[cfg(test)]" in line:
                break
            if re.search(r"\bfn \w+", line):
                const = "const fn" in line
            found = re.match(r"^(\s*(?:\} else )?if )(.+)( \{)$", line)
            if not found or const or re.search(r"\blet\b|//", found[2]):
                continue
            # A condition that goes on in the next line only looks like one that fits.
            if found[2].count("(") != found[2].count(")"):
                continue
            sites.append({"file": str(path.relative_to(TREE)), "line": at + 1, "condition": found[2]})
            lines[at] = f"{found[1]}laicai_core::planted({len(sites) - 1}, {found[2]}){found[3]}"
        path.write_text("\n".join(lines))
    core = TREE / "crates/laicai-core/src/lib.rs"
    core.write_text(core.read_text() + SWITCH.replace("SITES", str(len(sites))))
    # Optimised, because every program is run many times. A panic must end a
    # test and not the program, and nobody waits for the linker.
    manifest = TREE / "Cargo.toml"
    text = manifest.read_text().replace('panic = "abort"', 'panic = "unwind"')
    manifest.write_text(text.replace('lto = "thin"', "lto = false").replace("codegen-units = 1", "codegen-units = 16"))
    return sites


def build(*only):
    """Builds the test programs, or those `only` names. Returns {path: folder to run in}."""
    done = subprocess.run(
        ["cargo", "test", "--release", "--no-run", "--message-format=json", *(only or ["--workspace"])],
        cwd=TREE, env={**os.environ, "CARGO_TARGET_DIR": str(BUILD)}, capture_output=True, text=True)
    if done.returncode:
        said = [json.loads(line) for line in done.stdout.splitlines() if line.startswith("{")]
        errors = [m["message"]["rendered"] for m in said
                  if m.get("reason") == "compiler-message" and m["message"]["level"] == "error"]
        raise SystemExit("does not build:\n" + ("".join(errors) or done.stderr[-2000:]))
    programs = {}
    for line in done.stdout.splitlines():
        message = json.loads(line)
        if message.get("reason") == "compiler-artifact" and message["profile"]["test"] and message["executable"]:
            programs[message["executable"]] = str(pathlib.Path(message["manifest_path"]).parent)
    return programs


def run(program, folder, limit, **env):
    """Runs one test program. Returns whether it passed, the seconds, and the tests that failed."""
    began = time.monotonic()
    child = subprocess.Popen(
        ["bash", "-c", 'ulimit -v 8000000; exec "$0" --test-threads 1', program], cwd=folder,
        env={**os.environ, "CARGO_MANIFEST_DIR": folder, "PROPTEST_DISABLE_FAILURE_PERSISTENCE": "1",
             "PROPTEST_RNG_SEED": "1", **env},
        stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True, errors="replace", start_new_session=True)
    try:
        said, _ = child.communicate(timeout=limit)
    except subprocess.TimeoutExpired:
        os.killpg(child.pid, signal.SIGKILL)
        child.communicate()
        return False, time.monotonic() - began, ["(never ended)"]
    failed = re.findall(r"^test (\S+) .*FAILED$", said, re.M)
    return child.returncode == 0, time.monotonic() - began, failed or ["(died)"] * (child.returncode != 0)


def notes_of(program, folder, limit=600):
    """What a test program does with no defect: does it pass, how long, which ways each `if` goes."""
    notes = WORK / "notes" / pathlib.Path(program).name
    notes.parent.mkdir(exist_ok=True)
    notes.unlink(missing_ok=True)
    passed, took, failed = run(program, folder, limit, LAICAI_NOTES=str(notes))
    ways = {tuple(line.split()) for line in notes.read_text().splitlines()} if notes.exists() else set()
    # Never true changes something only where it was true once; always, where false.
    reach = {2 * int(site) + (honest == "false") for site, honest in ways}
    return {"folder": folder, "passed": passed, "took": took, "failed": failed, "reach": reach}


def catch(defect, programs):
    """The first program, quickest first, that fails with the defect in."""
    for program, known in sorted(programs.items(), key=lambda p: p[1]["took"]):
        if defect in known["reach"]:
            passed, _, failed = run(program, known["folder"], max(20, 8 * known["took"]), LAICAI_DEFECT=str(defect))
            if not passed:
                return [re.sub(r"-[0-9a-f]+$", "", pathlib.Path(program).name), *failed]
    return None


def catches(defects, programs):
    """What catches each defect. Every catch must happen twice, the second time alone:
    a test that keeps its files in one fixed place fails when four of it run, whatever the defect."""
    with concurrent.futures.ThreadPoolExecutor(CORES) as pool:
        answers = list(pool.map(lambda d: catch(d, programs), defects))
    return {d: again for d, a in zip(defects, answers) if a and (again := catch(d, programs))}


def sources(tree):
    """A digest of the code a crate's tests are tests of."""
    sha = hashlib.sha256()
    for path in sorted((tree / "crates").glob("*/src/**/*.rs")):
        sha.update(str(path.relative_to(tree)).encode() + b"\0" + path.read_bytes())
    return sha.hexdigest()


def describe(sites, defect):
    site = sites[defect // 2]
    return f"{site['file']}:{site['line']}: `{site['condition']}` {'always' if defect % 2 else 'never'} true"


def survey(files):
    here = {str(pathlib.Path(f).resolve().relative_to(ROOT)) for f in files}
    if lost := sorted(f for f in here if not (ROOT / f).is_file()):
        raise SystemExit("no such file: " + ", ".join(lost))
    WORK.mkdir(parents=True, exist_ok=True)
    copy_tree()
    code = sources(TREE)
    sites = plant()
    if lost := sorted(here - {site["file"] for site in sites}):
        raise SystemExit("no defect fits into " + ", ".join(lost))
    programs = build()
    # What is built now, for whoever switches a defect on without this script.
    (WORK / "sites.json").write_text(json.dumps({"code": code, "sites": sites}))
    print(f"{2 * len(sites)} defects at {len(sites)} places, {len(programs)} test programs", flush=True)
    with concurrent.futures.ThreadPoolExecutor(CORES) as pool:
        known = dict(zip(programs, pool.map(notes_of, programs, programs.values())))
        broken = [name for name, k in known.items() if not k["passed"]]
        if broken:
            raise SystemExit("fails before any defect is in: " + ", ".join(broken))
        defects = [d for d in range(2 * len(sites)) if not here or sites[d // 2]["file"] in here]
        reached = set().union(*(k["reach"] for k in known.values()))
    caught = catches(defects, known)
    missed = [d for d in defects if d not in caught]
    result = {"code": code, "sites": sites, "caught": caught, "missed": missed, "reached": sorted(reached)}
    # `score` wants to know of every defect, so what is asked of a few files is kept apart.
    (WORK / ("some.json" if files else "survey.json")).write_text(json.dumps(result, indent=1))
    for defect in missed:
        print(describe(sites, defect) + ("" if defect in reached else "  (it never goes the other way in a test)"))
    print(f"{len(defects) - len(missed)} caught, {len(missed)} missed")


def score(files):
    if not (WORK / "survey.json").exists():
        raise SystemExit("run the survey first")
    known = json.loads((WORK / "survey.json").read_text())
    if sources(ROOT) != known["code"]:
        raise SystemExit("the code has changed since the survey: run it again")
    total, crates = set(), set()
    for file in map(pathlib.Path, files):
        crate = next((part for part in file.resolve().parts[::-1] if part.startswith("laicai-")), None)
        if not crate or not (TREE / "crates" / crate).is_dir():
            raise SystemExit(f"{file}: which crate is it a test of?")
        shutil.copyfile(file, TREE / "crates" / crate / "tests" / file.name)
        try:
            (program, folder), = build("-p", crate, "--test", file.stem).items()
            alone = notes_of(program, folder, 60)
            if not alone["passed"]:
                raise SystemExit(f"{file}: fails on the real code: {', '.join(alone['failed'])}")
            new = catches(known["missed"], {program: alone})
        finally:
            (TREE / "crates" / crate / "tests" / file.name).unlink()
        for defect, (_, *tests) in new.items():
            print(f"+1  {describe(known['sites'], defect)}  ({', '.join(tests)})")
        total |= set(new)
        crates.add(f"crates/{crate}/")
    for defect in known["missed"]:
        site = known["sites"][defect // 2]
        if defect not in total and site["file"].startswith(tuple(crates)):
            print("    " + describe(known["sites"], defect))
    print(f"{len(total)} newly caught")
    return total


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("what", choices=["survey", "score"])
    parser.add_argument("files", nargs="*")
    asked = parser.parse_args()
    if asked.what == "survey":
        survey(asked.files)
    elif asked.files:
        sys.exit(0 if score(asked.files) else 1)
    else:
        parser.error("score what?")
