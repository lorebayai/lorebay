# Lorebay

Lorebay lets a team see what its members' agents did and how they did it.
`lorebayd` stores each agent session as a task with its checkpoints and files,
keeps the team's shared Knowledge, serves the Web API and MCP server, and
forwards every web page, including OAuth consent, to `@lorebay/app`.

## Getting started

`lorebayd` runs on one server host for the whole team. Each person runs the
`lorebay` CLI and an agent harness, Claude Code or Codex, on their own machine,
and both reach the server over HTTPS.

On the server host, follow [the deployment guides](deploy/README.md) to run
`lorebayd` behind nginx HTTPS, as a systemd service or with Docker Compose. The
installer qualifies x86_64 Debian 12 and Ubuntu 26.04; Linux musl archives are
also available for manual use on x86_64 and aarch64. Supply the users file,
domain, certificate, key and private data path, and optionally the org name
and slug. The installer checks the selected archive against the release's
`SHA256SUMS`. Back up the data directory only while `lorebayd` is stopped.

Web pages, agent consent and browser-assisted device sign-in require the
`@lorebay/app` web process, provided by Docker Compose or a two-process setup
with `web_process_url` configured. The native install runs only `lorebayd`
and serves no page.

On each person's machine, get `lorebay` from the same release on Linux, using
`lorebay-$(uname -m)-unknown-linux-musl.tar.gz`, check it against `SHA256SUMS`,
unpack it, and install it with the first command below; elsewhere, use the
second, which needs Rust. A server
whose certificate comes from a private authority needs `SSL_CERT_FILE`, as
[skill/README.md](skill/README.md#usage) describes. Then sign in with `--device`
and create a space:

```bash
install -m 0755 lorebay /usr/local/bin/
cargo install --locked --git https://github.com/lorebayai/lorebay --tag v0.1.4 lorebay-cli
lorebay login --device --server https://lorebay.example.com
lorebay space create Team
```

Install the skill and connect each person's agent as
[skill/README.md](skill/README.md) describes.

To change Lorebay, set up the tools as
[CONTRIBUTING.md](CONTRIBUTING.md#set-up-the-tools) describes.

Every pull request must pass these jobs, then pass them again in the merge queue:

- `format` runs `:format` and `typecheck` runs `:typecheck`.
- `unit` runs one Cargo command for all Rust unit tests when Moon finds an affected Rust test task. The CLI has integration coverage and no unit tests.
- `build` runs web `:build` tasks and the action lockfile check.
- `lint` passes when `lint-crates` and `lint-root` pass. On Rust changes,
  `lint-crates` runs Clippy across the workspace with all targets and the
  server's entity-generation feature. It also runs affected project linters,
  including typed ESLint, and checks crate layers, request cards and entities.
  `lint-root` checks formatting, Markdown links, ESLint outside projects with
  their own lint config, and the lockfile ban on npm key-management SDKs.
- `integration` runs the SQLite scenario suites in four shards. The `daemon` shard runs `services/daemon`, `cli` runs `apps/cli`, `server` runs `libs/rust/renderer` and `libs/rust/server`, and `rest` runs the remaining crates.
  `integration-postgres` runs `server` and `rest` on Postgres 18 on both events and adds `daemon` in the merge queue.
  The batched shards (`daemon`, `cli` and `rest`) use `root:integration-batch` or `root:integration-postgres-batch` to group affected projects into as few Cargo runs as their features allow.
  The `server` shard runs its affected projects' own tasks. Each job requires all its scheduled shards to pass.
- `deny`: `moon run services/daemon:deny apps/cli:deny` with `CI` empty; checks
  dependency advisories, bans, licenses and sources for both executables, and
  runs `bash ci/check-ring-ban.sh` to reject `ring` anywhere in the workspace
  dependency graph across all targets and dependency kinds.

Run a job's checks locally with the command its step runs, such as `moon run root:integration-batch -- rest`
or `cargo test --workspace --exclude lorebay-cli --lib --bins --locked --features lorebay-server/entity-generation`.

## Repository layout

- `apps/`: `cli/`, the Rust crate that builds the `lorebay` command-line
  client, and `app/`, the web host package of the self-hosted server.
- `ci/`: CI scripts.
- `deploy/`: installation guides, shared nginx policy and certificate tools.
- `docs/`: the user manuals, listed in its README.
- `libs/`: the Rust crates in `rust/`, among them the library crates and the
  migrations, and the shared TypeScript web packages in `ts/`.
- `playbook/`: conventions for coding agents, imported from `AGENTS.md`
  files.
- `services/`: `daemon/`, the Rust crate that builds the `lorebayd`
  executable.
- `skill/`: the agent skill Lorebay ships, which tells agents how to record
  their work in a space.
- `tests/`: team journeys, deployment qualification and real-harness skill
  acceptance scenarios.

## Docs

Start at the [manual index](docs/README.md).

## License

Lorebay is licensed under the [Apache License, Version 2.0](LICENSE).

Unless you explicitly state otherwise, any contribution intentionally
submitted for inclusion in Lorebay by you, as defined in the Apache-2.0
license, shall be licensed as above, without any additional terms or
conditions.
