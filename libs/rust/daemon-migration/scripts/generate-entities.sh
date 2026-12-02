#!/usr/bin/env bash
set -euo pipefail

repo_root="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/../../../.." && pwd)"
cd "$repo_root"
source libs/rust/core-migration/scripts/entity-generation.sh

generation_mode="${1:-}"
[[ "$generation_mode" == "" || "$generation_mode" == "--check" ]]
entity_generation lorebay-daemon-migration prepare-lorebay-entity-database services/daemon/src/entity \
  member,agent_sign_in,person_sign_in,oauth_client,oauth_code,refresh_token_history,device_sign_in_request "$generation_mode"
