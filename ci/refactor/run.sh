#!/usr/bin/env bash
# TODO(#359): delete this folder and .github/workflows/refactor.yml once every row is enforced and passing.
set -uo pipefail

cd "$(dirname "${BASH_SOURCE[0]}")/../.." || exit

checks=ci/refactor/checks.toml
parked=ci/refactor/parked.toml
parked_state=enforced
fresh_state=pending
failed=0

read_toml() {
  python3 -B -c '
import sys, tomllib
with open(sys.argv[2], "rb") as source:
    items = tomllib.load(source)[sys.argv[1]]
for item in items:
    print("\t".join(str(item[key]) for key in sys.argv[3:]) if sys.argv[3:] else item)
' "$@"
}

validate_config() {
  python3 -B -c '
import sys, tomllib
shapes = {
    sys.argv[1]: {"issues": (), "allowed_top_level": (), "allowed_words": (), "checks": ("id", "fixed_by", "state", "run")},
    sys.argv[2]: {"parked": ("crate", "module", "restored_by")},
}
for path, arrays in shapes.items():
    try:
        with open(path, "rb") as source:
            data = tomllib.load(source)
    except (OSError, tomllib.TOMLDecodeError) as error:
        sys.exit("{}: {}".format(path, error))
    for name, keys in arrays.items():
        if not isinstance(data.get(name), list):
            sys.exit("{}: array {} is missing".format(path, name))
        for item in data[name]:
            if keys and not (isinstance(item, dict) and all(key in item for key in keys)):
                sys.exit("{}: {} entry {!r} needs {}".format(path, name, item, ", ".join(keys)))
' "$checks" "$parked"
}

