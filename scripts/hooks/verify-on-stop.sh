#!/usr/bin/env bash
# Stop: before an agent hands back, the fast gates must pass on everything
# the branch changes, committed or not. Exit 2 sends the failure back to
# the agent to fix. A tree that has passed is not checked again.
set -uo pipefail

input=$(cat)
[ "$(printf '%s' "$input" | jq -r '.stop_hook_active // false')" = "true" ] && exit 0
# Where the agent is working, which may be a worktree of the project.
at=$(printf '%s' "$input" | jq -r '.cwd // empty')
root=$(git -C "${at:-.}" rev-parse --show-toplevel 2>/dev/null)
[ -f "$root/scripts/hooks/verify-on-stop.sh" ] || root="${CLAUDE_PROJECT_DIR:-$(cd "$(dirname "$0")/../.." && pwd)}"
cd "$root" || exit 0
fail() { echo "$1" >&2; exit 2; }

# The working tree as one git tree, new files included, by way of a
# throwaway index so that nothing the agent has staged is disturbed.
index=$(mktemp)
trap 'rm -f "$index"' EXIT
cp -p "$(git rev-parse --git-path index)" "$index" 2>/dev/null
tree=$(GIT_INDEX_FILE="$index" git add -A 2>/dev/null && GIT_INDEX_FILE="$index" git write-tree) || exit 0
base=$(git merge-base HEAD origin/main 2>/dev/null || echo HEAD)

git diff --name-only "$base" "$tree" | grep -Eq '^(crates/|Cargo\.)' || exit 0
passed=target/verify-on-stop.passed
[ "$(cat "$passed" 2>/dev/null)" = "$tree" ] && exit 0

# A lint is answered by fixing the code, not by switching the lint off.
if git diff -U0 "$base" "$tree" -- crates | grep -Eq '^\+.*#!?\[(cfg_attr\(.*)?(allow|expect)\('; then
  fail "A lint was switched off with allow or expect. Remove it and fix what the lint found. If the lint is wrong here, say so and let a person decide."
fi

out=$(cargo fmt --all --check 2>&1) || fail "cargo fmt --check:
$(printf '%s\n' "$out" | tail -30)"
out=$(python3 scripts/arch.py 2>&1) || fail "Crate dependencies left the design:
$out"
out=$(cargo clippy --workspace --all-targets --quiet 2>&1)
[ -n "$out" ] && fail "cargo clippy:
$(printf '%s\n' "$out" | tail -60)"
mkdir -p target && printf '%s\n' "$tree" > "$passed"
exit 0
