# lorebay-core

Core operations for tenant people, spaces, tasks, checkpoints, files,
Knowledge and requests, with waiting lists, identities and grouped files.
It rotates waiters and handles departures. Hosts supply `takes_ownerless`
grants; `lorebayd` is the first Host.

## Usage

| Crate | Holds | Depend on it when |
| --- | --- | --- |
| `lorebay-types` | The secret type, SHA-256 hashing, the cursor codec and time conversion; no database, MCP or async dependency | You need only these, as a command-line client that keeps a token secret does |
| `lorebay-core` | The operations, their rules, the interfaces a Host implements and the data layer | You build a Host that serves spaces and their content |
| `lorebay-database` | Database connections and the locked migration runner | Your Host applies Core and Host migrations |
| `lorebay-mcp` | The MCP tools and the router a Host mounts | Your Host also serves agents over MCP |
| `lorebay-server` | The complete OSS migrator and server builder | Your Host applies the OSS set or builds on the server |

Core brings in `lorebay-types` and `lorebay-storage`. Pin every library crate
you use to the same full commit SHA with `rev`, and enable the database feature
you need on the crates that select a driver. For Postgres, with all five:

```toml
[dependencies]
lorebay-core = { git = "https://github.com/lorebayai/lorebay", rev = "<commit>", features = ["postgres"] }
lorebay-database = { git = "https://github.com/lorebayai/lorebay", rev = "<commit>", features = ["postgres"] }
lorebay-mcp = { git = "https://github.com/lorebayai/lorebay", rev = "<commit>", features = ["postgres"] }
lorebay-server = { git = "https://github.com/lorebayai/lorebay", rev = "<commit>", features = ["postgres"] }
lorebay-types = { git = "https://github.com/lorebayai/lorebay", rev = "<commit>" }
```

Use `sqlite` for SQLite. Build with pinned Rust 1.100 or later and the root
[Cargo.toml](../../../Cargo.toml) `[workspace.dependencies]`.

Construct `LibraryState` with the three interfaces and feed tenant people
through handed-transaction operations. `NewTenant` takes an ID and optional
creator; creation, changes and deletion take an optional caller.
Host-only `delete_tenant` takes an `ErasureRegistry` as its entry's sole
operation, erases the tenant's root scope key and re-erases deleted tenants;
`delete_personal_namespace` also frees its slugs for account deletion. Tenant
slugs use the shared reserved list and resolve only while current. Org renames
release old slugs at commit; Personal renames reserve old usernames without
resolution until Auth finishes profile propagation. Hosts pass the actual
`TenantKind` to `change_tenant`. Names take at most 100 characters. Core's
`migrations()` returns its create migrations. Hosts get `OssMigrator` from
`lorebay-server` and register their migrator with `HostMigrations::of::<M>()`
on `ServerBuilder::migrations`, or call `lorebay_database::migrate` with both
before operations. The runner owns locking, commit and rollback.

`run_write` runs one operation and forwards its complete ordered records. For a
handed transaction, retain the outcome and call `finish_write` with its records;
a host with no Core change passes an empty collection. File and task deletions
record durable bytes rows; storage jobs purge them. Records carry the target
scope and per-object containment; no-ops give none. File rows keep real refs.

People retain their first-added time and historical names after removal.
Only active usernames are unique in a tenant. Rejoining the same person ID
and name preserves that history, takes the username the Host passes and
clears `left`; administrative removal sets it false. Username filters
prefer an active person, otherwise a sole historical identity. Several
historical matches give no single-person match.
Hosts supply `Caller.tenant_kind`, its `org_role` (None for Personal), and
`LibrarySettings.web_base`. `read_namespace` returns identity, canonical web
address, org role and `CallerPolicy::permissions` in its read transaction.
Hosts supply the target kind to `add_person`.
A personal namespace keeps one person ID, even after removal. Hosts take
`lock_tenant_for_person_change` before selecting restoration candidates;
person writers hold that same lock through commit. Tenant-scoped access requires
a live tenant; ordinary child writes hold its key-share lock through commit.

The OSS migrator creates event log and job tables. Call `register_positions`
at startup before accepting writes or starting process roles. `EventLog::append`
records events for one tenant or account and calls in-write consumers with
positions, timestamps and unique ascending recipient IDs; propagate append
errors to roll back the write. Read the log from the pool or a transaction
with no pending appends. Run a `LogConsumerJob` per `ChangeConsumer` with a
`LogHandler` to resume from the saved position under its lease and key,
fencing stale epochs and versions while idle. Handler data errors retry and
park; DB outages stop the run. The handler publishes after commit and rebuilds
scoped resyncs under the current lease; a new holder recovers inherited log and
parked publication first. Backlog skips call `event_scopes`, resyncing every
live stream on `TooMany`. `jobs()` includes `EventRetentionJob` (key 8), keeping
90+ days behind the applied, published and pending parked floors. Keep moment
names with `keep_moment_facts` before append (`moment_facts` serves recipients
and audit readers) until the event is purged and unreferenced by audit.

Core exports `VENDORS` and `derive_vendor_mark` to classify OAuth clients as
`verified`, `declared` or `self_described`.
`Caller` carries stable `AgentIdentity` independently of its connection.
An agent's active space membership is capped by its sponsor's current role.
Names and attribution need no Auth tables; pending joins retain approvals.
Any active space Owner or Admin can decide the space's pending join
approval; the assigned lead still receives its wait and notices. Named
Host approvals remain independent, and one person cannot give two OKs.
`ServerWords` replaces or suppresses five Host instruction places.
`create_space_for_agent` makes the sponsor Owner and admits the named agent;
`remove_agent_for_sponsor` requires `manage_agents` when naming a sponsor.
`LibraryState::permissions` reads the Host's hook in an existing transaction.

Run `moon run libs/rust/core:format libs/rust/core:lint libs/rust/core:build`
from the root, and `moon run root:crate-layers` to check crate layers. Use
`moon run libs/rust/core:integration` (SQLite) and
`moon run libs/rust/core:integration-postgres` (PostgreSQL); both need Docker.
Run `moon run root:generate-entities-core` to regenerate entities.
