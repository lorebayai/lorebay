#!/usr/bin/env bash
# A workspace build turns `untranslated` on for every crate, so only a build of one converted
# crate alone refuses a sentence still written as a string.
set -euo pipefail
cd "$(dirname "$0")/.."

for manifest in libs/rust/*/Cargo.toml; do
  grep -q '^lorebay-messages' "$manifest" || continue
  if grep -q '"untranslated"' "$manifest"; then
    continue
  fi
  name=$(sed -n 's/^name = "\(.*\)"$/\1/p' "$manifest" | head -n 1)
  echo "cargo check --locked --all-features -p $name"
  cargo check --locked --all-features -p "$name"
done
