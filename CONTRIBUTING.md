# Contributing to Lorebay

Thanks for helping. This guide is for contributors outside the Lorebay team,
except its tool setup, which serves the team too; the team's own workflow is
in [contribution.md](playbook/core/contribution.md).

## Before you start

- Report a security problem privately, as [SECURITY.md](SECURITY.md)
  describes, never in an issue.
- Open an issue before any change larger than a small fix, so we agree on
  the approach first. A new feature starts as an issue that states the
  behavior it adds.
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

For the journeys (`moon run root:journeys`) and the story sweep, install
Playwright's Chromium as the [E2E suite](tests/e2e/README.md#usage) says.

For UI work, restore the agent skills that `skills-lock.json` pins,
`impeccable` and `emil-design-eng`, in each worktree with the command in
[contribution.md](playbook/core/contribution.md#worktrees). `pnpm install`
supplies the `ui-sdk` skill.

Install moon, then add `~/.moon/bin` to `PATH`:

```bash
bash <(curl -fsSL https://moonrepo.dev/install/moon.sh)
```

moon installs the Node.js and pnpm releases that `.prototools` pins
the first time a task needs them. Postgres tests and entity generation
need Docker. The test kit starts a Postgres 18.7 container through
Testcontainers on demand. Tests in a test process share the container and
each gets a fresh database. The test kit removes the container when the last
database handle is released. The entity generator uses the empty `public`
schema of the database in `DATABASE_URL` and drops and recreates it when
finished. Use a disposable database, never an application database.
Without `DATABASE_URL`, the script starts and removes its own container from
the pinned Postgres 18.7 image. Entity generation, and therefore `moon ci`,
requires Linux with `flock` and `sha256sum`; `flock` serializes generators
sharing one URL.

Install [lychee](https://github.com/lycheeverse/lychee) at the release
[ci/install-lychee.sh](ci/install-lychee.sh) pins; `root:lint` runs it to
check the links in Markdown files.

To run every check, use this command from the repo root:

```bash
moon ci
```

`moon ci` runs the server functional tests on SQLite and Postgres through
`services/daemon:integration` and `services/daemon:integration-postgres`.
It regenerates the entities of every crate with an `entity-tables.txt` on
Postgres, through `root:entities-check-<crate>`, and compares them with the
committed files. The checks in one Moon run share the database preparer build.
Both backends use these entity files. Run
`moon run root:generate-entities-<crate>`, such as
`moon run root:generate-entities-core`, or
`bash ci/generate-entities.sh <crate>` to update one crate's entities.
Each crate owns its table inventory in `entity-tables.txt`; update that
file when adding a table.
The prepare binary migrates the whole OSS registry; generation selects only
the requested crate's existing tables and leaves its folder alone if none
exist. The generator accepts every column type.
The shared script builds `sea-orm-cli` at the workspace's SeaORM version with
`sqlx-postgres`; CI caches the executable and its build directory. The install
root is `$HOME/.cache/lorebay/entity-tools-postgres` and the build directory is
`$HOME/.cache/lorebay/entity-tools-postgres-build`.

## Making a change

1. Fork the repository and create a branch; any branch name works.
2. [Set up the tools](#set-up-the-tools).
3. Follow the rules in the `AGENTS.md` files and the
   [playbook](playbook/README.md). They are written for coding agents and
   apply to people too.
4. Fix every doc the change makes wrong, in the same pull request.
5. Run only the fast checks for what the change touches and the tests it adds
   or edits, by name, as [contribution.md](playbook/core/contribution.md#ci)
   describes. Push once they pass; CI runs the full suites while reviews run.

When resetting a development database while keeping its blob store, stop the
server and remove the objects under the configured `<root>/marks/` prefix
before restarting. The new database starts its mark sequence from zero.

## Pull requests

- Run x86_64 and aarch64 image smokes by hand with the [Image Smoke](.github/workflows/image-smoke.yml) workflow.
- The title and the issue line follow
  [contribution.md](playbook/core/contribution.md#pull-requests), and the
  template lays out the body.
- A pull request lands once CI passes, a maintainer approves it, and every
  review comment is answered. Codex reviews it automatically.
- Pull requests are squash-merged through a merge queue, which runs CI again on
  the latest `main`.

## License

Contributions are licensed as the [README](README.md#license) states.
