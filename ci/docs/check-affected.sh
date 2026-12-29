#!/usr/bin/env bash
set -euo pipefail

BASE="${DOCS_BASE:-}"
if [ -z "$BASE" ]; then
  printf 'affected=true\n'
  exit 0
fi

CHANGED=$(git diff --name-only "$BASE"...HEAD 2>/dev/null || true)
if [ -z "$CHANGED" ]; then
  printf 'affected=true\n'
  exit 0
fi

if grep -qE '^(docs/reference/|ci/docs/|apps/cli/|services/daemon/|libs/rust/|Cargo\.(toml|lock)$|rust-toolchain\.toml$)' <<< "$CHANGED"; then
  printf 'affected=true\n'
else
  printf 'affected=false\n'
fi
