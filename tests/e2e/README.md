# @lorebay/e2e

The end-to-end suite, on Playwright Test. Journeys reach a Lorebay server
only through a `Target`, which holds what discovery can't say: the surface
bases, the CLI under test, the trusted authority, the mailbox, the
capabilities the server must publish, its timers, ways to make and rename an
org, and the web adapters and fixtures for the conformance cases.
A host's own suite builds its config with `coreConfig` and writes its
journeys with this package's `test`. The `lorebayd` target starts this
checkout's `lorebayd` and `@lorebay/app` for a run, with people from a
generated users file, and another pair for each org a journey asks to have
on a server of its own. The package also holds the story sweep (every story of
both Storybooks in Chromium) and `docs-shots` (manual PNGs in `docs/images/<part>/`).

## Usage

Run from the repository root:

```bash
moon run tests/e2e:format tests/e2e:lint tests/e2e:typecheck
moon run tests/e2e:host-pages
```

The journeys and the story sweep run in Playwright's Chromium, installed once:

```bash
moon run tests/e2e:install-chromium
```

`root:journeys` builds the daemon with `lorebay-messages/fixture-locale` in `target/journeys/debug`, the CLI in `target/debug` and `@lorebay/app`.
The launcher and app use `WEB__LOCALE__FIXTURE=true`, and the servers listen on loopback.
The ordinary daemon in `target/debug` offers English only. Leave `CARGO_TARGET_DIR` unset so the launcher can find the CLI.

`root:journeys-reference-host` runs org joining on `reference_host` with a Node
identity provider. Nightly runs it after `root:journeys`, on its own database.
The host-page journeys build `@lorebay/host-pages` and start it on loopback.

Run on SQLite with `DATABASE_URL` unset.

```bash
env -u DATABASE_URL moon run root:journeys
```

Run on a disposable Postgres 18 container with Bash.

```bash
(
  cid=$(docker run -d --rm -e POSTGRES_PASSWORD=journeys \
    -p 127.0.0.1::5432 postgres:18) || exit $?
  [[ -n $cid ]] || exit 1
  trap 'docker stop "$cid" >/dev/null || true' EXIT

  timeout 60 sh -c 'until docker exec "$1" pg_isready -q -h 127.0.0.1; do sleep 1; done' \
    sh "$cid" || exit $?
  docker exec "$cid" createdb -U postgres own || exit $?
  docker exec "$cid" createdb -U postgres db_accounts || exit $?
  binding=$(docker port "$cid" 5432/tcp) || exit $?
  port=${binding#127.0.0.1:}
  if [[ $binding != 127.0.0.1:* || ! $port =~ ^[1-9][0-9]{0,4}$ ]] || (( port > 65535 )); then
    printf 'Expected a mapped Postgres port on 127.0.0.1.\n' >&2
    exit 1
  fi

  url="postgres://postgres:journeys@127.0.0.1:$port"
  DATABASE_URL="$url/postgres" LOREBAY_E2E_OWN_DATABASE_URL="$url/own" \
    LOREBAY_E2E_DB_ACCOUNTS_DATABASE_URL="$url/db_accounts" moon run root:journeys
)
```

If killed outright, use `lsof -nP -iTCP -sTCP:LISTEN` to find leftover servers on `LOREBAY_E2E_PORT + 4` or `+ 8` and stop each with `kill -TERM <pid>`.

The story sweep checks both Storybooks (`pnpm exec playwright test --config
stories.config.ts --last-failed` reruns failures); `docs-shots` saves PNGs:

```bash
moon run tests/e2e:story-sweep
moon run tests/e2e:docs-shots
```

## Configuration

| Variable | Default | Values |
| --- | --- | --- |
| `LOREBAY_DOCS_STORYBOOK` | `libs/ts/web/storybook-static` | Built Storybook folder for `docs-shots` (relative paths resolve from the repo root). |
| `LOREBAY_E2E_PORT` | `27180` | The first of twelve consecutive loopback ports, up to 65524 (four each for the shared, own-org, and database-accounts servers) |
| `LOREBAY_E2E_ACHIEVEMENT_REQUESTS` | server default | Set to `false` for goal short-link decisions. |
| `LOREBAY_E2E_SIGN_IN_FRESH_FOR` | server default | Set to `0s` with Achievement requests disabled to exercise per-action password proof in the goal short-link journeys. |
| `DATABASE_URL` | SQLite in the run's folder | A disposable, empty Postgres 18 database. The journeys' server writes to it at startup. |
| `LOREBAY_E2E_OWN_DATABASE_URL` | none | A second empty database on `DATABASE_URL`'s server, for an org of its own. Required with `DATABASE_URL`. Without `DATABASE_URL`, that org runs on SQLite. |
| `LOREBAY_E2E_DB_ACCOUNTS_DATABASE_URL` | none | A third empty database on `DATABASE_URL`'s server, for an isolated database-accounts server. Required with `DATABASE_URL`. Without `DATABASE_URL`, that org runs on SQLite. |

## Invariants

- A target that names an authority file has its server send that
  authority's certificate in its chain: the browser trusts the authority
  only by its key.
- `spawnWithBrowser` captures the URL opened by the CLI through `BROWSER`,
  which requires Linux (`webbrowser` ignores `BROWSER` on macOS).

[E2E tests](../../playbook/topics/testing.md#e2e-tests)
