#!/usr/bin/env bash
# PostToolUse(Edit|Write): keep an edited Rust file formatted. Everything
# slower waits for the Stop hook.
set -uo pipefail

file=$(jq -r '.tool_input.file_path // empty')
case "$file" in
  *.rs)
    if [ -f "$file" ]; then
      out=$(rustfmt --edition 2024 "$file" 2>&1) || { echo "$out" >&2; exit 2; }
    fi ;;
esac
exit 0
