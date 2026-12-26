#!/bin/sh
set -eu

python_bin=$(command -v python3 2>/dev/null || true)
[ -n "$python_bin" ] || exit 0

# Avoid triggering macOS's Xcode Command Line Tools install dialog on the /usr/bin stub.
if [ "$(uname -s)" = "Darwin" ] && [ "$python_bin" = "/usr/bin/python3" ]; then
  xcode-select -p >/dev/null 2>&1 || exit 0
fi

script_dir=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)
if [ "${1:-}" != pre-tool-use ] || [ "${2:-}" = antigravity ]; then
  exec "$python_bin" -B "$script_dir/lorebay_hook.py" "$@"
fi
if answer=$("$python_bin" -B "$script_dir/lorebay_hook.py" "$@"); then
  [ -z "$answer" ] || printf '%s\n' "$answer"
  exit 0
fi

# The tool lets a call through unless the hook answers, so a failed check is refused from here.
# Only Codex sets PLUGIN_ROOT; a person can export CODEX_HOME to Claude Code too.
if [ -n "${PLUGIN_ROOT:-}" ]; then folder=${CODEX_HOME:-${HOME:-}/.codex}; else folder=${CLAUDE_CONFIG_DIR:-${HOME:-}/.claude}; fi
[ -e "$folder/lorebay-several-organizations" ] || exit 0
printf '%s\n' '{"hookSpecificOutput":{"hookEventName":"PreToolUse","permissionDecision":"deny","permissionDecisionReason":"Lorebay couldn'"'"'t check which organization this chat works in. Try the call again, or start a new chat."}}'
