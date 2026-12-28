#!/usr/bin/env bash
set -euo pipefail
: "${GIT_AUTHOR_NAME:?}" "${GIT_AUTHOR_EMAIL:?}" "${GIT_COMMITTER_NAME:?}" "${GIT_COMMITTER_EMAIL:?}"

cd "$(dirname -- "${BASH_SOURCE[0]}")/.."
manifest=skill/.claude-plugin/plugin.json

for _ in 1 2 3 4 5; do
  git fetch --quiet origin main
  git checkout --quiet --detach origin/main
  bash .moon/check-skill-plugin.sh --stamp
  if git diff --quiet -- "$manifest"; then
    echo "The plugin version already matches; nothing to push."
    exit 0
  fi
  if [[ "$(git log -1 --format=%ae)" == "$GIT_AUTHOR_EMAIL" ]]; then
    echo "::error::The last stamp commit does not match its own content; not stamping again." >&2
    exit 1
  fi
  git commit --quiet -m "chore(skill): stamp plugin version" -- "$manifest"
  if git push origin HEAD:refs/heads/main; then
    exit 0
  fi
done
echo "::error::The push was refused 5 times." >&2
exit 1
