# lorebay-core

Core operations, authorization rules, and interfaces for tenants, their
people, spaces and their content. With `lorebay-types`,
`lorebay-core-migration` and `lorebay-mcp` it forms the library: the features
every Host shares, namely tenants, spaces, tasks, checkpoints, files,
Knowledge, requests and the MCP tools. `lorebayd` is the first Host built on
it, and a Host in another repository depends on the crates it needs.

## Usage

| Crate | Holds | Depend on it when |
| --- | --- | --- |
| `lorebay-types` | The secret type, SHA-256 hashing, the cursor codec and time conversion; no database, MCP or async dependency | You need only these, as a command-line client that keeps a token secret does |
| `lorebay-core` | The operations, their rules, the interfaces a Host implements and the data layer | You build a Host that serves spaces and their content |
| `lorebay-core-migration` | The library's schema migrations and its `Migrator` | You depend on core: the Host applies the library's schema |
| `lorebay-mcp` | The MCP tools and the router a Host mounts | Your Host also serves agents over MCP; a Host without MCP depends on core and migration only |

Core brings in types. Pin every library crate you use to the same full
commit SHA with `rev`, and enable the database feature you need on the
crates that select a driver. For Postgres, with all four:

```toml
[dependencies]
lorebay-core = { git = "https://github.com/lorebayai/lorebay", rev = "<commit>", features = ["postgres"] }
lorebay-core-migration = { git = "https://github.com/lorebayai/lorebay", rev = "<commit>", features = ["postgres"] }
lorebay-mcp = { git = "https://github.com/lorebayai/lorebay", rev = "<commit>", features = ["postgres"] }
lorebay-types = { git = "https://github.com/lorebayai/lorebay", rev = "<commit>" }
```

Use `sqlite` for SQLite. Build with Rust 1.100 or later, the release this
repository pins. Use the releases of the public dependencies that the root
[Cargo.toml](../../../Cargo.toml) pins under `[workspace.dependencies]`.

Implement the four interfaces and construct a `LibraryState`. Feed tenant people
through its handed-transaction operations; usernames and names come from these
records. Apply the
library's `Migrator::up_in_transaction` inside the Host's locked startup
transaction before any Host migration and before running any operation.
Host transactions own commit and rollback.
The root [CHANGELOG.md](../../../CHANGELOG.md) lists what changed.

For the event log, apply `lorebay_core::migrations()` and
`lorebay_jobs::migrations()` alongside the domain `Migrator` before using
the runtime. Call `register_positions` at startup to save each log
consumer's first position before accepting writes or starting process roles.
`EventLog::append` records events with exactly one tenant or account and
calls in-write consumers with assigned positions, stored timestamps, and
ascending unique recipient IDs.
Propagate append errors to roll back the enclosing write. Read the log
from the pool or a transaction with no pending event appends.
Run a `LogConsumerJob` for each `ChangeConsumer` with a `LogHandler`. It
resumes from the saved position under the handler's lease class and key and
fences stale epochs and handler versions. Handler data errors retry and park
the event. Database outages stop the run and
leave the event pending. The handler publishes after commit and reconstructs
scoped resyncs for unpublished log and replay progress under the current
lease. A new holder recovers inherited log and parked publication before
applying more events. For a backlog skip, it calls
`event_scopes`, the bounded read of tenant and space scopes. Resync every
live stream on every process when the read returns `EventScopes::TooMany`.
`jobs()` includes `EventRetentionJob` with key 8 in the library lease class.
The job keeps events for at least 90 days and deletes only behind the applied,
published, and pending parked progress floors.

Run `moon run libs/rust/core:format libs/rust/core:lint libs/rust/core:build`
from the workspace root; `lint` also runs the crate layer check.
Run the Postgres and SQLite scenarios with
`moon run libs/rust/core:integration`. The Postgres scenarios need Docker.
The test kit starts a Postgres 18.7 container on demand and keeps it running
while any scenario in the test process holds a database.
Run `moon run libs/rust/core-migration:generate-entities` to regenerate the
core entities from a disposable database.
