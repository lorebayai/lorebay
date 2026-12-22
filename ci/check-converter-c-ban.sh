#!/usr/bin/env bash
set -euo pipefail

crates=(csv-core)
for crate in "${crates[@]}"; do
  packages=$(cargo tree --package "$crate" --locked --target all -e normal,build --prefix none --format '{p}')
  c_packages=$(awk '/^(cc|cmake|pkg-config|bindgen|nasm-rs) v[0-9]/' <<< "$packages")
  if [ -n "$c_packages" ]; then
    printf '%s: %s\n' "$crate" "$c_packages"
    exit 1
  fi
done
