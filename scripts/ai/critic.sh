# A second opinion from a model that did not write the code and has not
# seen the author's reasoning. Source this file:
#
#   . scripts/ai/critic.sh
#   git diff main...HEAD | critic
#   cat crates/laicai-gate/src/*.rs | critic "Review this file set ..."
#
# The reviewer is DeepSeek, reached through Claude Code pointed at
# DeepSeek's endpoint. Everything piped in is sent to DeepSeek's servers,
# so pipe source code and nothing else.
#
# Key: DEEPSEEK_API_KEY, else ~/.config/deepseek/key (chmod 600). Never put
# a key in this file.
#
# How to use the answer: every finding is a claim to check, not an order.
# Write a failing test for the ones that are real, fix them, pipe the new
# diff through again, and stop when a round turns up nothing true.

_critic_key() {
  if [ -z "${DEEPSEEK_API_KEY:-}" ] && [ -r "$HOME/.config/deepseek/key" ]; then
    DEEPSEEK_API_KEY=$(tr -d '[:space:]' < "$HOME/.config/deepseek/key")
  fi
  if [ -z "${DEEPSEEK_API_KEY:-}" ]; then
    echo "No DeepSeek key: set DEEPSEEK_API_KEY or create ~/.config/deepseek/key." >&2
    return 1
  fi
}

critic() {
  _critic_key || return 1
  ANTHROPIC_BASE_URL="https://api.deepseek.com/anthropic" \
  ANTHROPIC_AUTH_TOKEN="$DEEPSEEK_API_KEY" \
  ANTHROPIC_MODEL="deepseek-v4-pro[1m]" \
  ANTHROPIC_DEFAULT_OPUS_MODEL="deepseek-v4-pro[1m]" \
  ANTHROPIC_DEFAULT_SONNET_MODEL="deepseek-flash[1m]" \
  ANTHROPIC_DEFAULT_HAIKU_MODEL="deepseek-flash" \
  CLAUDE_CODE_SUBAGENT_MODEL="deepseek-flash" \
  claude -p --no-session-persistence --restricted \
    "${1:-Review this Rust as a sceptical engineer who has built ledgers and storage engines. The system must be exact (integer money, no floats), deterministic, and safe against a hostile caller. Report only concrete defects: wrong results, overflow or rounding that loses a unit, a state the code can reach and mishandles, a check that can be bypassed, a test that cannot fail. One finding per line as file:line: problem. If you find nothing, say so.}"
}
