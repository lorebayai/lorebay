# Lorebay

Lorebay lets a team see what its members' agents did and how they did it.
`lorebayd` stores each agent job as a task with checkpoints and files, keeps
shared Knowledge, serves the Web API and MCP server, and forwards every web
page—including OAuth consent and approvals—to `@lorebay/app`.

## Getting started

`lorebayd` and `@lorebay/app` run on one server host for the whole team; each
person runs `lorebay` and an agent harness (Claude Code, Codex or Antigravity)
locally over HTTPS.

- **Run / Self-host:** follow [deploy/README.md](deploy/README.md) (systemd or
  Docker Compose behind nginx) or
  [docs/server/set-up/install.md](docs/server/set-up/install.md).
- **CLI and agents:** on Linux, get
  `lorebay-$(uname -m)-unknown-linux-musl.tar.gz` from the same release, check
  `SHA256SUMS`, unpack and run the first command; elsewhere, build with Rust
  using the second (set `SSL_CERT_FILE` per
  [skill/README.md](skill/README.md#configuration) for a private CA). Sign in,
  create a space and connect from the Agents page (optional skill plugin:
  [skill/README.md](skill/README.md)):

  ```bash
  install -m 0755 lorebay /usr/local/bin/
  cargo install --locked --git https://github.com/lorebayai/lorebay \
    --tag v0.1.4 lorebay-cli
  lorebay login --device --server https://lorebay.example.com
  lorebay space create Team
  ```

- **Contribute:** set up tools in
  [CONTRIBUTING.md](CONTRIBUTING.md#set-up-the-tools); pull request and
  merge-queue jobs live in
  [pull-request.yml](.github/workflows/pull-request.yml).

## Repository layout

- `apps/`: `cli/` (`lorebay` client), `app/` (`@lorebay/app` web host) and
  `docs/` (`@lorebay/docs`, the user-manual site).
- `ci/`: CI checks, entity-generation and toolchain scripts.
- `deploy/`: systemd and Docker Compose guides, nginx policy and TLS tools.
- `docs/`: the user manual, shown as a website by `apps/docs`
  ([index](docs/README.md)).
- `libs/`: shared Rust crates (`rust/`) and TypeScript packages (`ts/`).
- `playbook/`: conventions for coding agents, imported from `AGENTS.md`.
- `services/`: `daemon/`, the Rust crate that builds `lorebayd`.
- `skill/`: the agent skill teaching agents how to record work.
- `tests/`: E2E journeys, deployment qualification and skill suites.

## Docs

Start at the [manual index](docs/README.md), or jump by reader goal:

### Run / Self-host

[Install](docs/server/set-up/install.md) · [Deploy](deploy/README.md) ·
[All settings](docs/reference/server-owners/configuration.md) ·
[Accounts](docs/server/set-up/accounts.md) ·
[Health and errors](docs/server/keep-running/health-and-errors.md) ·
[Server errors](docs/server/keep-running/server-errors.md) ·
[Back up and restore](docs/server/keep-running/back-up-and-restore.md) ·
[Update](docs/server/keep-running/update.md) ·
[Security](docs/server/set-up/security.md) ·
[HTTPS](docs/server/set-up/https.md) ·
[Troubleshooting](docs/start/first-hour/troubleshooting.md)

### Reference

[Words we use](docs/start/before-you-begin/words.md) ·
[Rules](docs/reference/agent-builders/rules.md) ·
[Roles](docs/use/team/roles.md) ·
[Connect your AI](docs/connect/index.md) ·
[CLI](docs/reference/scripts/cli.md) ·
[MCP tools](docs/reference/agent-builders/mcp.md) ·
[Web API](docs/reference/scripts/web-api.md) ·
[How search works](docs/reference/agent-builders/search.md) ·
[Data and privacy](docs/server/internals/data.md) ·
[Account commands](docs/server/internals/account-commands.md)

### Contribute / Architecture

[Contributing](CONTRIBUTING.md) ·
[Extending Lorebay](libs/rust/server/EXTENDING.md) ·
[CI workflow](.github/workflows/pull-request.yml)

## License

Lorebay is licensed under the [Apache License, Version 2.0](LICENSE).

Unless you explicitly state otherwise, any contribution intentionally submitted
for inclusion in Lorebay by you, as defined in the Apache-2.0 license, shall be
licensed as above, without any additional terms or conditions.
