#!/usr/bin/env bash
set -euo pipefail

DUMP_BIN="${DUMP_REFERENCE_BIN:-target/debug/dump-reference}"
if [ ! -x "$DUMP_BIN" ]; then
  printf 'missing binary: %s (build with cargo build -p lorebay-server --features sqlite --bin dump-reference)\n' "$DUMP_BIN" >&2
  exit 1
fi

TMP_JSON=$(mktemp)
trap 'rm -f "$TMP_JSON"' EXIT

START=$(date +%s)
"$DUMP_BIN" > "$TMP_JSON"
DUMP_REFERENCE_JSON="$TMP_JSON" bash ci/docs/gen-cli.sh --check
DUMP_REFERENCE_JSON="$TMP_JSON" bash ci/docs/gen-mcp.sh --check
DUMP_REFERENCE_JSON="$TMP_JSON" bash ci/docs/gen-web-api.sh --check
END=$(date +%s)
printf 'Reference docs up to date (%ss)\n' "$((END - START))"
