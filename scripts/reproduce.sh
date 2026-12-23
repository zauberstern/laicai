#!/bin/sh
# Builds the release binary twice, from scratch, in two different
# directories, and compares the results byte for byte. A release is only
# worth signing if anyone can rebuild it and get the same file.
#
#   scripts/reproduce.sh            prints the digest, fails if the two differ
#
# The same flags are used by the release workflow, so the digest printed
# here for a tagged commit is the digest of the published binary for the
# same target and toolchain.
set -eu

cd "$(dirname "$0")/.."
. scripts/release-flags.sh

host=$(rustc -vV | sed -n 's/^host: //p')
# The physical path: the compiler resolves links before it writes a path
# down, and a prefix that still has one in it would map nothing.
work=$(cd "$(mktemp -d)" && pwd -P)
trap 'rm -rf "$work"' EXIT

for copy in one two; do
  mkdir "$work/$copy"
  # Tracked files only where there is a repository to ask; the copies sit
  # at different paths, which is the point.
  if git rev-parse --git-dir >/dev/null 2>&1 && [ -n "$(git ls-files | head -1)" ]; then
    git ls-files -z -- Cargo.toml Cargo.lock rust-toolchain.toml crates | tar -cf - --null -T - | tar -xf - -C "$work/$copy"
  else
    cp -R Cargo.toml Cargo.lock rust-toolchain.toml crates "$work/$copy/"
  fi
  (cd "$work/$copy" && RUSTFLAGS=$(release_flags "$work/$copy") cargo build --release --locked --quiet -p laicai --target "$host")
done

digest() { shasum -a 256 "$1" | cut -d' ' -f1; }
one=$(digest "$work/one/target/$host/release/laicai")
two=$(digest "$work/two/target/$host/release/laicai")
if [ "$one" != "$two" ]; then
  trap - EXIT
  echo "not reproducible: $one and $two; both builds are kept under $work" >&2
  exit 1
fi
echo "$one"
