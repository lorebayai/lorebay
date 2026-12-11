# lorebay-core

Core operations, authorization rules, and interfaces for tenants, their
people, spaces and their content. With `lorebay-types`,
`lorebay-database` and `lorebay-mcp` it forms the library: the features
every Host shares, namely tenants, spaces, tasks, checkpoints, files,
Knowledge, requests and the MCP tools. `lorebayd` is the first Host built on
it, and a Host in another repository depends on the crates it needs.

## Usage

| Crate | Holds | Depend on it when |
| --- | --- | --- |
| `lorebay-types` | The secret type, SHA-256 hashing, the cursor codec and time conversion; no database, MCP or async dependency | You need only these, as a command-line client that keeps a token secret does |
| `lorebay-core` | The operations, their rules, the interfaces a Host implements and the data layer | You build a Host that serves spaces and their content |
| `lorebay-database` | Database connections and the locked migration runner | Your Host applies Core and Host migrations |
| `lorebay-mcp` | The MCP tools and the router a Host mounts | Your Host also serves agents over MCP |
| `lorebay-server` | The complete OSS migrator and server builder | Your Host applies the OSS set or builds on the server |

Knowledge submissions store a parent request and individual proposals. Task
agents append to their task's open request; taskless calls form their own
batch, and each person's proposal opens a separate request. A create reserves
its entry ID, K-key and path immediately. Only approved versions enter normal
Knowledge lists and agent reads. Declining a never-approved create frees its
path while preserving its identity in request history.

Each opening rotates among active space Owners and Admins. Membership and
person departure pass requests on in the same transaction. Hosts set real
`takes_ownerless` grants with `change_person_grants`; when the last Owner
leaves the org, Core promotes active Admins, otherwise first takers, otherwise
fallback takers. Without an eligible successor, the space stays ownerless
and requests stay open without an assignee; current members retain their
existing read and
per-proposal decision permissions.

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

Use `sqlite` for SQLite. Build with Rust 1.100 or later, the release this
repository pins. Use the releases of the public dependencies that the root
[Cargo.toml](../../../Cargo.toml) pins under `[workspace.dependencies]`.

Construct `LibraryState` with the three interfaces. Feed tenant people through
handed-transaction operations. `NewTenant` takes an ID and optional creator;
creation, changes and deletion take an optional caller.
Host-only `delete_tenant` takes an `ErasureRegistry`, is its entry's sole
operation, erases the tenant's root scope key and re-erases deleted tenants;
`delete_personal_namespace` also frees the namespace's slugs for account
deletion. Tenant slugs use the shared reserved list and resolve only while
current. Org renames release old slugs at commit; Personal renames reserve
old usernames without resolution until Auth finishes profile propagation.
Hosts pass the actual `TenantKind` to `change_tenant`. Names take at most 100
characters. Core's `migrations()` returns its create migrations. Hosts get
`OssMigrator` from `lorebay-server` and register their migrator through
`HostMigrations::of::<M>()` on `ServerBuilder::migrations`. A Host assembling
its own server calls `lorebay_database::migrate` with that OSS migrator and its
host descriptor before operations. The runner owns locking, commit and rollback.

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

The OSS migrator creates the event log's and jobs' tables. Call
`register_positions` at startup to save each log consumer's first position
before accepting writes or starting process roles. `EventLog::append` records
events with exactly one tenant or account and calls in-write consumers with
assigned positions, stored timestamps, and ascending unique recipient IDs.
Propagate append errors to roll back the enclosing write. Read the log from the
pool or a transaction with no pending event appends. Run a `LogConsumerJob` for
each `ChangeConsumer` with a `LogHandler`. It resumes from the saved position
under the handler's lease class and key and fences stale epochs and handler
versions, even while idle. Handler data errors retry and park the event.
Database outages stop the run and leave the event pending. The handler publishes
after commit and reconstructs scoped resyncs for unpublished log and replay
progress under the current lease. A new holder recovers inherited log and
parked publication before applying more events. For a backlog skip, it calls
`event_scopes`, the bounded read of tenant and space scopes. Resync every live
stream on every process when the read returns `EventScopes::TooMany`. `jobs()`
includes `EventRetentionJob` with key 8 in the library lease class. The job
keeps events for at least 90 days and deletes only behind the applied,
published, and pending parked progress floors. Keep a moment's names with
`keep_moment_facts` in its write, before the event's append; `moment_facts`
answers them by event ID to its recipients and audit readers. The job releases
them once the event is gone and no audit entry holds them.

Run `moon run libs/rust/core:format libs/rust/core:lint libs/rust/core:build`
from the root; `lint` checks crate layers. Run
`moon run libs/rust/core:integration` (Postgres needs Docker) for scenarios,
and `moon run libs/rust/core:generate-entities` to regenerate entities.
