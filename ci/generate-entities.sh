#!/usr/bin/env bash
set -euo pipefail

repo_root="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$repo_root"
source libs/rust/server/scripts/entity-generation.sh

crate="${1:-}"
generation_mode="${2:-}"
if [[ $# -gt 2 || ( "$generation_mode" != "" && "$generation_mode" != "--check" ) ]]; then
  printf 'Usage: %s <crate> [--check]\n' "$0" >&2
  exit 1
fi
if [[ ! "$crate" =~ ^[a-z][a-z0-9-]*$ ||
  ! -f "libs/rust/$crate/entity-tables.txt" ]]; then
  printf 'Expected a crate with an entity-tables.txt inventory.\n' >&2
  exit 1
fi
tables="$(paste -sd, "libs/rust/$crate/entity-tables.txt")"
entity_generation lorebay-server prepare-entity-database \
  "libs/rust/$crate/src/entity" "$tables" "$generation_mode"
