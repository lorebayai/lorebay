#!/usr/bin/env bash
set -euo pipefail

for attempt in 1 2 3; do
  if moon toolchain download; then
    exit 0
  else
    status=$?
  fi
  if [[ "$attempt" -eq 3 ]]; then
    exit "$status"
  fi
  sleep 2
done
