#!/usr/bin/env bash
# PreToolUse(Edit|Write) for coding agents: the files that decide what
# "green" means are not edited to get to green. Exit 2 blocks the edit.
# A human who means it launches the agent with ALLOW_GATE_EDIT=1.
set -euo pipefail

file=$(jq -r '.tool_input.file_path // empty')
[ -z "$file" ] && exit 0

# Ask git where the file sits, so that a worktree, a symlink or a path
# with .. in it names the same gate. A file about to be created may be in
# a directory that is too, so start from the nearest one that exists.
dir=$(dirname "$file") name=$(basename "$file")
while [ ! -d "$dir" ]; do
  name="$(basename "$dir")/$name" dir=$(dirname "$dir")
done
root=$(git -C "$dir" rev-parse --show-toplevel 2>/dev/null) || exit 0
[ -f "$root/scripts/hooks/gate-lock.sh" ] || exit 0
rel="$(git -C "$dir" rev-parse --show-prefix)$name"

case "$rel" in
  clippy.toml|rustfmt.toml|deny.toml|rust-toolchain.toml|.claude/settings.json|\
  scripts/hooks/*|scripts/gates.py|scripts/arch.py|scripts/sim.sh|scripts/test_hooks.py|\
  .github/workflows/*)
    [ "${ALLOW_GATE_EDIT:-0}" = "1" ] && exit 0
    echo "Blocked: $rel is a quality gate. Fix the code instead. If the gate itself is wrong, stop and say so." >&2
    exit 2 ;;
esac
exit 0
