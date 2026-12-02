#!/usr/bin/env bash
set -uo pipefail

cd "$(dirname "${BASH_SOURCE[0]}")/../../.." || exit

parameters=(
  at code compare namespace next r request token v view
  client_id code_challenge code_challenge_method error error_description iss
  redirect_uri resource response_type scope state
)
areas=(
  account-deleted agents appearance auth authorize callback checks code confirm
  connector export f feed files forgot-password g goals history home inbox k
  knowledge live members new-password notifications oauth profile r requests s
  second-step security settings setup sign-in sign-up t tasks tokens unsubscribe
  web webhooks
)

sources=('*.ts' '*.tsx' '*.js' '*.jsx' '*.mjs' '*.html' ':(exclude)tests' ':(exclude)*/tests' ':(exclude)*eslint.config.*')

used_parameters() {
  git grep -hoE \
    -e '(searchParams|query|params|search)\??\.(get|getAll|has|set|append|delete)\(\s*["'\''`][A-Za-z0-9_-]+' \
    -e 'URLSearchParams\([^)]*\)\.(get|getAll|has)\(\s*["'\''`][A-Za-z0-9_-]+' \
    -- "${sources[@]}" | grep -oE '[A-Za-z0-9_-]+$'
  git grep -hoE '["'\''`][^"'\''`]*\?[^"'\''`]*' -- "${sources[@]}" | grep -oE '[?&][A-Za-z0-9_-]+=' | tr -d '?&='
}

used_areas() {
  git ls-files -- '*src/app/*' | grep -E '/page\.[cm]?[jt]sx?$' | sed -E 's|^.*src/app/||; s|/?page\.[cm]?[jt]sx?$||' |
    tr / '\n' | grep -vE '^$|^\(.*\)$|^\[.*\]$|^@' | sed -E 's/^(\(\.+\))+//'
}

unknown() {
  sort -u | grep -vxF -f <(printf '%s\n' "$@")
}

mapfile -t bad_parameters < <(used_parameters | unknown "${parameters[@]}")
mapfile -t bad_areas < <(used_areas | unknown "${areas[@]}")
((${#bad_parameters[@]})) && printf 'Query parameter not on the list: %s\n' "${bad_parameters[@]}"
((${#bad_areas[@]})) && printf 'Area word not on the list: %s\n' "${bad_areas[@]}"
((${#bad_parameters[@]} + ${#bad_areas[@]} == 0))
