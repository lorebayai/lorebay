#!/usr/bin/env bash
set -euo pipefail

repo_root="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$repo_root"
source libs/rust/server/scripts/entity-generation.sh

build_database_preparer() {
  cargo build --package lorebay-server --locked --features entity-generation --bin prepare-entity-database
}

if [[ $# -eq 1 && "$1" == "--build-only" ]]; then
  build_database_preparer
  exit
fi

generation_dependencies() {
  awk '/^name = "sea-(orm|orm-migration|query)"$/ { print; getline; print }'
}

if [[ "${1:-}" == "--plan" && $# -eq 1 ]]; then
  base_dependencies="$(git show "${ENTITY_BASE:?Expected the workflow base revision}:Cargo.lock" | generation_dependencies)"
  if [[ "$base_dependencies" == "$(generation_dependencies < Cargo.lock)" ]]; then
    tasks="$(moon query tasks 'project=root' --affected </dev/null)"
  else
    tasks="$(moon query tasks 'project=root' </dev/null)"
  fi
  jq -r '"crates=" + ([.tasks.root // {} | keys[] | select(startswith("entities-check-")) | sub("^entities-check-"; "")] | join(" "))' <<<"$tasks"
  exit
fi

if [[ "${1:-}" == "--check-selected" && $# -eq 1 ]]; then
  read -r -a selected <<<"${ENTITY_CRATES:?Expected the planned entity crates}"
  entity_generation "$repo_root/target/debug/prepare-entity-database" --check "${selected[@]}"
  exit
fi

build_preparer=true
if [[ "${1:-}" == "--skip-build" ]]; then
  build_preparer=false
  shift
fi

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

if [[ "$build_preparer" == true ]]; then
  build_database_preparer
fi
entity_generation "$repo_root/target/debug/prepare-entity-database" "$generation_mode" "$crate"
