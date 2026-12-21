#!/usr/bin/env bash
# Stop: before an agent hands back, the fast gates must pass. Exit 2 sends
# the failure back to the agent to fix.
set -uo pipefail

input=$(cat)
[ "$(printf '%s' "$input" | jq -r '.stop_hook_active // false')" = "true" ] && exit 0
root="${CLAUDE_PROJECT_DIR:-$(cd "$(dirname "$0")/../.." && pwd)}"
cd "$root" || exit 0
fail() { echo "$1" >&2; exit 2; }

changed=$( { git diff --name-only HEAD 2>/dev/null; git ls-files --others --exclude-standard; } | sort -u)
printf '%s\n' "$changed" | grep -q '^crates/' || exit 0

# A lint is answered by fixing the code, not by switching the lint off.
added=$(git diff HEAD -U0 -- crates 2>/dev/null | grep '^+' | grep -v '^+++' || true)
if printf '%s\n' "$added" | grep -Eq '#!?\[allow\('; then
  fail "An #[allow(...)] was added. Remove it and fix what the lint found."
fi

out=$(cargo fmt --all --check 2>&1) || fail "cargo fmt --check:
$(printf '%s\n' "$out" | tail -30)"
out=$(python3 scripts/arch.py 2>&1) || fail "Crate dependencies left the design:
$out"
out=$(cargo clippy --workspace --all-targets --quiet 2>&1)
[ -n "$out" ] && fail "cargo clippy:
$(printf '%s\n' "$out" | tail -60)"
exit 0
