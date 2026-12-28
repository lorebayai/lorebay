# Lorebay

Lorebay lets a team see what its members' agents did and how they did it.
`lorebayd` stores each job an agent does as a task with its checkpoints and files,
keeps the team's shared Knowledge, serves the Web API and MCP server, and
forwards every web page, including OAuth consent, to `@lorebay/app`.

## Getting started

`lorebayd` runs on one server host for the whole team. Each person runs the
`lorebay` CLI and an agent harness (Claude Code, Codex or Antigravity) on their
own machine, and both reach the server over HTTPS.

On the server host, follow [the deployment guides](deploy/README.md) to run
`lorebayd` behind nginx HTTPS, as systemd services or with Docker Compose. The
installer qualifies x86_64 Debian 12 and Ubuntu 26.04; Linux musl archives are
also available for manual use on x86_64 and aarch64. Supply the users file,
domain, certificate, key and private data path, and optionally the org name
and slug. The installer checks the selected archives against the release's
`SHA256SUMS`. Back up the data directory only while `lorebayd` is stopped.

Both installation guides run `lorebayd` and the `@lorebay/app` web process,
which serves agent consent, device sign-in and the pages where people approve
what agents ask; without it an ask is refused. Native installs need Node.js 26.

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

Connect each person's tool with the message on Lorebay's Agents page. The plugin, which adds
the skill, is a separate choice that [skill/README.md](skill/README.md) describes.

To change Lorebay, set up the tools as
[CONTRIBUTING.md](CONTRIBUTING.md#set-up-the-tools) describes.

Every pull request must pass these jobs, then pass them again in the merge queue:

- `format` runs `:format` and `typecheck` runs `:typecheck`.
- `unit` runs workspace Rust unit tests outside the CLI when a Rust test task is affected.
- `build` runs web `:build` and `:build-storybook` tasks (`language!=rust`) and the action lockfile check.
- `lint` passes when `lint-crates`, `lint-root`, `lint-web` and `entities` pass: `lint-crates`
  runs workspace Clippy and `ci/check-untranslated.sh` on Rust changes, plus `crate-layers` and `request-card`;
  `lint-root` runs `root:lint` (formatting, Markdown links, root ESLint, npm key-management SDK ban)
  and affected non-Rust `:lint`, `:check`, `:plugin` and `:stylelint` tasks outside `libs/ts`, whose
  `:lint` and `:stylelint` run in `lint-web`; `entities` runs affected `root:entities-check-*` tasks on Postgres 18.
- `integration` runs the SQLite parts in [`.moon/ci-jobs.toml`](.moon/ci-jobs.toml)
  with `root:integration-batch` (`cli` also runs `cargo test --package lorebay-cli --bins --locked`).
  `integration-postgres` runs `server`, `core` and `libs` on Postgres 18 with
  `root:integration-postgres-batch` and adds the four daemon parts in the merge queue.
- `deny` runs `moon run services/daemon:deny apps/cli:deny` with `CI` empty and
  `bash ci/check-ring-ban.sh` (no `ring` in the workspace), then
  `bash ci/check-converter-c-ban.sh` (no C/C++ builds in preview converters).
- `ci` runs `python3 -B ci/check-ci.py` to require every job to pass, reject cancelled runs, and check
  `needs`, job timeouts, matrices and `.moon/ci-jobs.toml`. Its summary lists each job's minutes, and
  it warns, without failing, about a job over 12 minutes and a test over 60 seconds.

After a merge to `main` that changes the plugin or the workspace version,
`stamp-skill-plugin.yml` writes the plugin version and pushes it to `main`.

Run a job's checks locally with the command its step runs, such as `moon run root:integration-batch -- libs`
or `cargo test --workspace --exclude lorebay-cli --lib --bins --locked --features lorebay-server/entity-generation`.

## Repository layout

- `apps/`: `cli/`, the Rust crate that builds the `lorebay` command-line
  client, and `app/`, the web host package of the self-hosted server.
- `ci/`: CI scripts.
- `deploy/`: installation guides, shared nginx policy and certificate tools.
- `docs/`: the user manuals, listed in its README.
- `libs/`: the Rust crates in `rust/`, among them the library crates and the
  migrations, and the shared TypeScript web packages in `ts/`.
- `playbook/`: conventions for coding agents, imported from `AGENTS.md` files.
- `services/`: `daemon/`, the Rust crate that builds the `lorebayd` executable.
- `skill/`: the agent skill Lorebay ships, which tells agents how to record
  their work in a space.
- `tests/`: team journeys, deployment qualification and real-harness skill
  acceptance scenarios.

## Docs

Start at the [manual index](docs/README.md).

## License

Lorebay is licensed under the [Apache License, Version 2.0](LICENSE).

Unless you explicitly state otherwise, any contribution intentionally submitted
for inclusion in Lorebay by you, as defined in the Apache-2.0 license, shall be
licensed as above, without any additional terms or conditions.
