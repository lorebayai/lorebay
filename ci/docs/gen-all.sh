#!/usr/bin/env bash
set -euo pipefail

MODE=""
if [ "${1:-}" = "--check" ]; then
  MODE="--check"
elif [ "$#" -gt 0 ]; then
  printf 'usage: bash ci/docs/gen-all.sh [--check]\n' >&2
  exit 2
fi

LOREBAY_BIN="${LOREBAY_BIN:-target/debug/lorebay}"
LOREBAYD_BIN="${LOREBAYD_BIN:-target/debug/lorebayd}"
DUMP_BIN="${DUMP_REFERENCE_BIN:-target/debug/dump-reference}"
TARGET_ARGS=()
FEATURES="lorebay-server/sqlite"
if [ -n "${DOCS_TARGET_DIR:-}" ]; then
  TARGET_ARGS=(--target-dir "$DOCS_TARGET_DIR")
fi
if [ -n "${DOCS_EXTRA_FEATURES:-}" ]; then
  FEATURES="$FEATURES,$DOCS_EXTRA_FEATURES"
fi

if [ "$MODE" = "--check" ]; then
  SERVER_BINS=()
  [ -x "$LOREBAYD_BIN" ] || SERVER_BINS+=(--bin lorebayd)
  [ -x "$DUMP_BIN" ] || SERVER_BINS+=(--bin dump-reference)
  if [ "${#SERVER_BINS[@]}" -gt 0 ]; then
    cargo build --locked --package lorebay-daemon --package lorebay-server --features "$FEATURES" "${TARGET_ARGS[@]}" "${SERVER_BINS[@]}"
  fi
  if [ ! -x "$LOREBAY_BIN" ]; then
    cargo build --locked --package lorebay-cli --bin lorebay
  fi
else
  cargo build --locked --package lorebay-daemon --package lorebay-server --features "$FEATURES" "${TARGET_ARGS[@]}" --bin lorebayd --bin dump-reference
  cargo build --locked --package lorebay-cli --bin lorebay
fi

TMP_JSON=$(mktemp)
trap 'rm -f "$TMP_JSON"' EXIT

START=$(date +%s)
"$DUMP_BIN" > "$TMP_JSON"
if [ "$MODE" = "--check" ]; then
  FAILED=0
  bash ci/docs/gen-settings.sh --check || FAILED=1
  LOREBAY_BIN="$LOREBAY_BIN" LOREBAYD_BIN="$LOREBAYD_BIN" DUMP_REFERENCE_JSON="$TMP_JSON" bash ci/docs/gen-cli.sh --check || FAILED=1
  DUMP_REFERENCE_JSON="$TMP_JSON" bash ci/docs/gen-mcp.sh --check || FAILED=1
  DUMP_REFERENCE_JSON="$TMP_JSON" bash ci/docs/gen-web-api.sh --check || FAILED=1
  if [ "$FAILED" -ne 0 ]; then
    exit 1
  fi
  END=$(date +%s)
  printf 'Reference docs up to date (%ss)\n' "$((END - START))"
else
  bash ci/docs/gen-settings.sh
  LOREBAY_BIN="$LOREBAY_BIN" LOREBAYD_BIN="$LOREBAYD_BIN" DUMP_REFERENCE_JSON="$TMP_JSON" bash ci/docs/gen-cli.sh
  DUMP_REFERENCE_JSON="$TMP_JSON" bash ci/docs/gen-mcp.sh
  DUMP_REFERENCE_JSON="$TMP_JSON" bash ci/docs/gen-web-api.sh
  END=$(date +%s)
  printf 'Generated reference docs (%ss)\n' "$((END - START))"
fi
