#!/usr/bin/env bash
set -euo pipefail

repo_root="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/../../../.." && pwd)"
cd "$repo_root"
source libs/rust/core-migration/scripts/entity-generation.sh

generation_mode="${1:-}"
[[ "$generation_mode" == "" || "$generation_mode" == "--check" ]]
entity_generation lorebay-core-migration prepare-library-entity-database libs/rust/core/src/entity \
  member,space,space_person,space_tenant,space_tenant_slug,space_task,space_task_result,space_checkpoint,space_agent_file,space_knowledge,space_knowledge_version,space_person_request,space_cleanup,space_cleanup_file "$generation_mode"
