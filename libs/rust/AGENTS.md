Follow these playbook fragments:

- @../../playbook/languages/rust.md
- @../../playbook/topics/testing.md

## Library conventions

These rules cover every crate under `libs/rust/`.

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
