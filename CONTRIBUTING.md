# Contributing to Lorebay

Thanks for helping. This guide is for contributors outside the Lorebay team,
except its tool setup, which serves the team too; the team's own workflow is
in [contribution.md](playbook/core/contribution.md).

## Before you start

- Report a security problem privately, as [SECURITY.md](SECURITY.md)
  describes, never in an issue.
- Open an issue before any change larger than a small fix, so we agree on
  the approach first. Lorebay does only what its
  [design docs](docs/overview.md) describe, so a new feature starts as a
  change to those docs.
- Follow the [Code of Conduct](CODE_OF_CONDUCT.md).

## Set up the tools

Clone the repo:

```bash
git clone git@github.com:lorebayai/lorebay.git
```

Make each change in its own worktree, as
[contribution.md](playbook/core/contribution.md#worktrees) describes.

Install [rustup](https://rustup.rs), then install the Rust release that
`rust-toolchain.toml` pins, before moon runs tasks in parallel:

```bash
rustup toolchain install
```

Install Python 3.11 or later for the crate layer check, entity generation
and deployment syntax checks. Deployment checks cover every `deploy/` subfolder
and need OpenSSL and Docker;
they run `nginx -t` in a pinned nginx image with a throwaway certificate.

For release qualification, see the [deployment suite](tests/deploy/README.md)
for its required tools and local usage.
For team journeys against a checkout build, the [E2E suite](tests/e2e/README.md)
needs Python 3.12 or later, Playwright and Chromium.

Install moon, then add `~/.moon/bin` to `PATH`:

```bash
bash <(curl -fsSL https://moonrepo.dev/install/moon.sh)
```

moon installs the Node.js and pnpm releases that `.moon/toolchains.yml` pins
the first time a task needs them. Start the Postgres service for the library
and server integration tests. The tests use the fixed loopback address below
and create and drop one isolated database per scenario. Entity
generation also needs Postgres 18.7. Both generation scripts use the empty
`public` schema of the database in `DATABASE_URL`, and remove the schema they
created when finished. Use a disposable database, never an application database.
Without `DATABASE_URL`, each script starts and removes its own container from
the pinned image below. Entity generation, and therefore `moon ci`, requires
Linux with `flock` and `sha256sum`; `flock` serializes generators sharing one URL.

```bash
docker run --rm -d --name lorebay-test-postgres \
  --tmpfs /var/lib/postgresql \
  -e POSTGRES_USER=lorebay_test -e POSTGRES_PASSWORD=lorebay_test \
  -e POSTGRES_DB=postgres -p 127.0.0.1:55432:5432 postgres:18.7@sha256:2ea8630df176ad090ec92136dee850397c5af8781e4bcf2e4162593691c61bbc \
  -c fsync=off -c synchronous_commit=off -c full_page_writes=off
docker exec lorebay-test-postgres pg_isready -h 127.0.0.1 -U lorebay_test -d postgres
```

This disposable service keeps its data in memory and disables durability so
per-scenario database drops do not wait for disk synchronization.

Once Postgres is ready, run every check from the repo root:

```bash
DATABASE_URL=postgres://lorebay_test:lorebay_test@127.0.0.1:55432/postgres moon ci
docker stop lorebay-test-postgres
```

`moon ci` runs the server functional scenarios on SQLite and Postgres through
`services/daemon:integration` and `services/daemon:integration-postgres`. It regenerates both
entity sets on Postgres and compares them with the
committed files. It also checks the library's `space` / `space_` table prefix
and permits only TEXT and 64-bit INTEGER application columns. Both backends
use these entity files. Run `moon run :generate-entities` to update them.
The scripts build `sea-orm-cli` at the workspace's SeaORM version with
`sqlx-postgres`; CI caches the executable and its build directory. The install
root is `$HOME/.cache/lorebay/entity-tools-postgres`; its build directory is
`$HOME/.cache/lorebay/entity-tools-postgres-build`.

## Making a change

1. Fork the repository and create a branch; any branch name works.
2. [Set up the tools](#set-up-the-tools).
3. Follow the rules in the `AGENTS.md` files and the
   [playbook](playbook/README.md). They are written for coding agents and
   apply to people too.
4. Fix every doc the change makes wrong, in the same pull request.
5. Run `moon ci` from the repo root until it passes.

## Pull requests

- Run x86_64 and aarch64 image smokes by hand with the [Image Smoke](.github/workflows/image-smoke.yml) workflow.
- The title and the issue line follow
  [contribution.md](playbook/core/contribution.md#pull-requests), and the
  template lays out the body.
- A pull request lands once CI passes, a maintainer approves it, and every
  review comment is answered. Codex reviews it automatically.
- Pull requests are squash-merged.

## License

Contributions are licensed as the [README](README.md#license) states.
