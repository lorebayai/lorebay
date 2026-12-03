Follow these playbook fragments:

- @../../playbook/languages/rust.md
- @../../playbook/topics/testing.md

## Library conventions

These rules cover every crate under `libs/rust/`.

- Libraries live in `libs/rust/<name>/`, the server executable in
  `services/<name>/` and command-line clients in `apps/<name>/`. The root
  `Cargo.toml` workspace `members` lists `libs/rust/*` and each service and
  app folder. See the [repository layout](../../README.md#repository-layout).
- A crate is named `lorebay-<folder>`, such as `lorebay-core` for
  `libs/rust/core/` and `lorebay-daemon` for `services/daemon/`. One crate
  serves one kind of work; a crate's migrations live in their own crate,
  `lorebay-<owner>-migration`, or in its `src/migration/`.
- A crate's normal dependencies sit in lower layers only.
  [.moon/layers.toml](../../.moon/layers.toml) gives every crate its layer
  and the few same-layer dependencies allowed, and
  `moon run libs/rust/core:lint` checks it. A new crate adds its line there.
- The repo's `deny` tasks run with
  `moon run services/daemon:deny apps/cli:deny`.
- `rust-toolchain.toml` pins one stable Rust release, and `rust-version` in
  `[workspace.package]` names the same release. A toolchain bump changes
  both, and the minimum Rust release in [core/README.md](core/README.md),
  with a breaking entry in [CHANGELOG.md](../../CHANGELOG.md), in one pull
  request.
- The library names nothing of one Host, so any Host can build on it.
- The library's public API is its contract with every Host that depends
  on it. Each of these is a breaking change:
  - removing or changing a public item, re-export, public field or feature;
  - removing or changing an error variant a Host can match on;
  - changing a migration a Host has applied;
  - changing behavior a Host observes through the public API;
  - a new major release of a dependency whose types the public API exposes;
  - raising the minimum Rust version.
- Features stay additive.
- Every change a Host can observe adds an entry under `## Unreleased` in
  the root [CHANGELOG.md](../../CHANGELOG.md), in the same pull request,
  and marks a breaking change as breaking.
