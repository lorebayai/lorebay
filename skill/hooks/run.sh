#!/bin/sh
set -eu

python_bin=$(command -v python3 2>/dev/null || true)
[ -n "$python_bin" ] || exit 0

# Avoid triggering macOS's Xcode Command Line Tools install dialog on the /usr/bin stub.
if [ "$(uname -s)" = "Darwin" ] && [ "$python_bin" = "/usr/bin/python3" ]; then
  xcode-select -p >/dev/null 2>&1 || exit 0
fi

script_dir=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)
exec "$python_bin" -B "$script_dir/lorebay_hook.py" "$@"
