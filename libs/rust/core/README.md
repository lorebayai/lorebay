# lorebay-core

Core manages tenant people, spaces, tasks, checkpoints, files, Knowledge,
requests, versioned Rule marks, shares and Rules lists. It rotates waiters and
handles departures. Hosts supply `takes_ownerless`; `lorebayd` is the first Host.

## Usage

| Crate | Holds | Depend on it when |
| --- | --- | --- |
| `lorebay-types` | The secret type, SHA-256 hashing, the cursor codec and time conversion; no database, MCP or async dependency | You need only these, as a command-line client that keeps a token secret does |
| `lorebay-core` | The operations, their rules, the interfaces a Host implements and the data layer | You build a Host that serves spaces and their content |
| `lorebay-database` | Database connections and the locked migration runner | Your Host applies Core and Host migrations |
| `lorebay-mcp` | The MCP tools and the router a Host mounts | Your Host also serves agents over MCP |
| `lorebay-server` | The complete OSS migrator and server builder | Your Host applies the OSS set or builds on the server |

Core uses `lorebay-types`, `lorebay-http` and `lorebay-storage`. Pin all `rev`s
to one full commit SHA; enable database features on driver crates. For Postgres:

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

Construct `LibraryState` with `LibraryState::new(...)?` for handed-write operations.
`NewTenant` requires ID, kind and optional creator person/account IDs.
`CreateTenant` names its account subject; `tenant.created` records account/kind; writes take an optional caller.
Host-only `delete_tenant` takes an `ErasureRegistry` as its entry's sole
operation, erases the tenant's root scope key and re-erases deleted tenants;
`delete_personal_namespace` also frees its slugs for account deletion. Tenant
slugs use the shared reserved list and resolve only while current. Org renames
release prior slugs at commit; Personal renames reserve prior usernames without
resolution until Auth finishes profile propagation. Hosts pass the actual
`TenantKind` to `change_tenant`. Names take at most 100 characters. Core's
`migrations()` returns its create migrations. Hosts get `OssMigrator` from
`lorebay-server` and register their migrator with `HostMigrations::of::<M>()`
on `ServerBuilder::migrations`, or call `lorebay_database::migrate` with both
before operations. The runner owns locking, commit and rollback.

`run_write` forwards ordered records. Handed transactions call `finish_write`
with records and reservation, or empty records and `None` without Core changes.
Reservations release on drop unless committed. File/task deletions leave durable
bytes rows for storage jobs. Agent uploads scan UTF-8 and PDF text in memory,
seal extracted text and hidden runs under the version scope, and purge both on
delete/erase; `read_agent_file` returns stripped text (1 MB max) or metadata.

Removal keeps historical names; rejoining resets `created_at` and clears `left`.
Active usernames are unique per tenant. Rejoining with the same ID and name
keeps history and takes the Host's username; admin removal sets `left` false.
Username filters prefer active people, then one former identity; ties find none.
People and agents call `list_people`; `list_directory_people` reads roles and
live agent counts through `CallerResolver` (null and zero by default).
Hosts supply `Caller.tenant_kind`, its `org_role` (None for Personal), and
`LibrarySettings.web_base`. `read_namespace` returns identity, canonical web
address, org role and `CallerPolicy::permissions` in its read transaction.
Hosts supply the target kind to `add_person`. `change_person_as` asks Entitlements with `WriteSubject::PersonChange`; a role delta records `before.role`/`after.role`. `change_person_with_role` records the same change as the server, with no caller.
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
names with `FactName` scopes before append via `keep_moment_facts`.
Register `moment_fact_purge_functions()`; read with `moment_facts`. `read_notifications_in`, `notification_names_in` and `namespace_slugs_in` recheck candidate object and space access, resolve Core display names and read active namespace slugs.

Core exports `VENDORS` and `derive_vendor_mark` for client vendor marks;
`Caller` carries stable `AgentIdentity` independently of its connection.
An agent's active space membership is capped by its sponsor's current role.
Names and attribution need no Auth tables; pending joins retain approvals.
Space Owners and Admins decide pending joins; the assigned lead keeps waits
and notices. Host approvals are independent; each person gives at most one OK.
`ServerWords` replaces or suppresses six Host instruction places.
`create_space_for_agent` makes the sponsor Owner and admits the named agent;
`remove_agent_for_sponsor` requires `manage_agents` when naming a sponsor.
Apply authorized access changes with `end_sponsored_agent_work` in the same
transaction; call `record_departure` after the outer record, then `finish_write`.
`withdraw_person_request` takes a request target and optional proposal ID.
`LibraryState::permissions` reads the Host's hook in an existing transaction.
Run `moon run libs/rust/core:format libs/rust/core:lint libs/rust/core:build`
and `moon run root:crate-layers`, `libs/rust/core:integration` or
`:integration-postgres` (Docker), and `moon run root:generate-entities-core`.
