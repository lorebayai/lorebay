# Contributing

Orientation to the repository layout, project kinds, crate layers and naming
rules. For tool setup, workflow and pull request steps, see
[CONTRIBUTING.md](../CONTRIBUTING.md) and
[playbook/core/contribution.md](../playbook/core/contribution.md).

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
| `docs/` | Manuals indexed by [docs/README.md](README.md) |
| `skill/` | Agent skill, `/lorebay:` commands and hooks |
| `tests/` | `e2e`, `host-pages`, `deploy` and `skill` test suites |
| `ci/` | CI checks, entity generation and toolchain scripts |
| `playbook/` | Shared conventions imported from `AGENTS.md` files |

The workspace manifests are [Cargo.toml](../Cargo.toml) (`libs/rust/*`,
`services/daemon`, `apps/cli`) and [pnpm-workspace.yaml](../pnpm-workspace.yaml)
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
defined in [.moon/layers.toml](../.moon/layers.toml):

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
case-only path collisions and the npm key-management SDK ban. Run
`moon run services/daemon:deny apps/cli:deny` for Rust dependency policy
checks. See
[.github/workflows/pull-request.yml](../.github/workflows/pull-request.yml) for
the full list of CI jobs.