absent() {
  local pattern=() paths=(.)
  while (($#)) && [[ $1 != -- ]]; do
    pattern+=("$1")
    shift
  done
  if (($#)); then
    shift
    paths=("$@")
  fi
  ! git grep -q "${pattern[@]}" -- "${paths[@]}" ':(exclude)ci/refactor' ':(exclude)CHANGELOG.md'
}
export -f absent

no_tests_ran() {
  grep -q '^test result:' <<<"$1" &&
    awk '/^test result:/ { for (i = 2; i <= NF; i++) if ($i ~ /^(passed|failed);$/) total += $(i - 1) }
      END { exit total > 0 }' <<<"$1"
}

cargo() {
  local output status
  if [[ ${1:-} != test ]]; then
    command cargo "$@"
    return
  fi
  output=$(command cargo "$@" 2>&1)
  status=$?
  printf '%s\n' "$output"
  ((status == 0)) || return "$status"
  if no_tests_ran "$output"; then
    printf 'cargo %s ran no tests\n' "$*"
    return 1
  fi
}
export -f cargo no_tests_ran

report() {
  local verdict=$1 id=$2 state=$3 detail=${4:-}
  printf '%s  %-6s  %-8s  %s\n' "$verdict" "$id" "$state" "${detail%%$'\n'*}"
  if [[ $verdict == FAIL && $state != pending ]]; then
    failed=1
    [[ $detail == *$'\n'* ]] && printf '%s\n' "${detail#*$'\n'}" | tail -n 40 | sed 's/^/    /'
  fi
}

run_checks() {
  local id fixed_by state command output
  while IFS=$'\t' read -r id fixed_by state command; do
    if [[ $state != pending && $state != enforced ]]; then
      report FAIL "$id" "$state" "state must be pending or enforced"
      continue
    fi
    if output=$(bash -c "$command" 2>&1 </dev/null) && ! no_tests_ran "$output"; then
      report PASS "$id" "$state" "#$fixed_by"
    else
      report FAIL "$id" "$state" "#$fixed_by"$'\n'"$output"
    fi
  done < <(read_toml checks "$checks" id fixed_by state run)
}

declare -A reached

walk_modules() {
  local file=$1 dir name next
  reached[$file]=1
  case ${file##*/} in
    main.rs | mod.rs | lib.rs) dir=${file%/*} ;;
    *) dir=${file%.rs} ;;
  esac
  while IFS= read -r name; do
    for next in "$dir/$name.rs" "$dir/$name/mod.rs"; do
      [[ -f $next && -z ${reached[$next]:-} ]] && walk_modules "$next"
    done
  done < <(sed -nE 's/^[[:space:]]*(pub(\([^)]*\))?[[:space:]]+)?mod[[:space:]]+([A-Za-z0-9_]+)[[:space:]]*;.*/\3/p' "$file")
}

parked_at() {
  if git cat-file -e "$1:$parked" 2>/dev/null; then
    git show "$1:$parked" | read_toml parked /dev/stdin crate module restored_by
  fi
}

run_parked() {
  local problems=() api crate file relative module entry restored_by
  local -A parked_modules base_entries milestone
  while IFS=$'\t' read -r crate module restored_by; do
    parked_modules["$crate/$module"]=1
  done < <(read_toml parked "$parked" crate module restored_by)

  while IFS= read -r api; do
    crate=$(python3 -B -c 'import sys, tomllib; print(tomllib.load(open(sys.argv[1], "rb"))["package"]["name"])' "${api%/tests/api}/Cargo.toml")
    reached=()
    [[ -f $api/main.rs ]] && walk_modules "$api/main.rs"
    while IFS= read -r file; do
      relative=${file#"$api"/}
      module=${relative%%/*}
      module=${module%.rs}
      [[ -n ${reached[$file]:-} || -n ${parked_modules["$crate/$module"]:-} ]] && continue
      problems+=("$file is neither a module of $api/main.rs nor parked")
    done < <(find "$api" -type f | sort)
  done < <(find . \( -name .git -o -name target -o -name node_modules \) -prune -o -type d -path '*/tests/api' -print | sed 's|^\./||' | sort)

  while IFS= read -r restored_by; do
    milestone[$restored_by]=1
  done < <(read_toml issues "$checks")
  while IFS= read -r entry; do
    base_entries[$entry]=1
  done < <(parked_at "origin/${GITHUB_BASE_REF:-main}")
  while IFS= read -r entry; do
    restored_by=${entry##*$'\t'}
    [[ -n ${base_entries[$entry]:-} || -n ${milestone[$restored_by]:-} ]] && continue
    problems+=("new parked entry '${entry//$'\t'/ }' names #$restored_by, which isn't an issue of this milestone")
  done < <(read_toml parked "$parked" crate module restored_by)

  if ((${#problems[@]})); then
    report FAIL parked "$parked_state" "$(printf '%s\n' "${#problems[@]} problem(s)" "${problems[@]}")"
  else
    report PASS parked "$parked_state"
  fi
}

code=('*.rs' '*.ts' '*.tsx' '*.js' '*.jsx' '*.mjs' '*.cjs' '*.py' '*.sh' '*.toml' '*.yml' '*.yaml' '*.json' '*.sql' '*.html' '*.css')
outside=(':(exclude)ci/refactor' ':(exclude).github/workflows/refactor.yml' ':(exclude)pnpm-lock.yaml')

count_todos() {
  local numbers
  numbers=$(read_toml issues "$checks" | paste -sd '|')
  git grep -hoE 'TODO\(#[0-9]+\)' -- . "${outside[@]}" | grep -cE "^TODO\(#($numbers)\)$"
}

count_skipped_tests() {
  git grep -hoE '#\[ignore|test\.(skip|fixme|todo)\(' -- "${code[@]}" "${outside[@]}" | wc -l
}

count_migration_changes() {
  local files
  mapfile -t files < <(git grep -l 'impl MigrationTrait' -- '*.rs')
  ((${#files[@]})) || { echo 0; return; }
  awk 'FNR == 1 { mode = "" }
    /fn up\(/ { mode = "up" }
    /fn down\(/ { mode = "down"; total++ }
    mode == "up" && /alter_table|rename_table|drop_column/ { total++ }
    END { print total + 0 }' "${files[@]}"
}

count_top_level_folders() {
  git ls-files | grep / | cut -d/ -f1 | sort -u | grep -cvxF -f <(read_toml allowed_top_level "$checks")
}

count_temporary_words() {
  local words='legacy|compat|shim|deprecated|stub'
  {
    git grep -niE "[A-Za-z0-9_-]*($words)[A-Za-z0-9_-]*" -- "${code[@]}" "${outside[@]}" |
      grep -vE '^[^:]+:.*(hyper_util::client::legacy::|features = \[.*"client-legacy"|\.with_legacy_session_mode\()' |
      grep -oiE "[A-Za-z0-9_-]*($words)[A-Za-z0-9_-]*"
    git ls-files | grep -iE "$words"
  } | sed -E 'h; s/([a-z0-9])([A-Z])/\1 \2/g; s/[^A-Za-z0-9]+/ /g; y/ABCDEFGHIJKLMNOPQRSTUVWXYZ/abcdefghijklmnopqrstuvwxyz/; G; s/\n/\t/' |
    awk -F'\t' -v words="$words" 'FILENAME == ARGV[1] { allowed[$0]; next }
      !($2 in allowed) { n = split($1, parts, " "); for (i = 1; i <= n; i++) if (parts[i] ~ "^(" words ")$") { total++; break } }
      END { print total + 0 }' <(read_toml allowed_words "$checks") -
}

run_fresh() {
  local counts=(
    "todos=$(count_todos)"
    "skipped_tests=$(count_skipped_tests)"
    "parked=$(read_toml parked "$parked" module | wc -l)"
    "pending_rows=$(read_toml checks "$checks" state | grep -c '^pending$')"
    "migration_changes=$(count_migration_changes)"
    "top_level_folders=$(count_top_level_folders)"
    "temporary_words=$(count_temporary_words)"
  )
  local summary="${counts[*]}" verdict=PASS
  [[ " $summary" =~ =[1-9] ]] && verdict=FAIL
  report "$verdict" fresh "$fresh_state" "$summary"
}

if ! problem=$(validate_config 2>&1); then
  report FAIL config enforced "invalid refactor configuration"$'\n'"$problem"
  exit 1
fi
run_checks
run_parked
run_fresh
exit "$failed"
