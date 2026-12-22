entity_generator() {
  local tools="$HOME/.cache/lorebay/entity-tools-postgres" version cli
  mkdir -p "$tools"
  (
    flock 9
    version="$(cargo tree --locked -p sea-orm --depth 0 --prefix none | awk '{ sub(/^v/, "", $2); print $2 }')"
    cli="$tools/bin/sea-orm-cli"
    if [[ ! -x "$cli" ]] || [[ "$("$cli" --version)" != "sea-orm-cli $version" ]]; then
      cargo install sea-orm-cli --version "$version" --locked --no-default-features \
        --features codegen,sqlx-postgres,runtime-tokio --root "$tools" \
        --target-dir "${tools}-build" >&2 || return
    fi
    printf '%s\n' "$cli"
  ) 9>"${tools}.lock"
}

start_entity_postgres() {
  if [[ -n "${DATABASE_URL:-}" ]]; then
    return
  fi
  postgres_container="$(docker run --rm -d -e POSTGRES_USER=entity_generator \
    -e POSTGRES_PASSWORD=entity_generator -e POSTGRES_DB=entities \
    -p 127.0.0.1::5432 postgres:18.7@sha256:2ea8630df176ad090ec92136dee850397c5af8781e4bcf2e4162593691c61bbc)"
  local port
  port="$(docker port "$postgres_container" 5432/tcp | awk -F: '{print $NF}')"
  export DATABASE_URL="postgres://entity_generator:entity_generator@127.0.0.1:$port/entities"
  for ((attempt = 0; attempt < 60; attempt++)); do
    if docker exec "$postgres_container" pg_isready -q -h 127.0.0.1 -U entity_generator -d entities; then
      return
    fi
    sleep 1
  done
  printf 'Postgres did not become ready.\n' >&2
  return 1
}

generate_entities() {
  local cli="$1" output="$2" destination="$3" tables="$4"
  mkdir "$output" || return
  "$cli" generate entity --compact-format --with-prelude none \
    --tables "$tables" --output-dir "$output" || return
  rustfmt --edition 2024 "$output/mod.rs" || return
  if [[ "$generation_mode" == "--check" ]]; then
    diff -ru "$destination" "$output"
  else
    mkdir -p "$destination" || return
    find "$destination" -maxdepth 1 -name '*.rs' -type f -delete || return
    cp "$output/"*.rs "$destination/"
  fi
}

cleanup_entity_generation() {
  local status="$1"
  trap - EXIT INT TERM
  if [[ -n "$prepared" ]]; then
    "$prepared" "$DATABASE_URL" --clean || status=1
  fi
  if [[ -n "$postgres_container" ]]; then
    docker stop "$postgres_container" >/dev/null || status=1
  fi
  rm -rf -- "$schema_dir"
  exit "$status"
}

entity_generation() (
  local preparer="$1" generation_mode="$2"
  shift 2
  local postgres_container="" prepared="" schema_dir cli
  local crate tables status=0
  schema_dir="$(mktemp -d "${TMPDIR:-/tmp}/entity-generation.XXXXXX")"
  trap 'cleanup_entity_generation $?' EXIT
  trap 'exit 130' INT
  trap 'exit 143' TERM
  cli="$(entity_generator)"
  start_entity_postgres
  local lock_key
  lock_key="$(printf '%s' "$DATABASE_URL" | sha256sum | cut -d' ' -f1)"
  exec 8>"${TMPDIR:-/tmp}/entity-generation-$lock_key.lock"
  flock 8
  "$preparer" "$DATABASE_URL" --require-empty
  prepared="$preparer"
  for crate in "$@"; do
    tables="$(paste -sd, "libs/rust/$crate/entity-tables.txt")"
    tables="$("$prepared" "$DATABASE_URL" --tables "$tables")"
    if [[ -n "$tables" ]]; then
      generate_entities "$cli" "$schema_dir/$crate" "libs/rust/$crate/src/entity" "$tables" || status=1
    fi
  done
  return "$status"
)
