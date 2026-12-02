# lorebay-core

Core operations, authorization rules, and interfaces for tenants, their
people, spaces and their content. With `lorebay-types`,
`lorebay-core-migration` and `lorebay-mcp` it forms the library: the features
every product shares, namely tenants, spaces, tasks, checkpoints, files,
Knowledge, requests and the MCP tools. Lorebay is the first product built on
it, and a project in another repository depends on the crates it needs.

## Usage

| Crate | Holds | Depend on it when |
| --- | --- | --- |
| `lorebay-types` | The secret type, SHA-256 hashing, the cursor codec and time conversion; no database, MCP or async dependency | You need only these, as a command-line client that keeps a token secret does |
| `lorebay-core` | The operations, their rules, the interfaces a product implements and the data layer | You build a product that serves spaces and their content |
| `lorebay-core-migration` | The library's schema migrations and its `Migrator` | You depend on core: the product applies the library's schema |
| `lorebay-mcp` | The MCP tools and the router a product mounts | Your product also serves agents over MCP; a product without MCP depends on core and migration only |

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
repository pins. Use the releases of the public dependencies that the
library architecture names.

Implement the four interfaces and construct a `LibraryState`. Feed tenant people
through its handed-transaction operations; usernames and names come from these
records. Apply the
library's `Migrator::up_in_transaction` inside the product's locked startup
transaction before any product migration and before running any operation.
Product transactions own commit and rollback.
The root [CHANGELOG.md](../../../CHANGELOG.md) lists what changed.

Run `moon run libs/rust/core:format libs/rust/core:lint libs/rust/core:build`
from the workspace root; `lint` also runs the crate layer check.
Run the Postgres and SQLite scenarios with
`moon run libs/rust/core:integration`. They need
Postgres on `127.0.0.1:55432`; without it the tests fail and print the
command that starts it.
Run `moon run libs/rust/core-migration:generate-entities` to regenerate the
core entities from a disposable database.

## Docs

Start at the [library docs overview](../../../lib/docs/overview.md).
