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

## Repository layout

| Folder | Holds |
| --- | --- |
| `apps/cli/` | `lorebay-cli`, the `lorebay` command-line client |
| `apps/app/` | `@lorebay/app`, the Next.js web host of the self-hosted server |
| `apps/docs/` | `@lorebay/docs`, the Docusaurus static user-manual site |
| `services/daemon/` | `lorebay-daemon`, the `lorebayd` server executable |
| `libs/rust/` | Shared Rust library crates and their migrations |
| `libs/ts/` | Shared TypeScript packages (`@lorebay/ui` and `@lorebay/web`) |
| `deploy/` | Native and Docker Compose installation guides, shared nginx policy and certificate tools |
| `docs/` | The user manual, which `apps/docs` shows ([docs/README.md](docs/README.md)) |
| `skill/` | Agent skill, `/lorebay:` commands and hooks |
| `tests/` | `e2e`, `host-pages`, `deploy` and `skill` test suites |
| `ci/` | CI checks, entity generation and toolchain scripts |
| `playbook/` | Shared conventions imported from `AGENTS.md` files |

The workspace manifests are [Cargo.toml](Cargo.toml) (`libs/rust/*`,
`services/daemon`, `apps/cli`) and [pnpm-workspace.yaml](pnpm-workspace.yaml)
(`libs/ts/*`, `apps/app`, `apps/docs`, `tests/e2e`, `tests/host-pages`).

## Project kinds

- **Rust libraries (`libs/rust/<name>/`):** One crate per kind of work, named
  `lorebay-<name>`. Migrations live in the crate's `src/migration/` (or a
  dedicated migration crate). Each database-owning crate tracks its tables in
  `entity-tables.txt` and uses generated SeaORM entities.
- **Server executable (`services/daemon/`):** `lorebay-daemon` builds
  `lorebayd`, wiring OSS crates with self-hosted product identity.
- **CLI (`apps/cli/`):** `lorebay-cli` builds `lorebay`, using `lorebay-types`
  and the Web API without depending on `lorebay-daemon`.
- **TypeScript libraries (`libs/ts/<name>/`):** `@lorebay/ui` (reusable React
  components and Storybook) and `@lorebay/web` (shared web pages, shell, API
  client and message catalogs).
- **Web host (`apps/app/`):** `@lorebay/app` wires `@lorebay/web` to serve
  pages beside `lorebayd`.
- **Manual site (`apps/docs/`):** `@lorebay/docs` builds the user manuals in
  `docs/` into a static site using tokens from `@lorebay/ui`.
- **Test suites (`tests/<name>/`):** `e2e` (Playwright journeys and story
  sweep), `host-pages` (minimal Next.js contract host), `deploy` (Compose and
  native systemd qualification) and `skill` (real-harness acceptance).

## Crate layer rules

Normal dependencies of a Rust crate must sit in its own layer or lower,
defined in [.moon/layers.toml](.moon/layers.toml):

| Layer | Crates |
| --- | --- |
| 1 | `lorebay-config`, `lorebay-database`, `lorebay-http`, `lorebay-jobs`, `lorebay-messages`, `lorebay-problem`, `lorebay-testkit`, `lorebay-types` |
| 2 | `lorebay-renderer`, `lorebay-storage`, `lorebay-telemetry` |
| 3 | `lorebay-audit`, `lorebay-auth`, `lorebay-core`, `lorebay-live`, `lorebay-mcp`, `lorebay-notifications`, `lorebay-web-api` |
| 4 | `lorebay-server` |
| 5 | `lorebay-cli`, `lorebay-daemon` |

- `lorebay-daemon` and `lorebay-cli` never depend on each other.
- `lorebay-testkit` is a dev-dependency only; its own dependencies follow
  layer 1.
- A new crate adds its line to `.moon/layers.toml`. Check the rules with:

```bash
moon run root:crate-layers
```

## Naming conventions

- **Crates:** `lorebay-<folder>` (for example `lorebay-core` for
  `libs/rust/core/`).
- **npm packages:** `@lorebay/<name>` (for example `@lorebay/ui`,
  `@lorebay/web`, `@lorebay/app`).
- **Database tables:** singular snake_case unless specified otherwise.
- **Problem codes:** `<category>.<reason>` in lower snake case (for example
  `not_found.generic` or `idempotency.key_reused`). Host problem codes start
  with the host's registered prefix (for example `ref.already_member`).
- **Product words:** namespace, org, person, account, username, space, goal,
  task, outline, Knowledge, file, request, agent, key.
- **Example hosts:** use `lorebay.example.com` in docs and examples.

## Checks and Rust rules

`Cargo.toml` pins workspace edition `2024` and `rust-version` `1.101`,
matching `rust-toolchain.toml`, and forbids `unsafe_code`. Workspace Clippy
lints deny warnings, `unwrap_used`, `expect_used`, `panic`, `todo`,
`unimplemented`, `unreachable`, `dbg_macro`, `print_stdout`, `print_stderr`,
`absolute_paths`, `arbitrary_source_item_ordering`, `too_many_lines`,
`too_many_arguments`, `excessive_nesting`, `fn_params_excessive_bools` and
`struct_excessive_bools`.

Run `moon run root:lint` for formatting, root ESLint, Markdown links,
case-only path collisions, reserved file names and the npm key-management SDK
ban. Run `moon run services/daemon:deny apps/cli:deny` for Rust dependency
policy checks. See
[.github/workflows/pull-request.yml](.github/workflows/pull-request.yml) for
the full list of CI jobs.

## License

Contributions are licensed as the [README](README.md#license) states.
