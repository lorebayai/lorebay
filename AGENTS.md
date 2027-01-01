Follow these playbook fragments:

- @playbook/core/code-comments.md
- @playbook/core/contribution.md
- @playbook/core/documentation.md
- @playbook/core/issues.md

Repository orientation:

- @README.md

## Repository conventions

- Tests exist only in Rust crates and the test suites under `tests/`,
  written to [testing.md](playbook/topics/testing.md). The web pages and dev
  tooling have no tests; type checks and lint cover them.
- Before planning, building or reviewing UI, read
  [ui-workflow.md](playbook/topics/ui-workflow.md), even when working outside
  the UI folders.
- Issue, pull request and commit text is public: state the full behavior and
  link nothing a reader without access can't open.
- `moon run root:lint` must pass in CI. It runs `prettier --check .`,
  `eslint --max-warnings 0 .` and `lychee --offline '**/*.md'` from the repo
  root, which covers the YAML, JSON and scripts outside the projects and
  the local links in Markdown files. The root `.prettierignore` skips only
  Markdown and generated files.
  The task also bans npm key-management SDKs in `pnpm-lock.yaml` and fails
  when two tracked paths, or their folders, differ only by case, or a file is
  named `agents.md`, `claude.md` or `readme.md` in another case.

### Rust workspace

- Libraries live in `libs/rust/<name>/`, the server executable in
  `services/<name>/` and command-line clients in `apps/<name>/`. The root
  `Cargo.toml` workspace `members` lists `libs/rust/*` and each service and
  app folder. See the [repository layout](README.md#repository-layout).
- A crate is named `lorebay-<folder>`, such as `lorebay-core` for
  `libs/rust/core/` and `lorebay-daemon` for `services/daemon/`. One crate
  serves one kind of work; a crate's migrations live in their own crate,
  `lorebay-<owner>-migration`, or in its `src/migration/`.
- A crate's normal dependencies sit in its own layer or lower;
  `lorebay-daemon` and `lorebay-cli` never depend on each other.
  [.moon/layers.toml](.moon/layers.toml) gives every crate its layer, and
  `moon run root:crate-layers` checks it. `lorebay-testkit` is a
  dev-dependency only, and its own dependencies follow its layer. A new
  crate adds its line there.
- The repo's `deny` tasks run with
  `moon run services/daemon:deny apps/cli:deny`.
- `rust-toolchain.toml` pins one stable Rust release, and `rust-version` in
  `[workspace.package]` names the same release. A toolchain bump changes
  both, and the minimum Rust release in [core/README.md](libs/rust/core/README.md),
  in one pull request, whose title marks it breaking.

### Releases

- The release PR sets the workspace version, README and skill tags, every
  version-bound deployment reference; it merges last.
- Nothing updates `skill/.claude-plugin/plugin.json` automatically; the release
  gate checks its `version` line with `--check-version`.
- A maintainer runs `moon run services/daemon:deny apps/cli:deny` on
  `main`'s head, checks that Nightly passed on that commit, then tags and
  pushes `v<version>`. The workflow checks dependencies, smokes both images,
  and runs the nightly suite on the tagged commit and the deployment suite on
  the release's files before any push. It then pushes both images, attests
  downloads and the manifest, and drafts a release. After a flaky failure
  before push, use **Re-run failed jobs**, which keeps the built files. Each
  pre-release image push needs the user's word; a failure after any image push
  burns the version. The user names the next version; never move or reuse tags.
- A release's notes are the notes GitHub generates from the pull request
  titles since the last tag.

### Milestone acceptance

A milestone's acceptance checks stay in the repository, so later changes
and releases can rerun them.

- Each deterministic acceptance check that
  [testing.md](playbook/topics/testing.md#when-a-change-needs-a-test) requires
  a test for must become an automated check before the milestone closes: an
  integration scenario for a contract, an E2E journey for a team's workflow, or
  a deployment check for a release's installation and operation.
- A check that depends on a real agent harness and model must live in the
  skill acceptance suite, with its evidence on the acceptance issue. Only
  checks explicitly excluded by that suite stay entirely by hand.
