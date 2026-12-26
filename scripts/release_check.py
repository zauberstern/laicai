#!/usr/bin/env python3
"""Checks that a version is ready to be tagged, and writes its notes.

    scripts/release_check.py            the version in Cargo.toml
    scripts/release_check.py v0.1.0     and that this tag is that version

The version stands in four places, and a release with three of them right
is a release somebody will report. The notes printed are the changelog's
section for the version, word for word: what a person wrote, not a list
of commits. Only its links are spelled out, to the files as this version
has them, because a release page has no directory to be relative to.
"""

import pathlib
import re
import sys

ROOT = pathlib.Path(__file__).resolve().parent.parent


def main():
    tag = sys.argv[1] if len(sys.argv) > 1 else None
    problems = []

    manifest = (ROOT / "Cargo.toml").read_text()
    version = re.search(r'^version = "([^"]+)"', manifest, re.M).group(1)
    if tag is not None and tag != f"v{version}":
        problems.append(f"the tag is {tag} and Cargo.toml says {version}")

    lock = (ROOT / "Cargo.lock").read_text()
    for name, locked in re.findall(r'name = "(laicai[^"]*)"\nversion = "([^"]+)"', lock):
        if locked != version:
            problems.append(f"Cargo.lock has {name} at {locked}; run cargo check")

    changelog = (ROOT / "CHANGELOG.md").read_text()
    section = re.search(
        rf"^## \[?{re.escape(version)}\]?[^\n]* (\d{{4}}-\d\d-\d\d)\n(.*?)(?=^## |\Z)", changelog, re.M | re.S
    )
    if not section:
        problems.append(f"CHANGELOG.md has no section `## {version}, yyyy-mm-dd`")

    citation = (ROOT / "CITATION.cff").read_text()
    cited = re.search(r"^version: (\S+)", citation, re.M).group(1)
    dated = re.search(r'^date-released: "?([^"\n]+)"?', citation, re.M)
    if cited != version:
        problems.append(f"CITATION.cff says version {cited}")
    if not dated:
        problems.append('CITATION.cff has no line `date-released: "yyyy-mm-dd"`')
    elif section and dated.group(1) != section.group(1):
        problems.append(f"CITATION.cff is dated {dated.group(1)} and the changelog {section.group(1)}")

    if problems:
        sys.exit("not ready to release:\n  " + "\n  ".join(problems))
    at = f"https://github.com/zauberstern/laicai/blob/v{version}/"
    print(re.sub(r"\]\((?!https?:|#)", f"]({at}", section.group(2).strip()))


if __name__ == "__main__":
    main()
