Follow these playbook fragments:

- @../../../playbook/topics/seaorm.md

## Library conventions

These rules cover the library's crates: `lorebay-types`, `lorebay-core`,
`lorebay-core-migration` and `lorebay-mcp`.

- The library names nothing of one product, as
  [Library architecture](../../../lib/docs/architecture/library.md#14-rules-for-library-code)
  states.
- The library's public API is its contract with every product that depends
  on it. Each of these is a breaking change:
  - removing or changing a public item, re-export, public field or feature;
  - removing or changing an error variant a product can match on;
  - changing a migration a product has applied;
  - changing the behavior a contract under
    [lib/docs/contracts/](../../../lib/docs/contracts/) states;
  - a new major release of a public dependency
    ([Library architecture](../../../lib/docs/architecture/library.md#41-database-backends-and-dependencies));
  - raising the minimum Rust version.
- Features stay additive and follow
  [Library architecture](../../../lib/docs/architecture/library.md#41-database-backends-and-dependencies).
- Every change a product can observe adds an entry under `## Unreleased` in
  the root [CHANGELOG.md](../../../CHANGELOG.md), in the same pull request,
  and marks a breaking change as breaking.
