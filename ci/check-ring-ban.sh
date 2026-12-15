#!/usr/bin/env bash
set -euo pipefail

# An inverse tree warns when ring is absent, which is the expected result.
packages=$(cargo tree --workspace --locked --target all -e all --prefix none --format '{p}')
ring_packages=$(awk '/^ring v[0-9]/' <<< "$packages")
if [ -n "$ring_packages" ]; then
  printf '%s\n' "$ring_packages"
  exit 1
fi
