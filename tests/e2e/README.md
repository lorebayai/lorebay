# @lorebay/e2e

The end-to-end suite, on Playwright Test. Journeys reach a Lorebay server
only through a `Target`, which holds what discovery can't say: the surface
bases, the CLI under test, the trusted authority, the mailbox, the
capabilities the server must publish, its timers, and a way to make an org.
A host's own suite builds its config with `coreConfig` and writes its
journeys with this package's `test`. The `lorebayd` target starts this
checkout's `lorebayd` and `@lorebay/app` for a run, with people from a
generated users file. The package also holds the story sweep, which opens
every story of both Storybooks in Chromium.

## Usage

Run from the repository root:

```bash
moon run tests/e2e:format tests/e2e:lint tests/e2e:typecheck
```

The journeys and the story sweep run in Playwright's Chromium, installed
once:

```bash
pnpm --filter @lorebay/e2e exec playwright install chromium
```

The journeys build `lorebayd`, the CLI and `@lorebay/app`, start the server
and the app on loopback, and run against them on SQLite; with
`DATABASE_URL`, on an empty Postgres 18 database:

```bash
moon run tests/e2e:journeys
docker run -d --rm --name lorebay-journeys-pg -e POSTGRES_PASSWORD=journeys -p 127.0.0.1:55432:5432 postgres:18
DATABASE_URL=postgres://postgres:journeys@127.0.0.1:55432/postgres moon run tests/e2e:journeys
docker stop lorebay-journeys-pg
```

The story sweep builds both Storybooks, then opens every story:

```bash
moon run tests/e2e:story-sweep
```

Rerun only the stories that failed, from `tests/e2e`:

```bash
pnpm exec playwright test --config stories.config.ts --last-failed
```

## Configuration

| Variable | Default | Values |
| --- | --- | --- |
| `LOREBAY_E2E_PORT` | `47180` | The first of four consecutive loopback ports the journeys' server and app take |
| `DATABASE_URL` | SQLite in the run's folder | An empty Postgres database for the journeys' server |
| `CARGO_TARGET_DIR` | `target` | Where the journeys find the built `lorebayd` and `lorebay` |

## Invariants

- A target that names an authority file has its server send that
  authority's certificate in its chain: the browser trusts the authority
  only by its key.

## Docs

[E2E tests](../../playbook/topics/testing.md#e2e-tests)
