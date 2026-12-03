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
- Issue, pull request and commit text is public: state the full behavior and
  link nothing a reader without access can't open.
- `prettier --check .` and `eslint --max-warnings 0 .` must also pass from
  the repo root, which covers the YAML, JSON and scripts outside the
  projects. The root `.prettierignore` skips only Markdown and generated
  files.

### Releases

- The release PR sets the workspace version, README and skill tags, every
  version-bound deployment reference and `CHANGELOG.md`; it merges last.
- A maintainer runs `moon run services/daemon:deny apps/cli:deny` on
  `main`'s head, then tags and pushes `v<version>`. The workflow checks
  dependencies, smokes both images before any push, attests downloads and
  the manifest, and drafts a release. Each pre-release image push needs the
  user's word; a failure after any image push burns the version. The user
  names the next version; never move or reuse tags.

### Milestone acceptance

A milestone's acceptance checks stay in the repository, so later changes
and releases can rerun them.

- Each deterministic acceptance check must become an automated check before
  the milestone closes: an integration scenario for a contract, an E2E
  journey for a team's workflow, or a deployment check for a release's
  installation and operation.
- A check that depends on a real agent harness and model must live in the
  skill acceptance suite, with its evidence on the acceptance issue. Only
  checks explicitly excluded by that suite stay entirely by hand.
