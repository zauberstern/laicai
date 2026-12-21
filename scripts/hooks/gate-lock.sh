#!/usr/bin/env bash
# PreToolUse(Edit|Write) for coding agents: the files that decide what
# "green" means are not edited to get to green. Exit 2 blocks the edit.
# A human who means it launches the agent with ALLOW_GATE_EDIT=1.
set -euo pipefail

file=$(jq -r '.tool_input.file_path // empty')
[ -z "$file" ] && exit 0
root="${CLAUDE_PROJECT_DIR:-$(cd "$(dirname "$0")/../.." && pwd)}"
rel="${file#"$root"/}"

case "$rel" in
  clippy.toml|rustfmt.toml|deny.toml|rust-toolchain.toml|.claude/settings.json|\
  scripts/hooks/*|scripts/gates.py|scripts/arch.py|.github/workflows/*)
    [ "${ALLOW_GATE_EDIT:-0}" = "1" ] && exit 0
    echo "Blocked: $rel is a quality gate. Fix the code instead. If the gate itself is wrong, stop and say so." >&2
    exit 2 ;;
esac
exit 0
