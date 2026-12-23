#!/usr/bin/env bash
set -euo pipefail

crates=(csv-core gif image png pulldown-cmark resvg skrifa syntect two-face)
for crate in "${crates[@]}"; do
  packages=$(cargo tree --package "$crate" --locked --target all -e normal,build --prefix none --format '{p}')
  if [ -z "$packages" ]; then
    printf '%s: empty dependency tree\n' "$crate" >&2
    exit 1
  fi
  c_packages=$(awk '/^(cc|cmake|pkg-config|bindgen|nasm-rs) v[0-9]/' <<< "$packages")
  if [ -n "$c_packages" ]; then
    printf '%s: %s\n' "$crate" "$c_packages"
    exit 1
  fi
done
