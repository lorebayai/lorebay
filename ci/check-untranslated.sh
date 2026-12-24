#!/usr/bin/env bash
# A workspace build turns `untranslated` on for every crate, so only a build of one converted
# crate alone refuses a sentence still written as a string.
# TODO(#1413): remove with the `untranslated` feature.
set -euo pipefail
cd "$(dirname "$0")/.."

on='lorebay-messages feature "untranslated"'
for manifest in libs/rust/*/Cargo.toml services/*/Cargo.toml; do
  [[ $manifest != libs/rust/messages/Cargo.toml ]] || continue
  grep -q '^lorebay-messages' "$manifest" || continue
  name=$(sed -n 's/^name = "\(.*\)"$/\1/p' "$manifest" | head -n 1)
  # A crate that asks for the feature itself isn't converted yet.
  own=$(cargo tree --locked --all-features -p "$name" -e features,no-dev --depth 1)
  [[ $own != *"$on"* ]] || continue
  all=$(cargo tree --locked --all-features -p "$name" -e features -i lorebay-messages)
  if [[ $all == *"$on"* ]]; then
    echo "$name is converted, but a dependency or dev-dependency turns on \`untranslated\`" >&2
    exit 1
  fi
  echo "cargo check --locked --all-features -p $name"
  cargo check --locked --all-features -p "$name"
done
