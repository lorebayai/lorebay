# lorebay-core

Core manages tenant people, spaces, tasks, checkpoints, files, Knowledge,
requests, versioned Rule marks, shares, Rules lists, waiter rotation and
departures. Hosts embed it (directly or through `lorebay-server`) and supply
`CallerPolicy`, `CallerResolver`, `Entitlements`, `reach`, `takes_ownerless`
and Space-role caps; names and attribution need no Auth tables.

## Usage

```bash
moon run libs/rust/core:format libs/rust/core:lint libs/rust/core:build
moon run root:crate-layers
moon run libs/rust/core:integration          # SQLite
moon run libs/rust/core:integration-postgres # Postgres (Docker)
moon run root:generate-entities-core
```

Pin all Lorebay crates to one full commit SHA, enable `postgres` or `sqlite` on
driver crates, and build with **Rust 1.101 or later** (see the root
[workspace manifest](../../../Cargo.toml)):

| Crate | Holds | Depend on it when |
| --- | --- | --- |
| `lorebay-types` | Secret wrapper, SHA-256 hashing, cursor codec, time helpers | You need only shared primitives (no DB, MCP or async) |
| `lorebay-core` | Domain operations, Host traits, data layer, preview converters | You build a Host serving spaces and content |
| `lorebay-database` | Database connections and locked migration runner | Your Host applies Core and Host migrations |
| `lorebay-mcp` | MCP tools and mountable router | Your Host serves agents over MCP |
| `lorebay-server` | Complete `OssMigrator` and `ServerBuilder` | Your Host applies the OSS set or builds on the server |

```toml
[dependencies]
lorebay-core = { git = "https://github.com/lorebayai/lorebay", rev = "<commit>", features = ["postgres"] }
lorebay-database = { git = "https://github.com/lorebayai/lorebay", rev = "<commit>", features = ["postgres"] }
lorebay-mcp = { git = "https://github.com/lorebayai/lorebay", rev = "<commit>", features = ["postgres"] }
lorebay-server = { git = "https://github.com/lorebayai/lorebay", rev = "<commit>", features = ["postgres"] }
lorebay-types = { git = "https://github.com/lorebayai/lorebay", rev = "<commit>" }
```

## Invariants

- Call `run_image_child()` first in a Host's `main()` before CLI parsing,
  config loading or starting Tokio, and return any `Some(result)`.
- Call `register_positions` before writes; register Host migrations through
  `ServerBuilder::migrations(HostMigrations::of::<M>())` or
  `lorebay_database::migrate`.
- Name any Host purge function that reads `space_tenant` or `space_person` to
  sort before `tenant.`, so it runs before `tenant_purge_functions()`.
- Take `lock_tenant_for_person_change` before selecting restoration candidates
  or counting Private spaces on `CreateSpace`; tenant-scoped child writes hold
  the live tenant's key-share lock through commit.
- A Personal namespace keeps one person ID even after removal; `delete_tenant`
  must run as its erasure entry's sole operation.

## Docs

- [Extending Lorebay](../../../docs/extending.md): Host ports, hooks,
  registries and the worked reference host.
- [Configuration reference](../../../docs/configuration.md),
  [Rules](../../../docs/rules.md) and
  [Data and privacy](../../../docs/data.md): limits, roles, sealing and erasure
  contracts.
- Public API contracts (including the 8 `ServerWordPlace` variants,
  `WriteSubject`, `CallerPolicy`, `EventLog` and departure hooks) live in
  rustdoc: `cargo doc --no-deps --locked -p lorebay-core`.
