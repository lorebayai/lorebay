#!/usr/bin/env bash
set -euo pipefail

output=$(cargo tree --workspace --locked -i ring --target all -e all)
if [ -n "$output" ]; then
  printf '%s\n' "$output"
  exit 1
fi
