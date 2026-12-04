#!/usr/bin/env bash
set -euo pipefail

rustup toolchain install --no-self-update

active_toolchain=$(rustup show active-toolchain)
read -r pinned_toolchain _ <<< "$active_toolchain"
toolchains=$(rustup toolchain list)

# rust-cache hashes every installed toolchain into its key, and runner images
# preinstall different ones.
while read -r toolchain _; do
  if [[ -n "$toolchain" && "$toolchain" != "$pinned_toolchain" ]]; then
    rustup toolchain uninstall "$toolchain"
  fi
done <<< "$toolchains"

remaining_toolchains=$(rustup toolchain list --quiet)
if [[ "$remaining_toolchains" != "$pinned_toolchain" ]]; then
  printf 'Expected only pinned Rust toolchain %s; found:\n%s\n' \
    "$pinned_toolchain" "$remaining_toolchains" >&2
  exit 1
fi
