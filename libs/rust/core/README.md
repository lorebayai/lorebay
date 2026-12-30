# lorebay-core

Core manages tenant people, spaces, tasks, checkpoints, files, Knowledge,
requests, versioned Rule marks, shares and Rules lists. It rotates waiters and
handles departures. Hosts supply `reach`, `takes_ownerless` and Space-role caps.

## Usage

| Crate | Holds | Depend on it when |
| --- | --- | --- |
| `lorebay-types` | The secret type, SHA-256 hashing, the cursor codec and time conversion; no database, MCP or async dependency | You need only these, as a command-line client that keeps a token secret does |
| `lorebay-core` | The operations, their rules, the interfaces a Host implements, the data layer and the preview converters; a Host's `main` first returns any `run_image_child()` result | You build a Host that serves spaces and their content |
| `lorebay-database` | Database connections and the locked migration runner | Your Host applies Core and Host migrations |
| `lorebay-mcp` | The MCP tools and the router a Host mounts | Your Host also serves agents over MCP |
| `lorebay-server` | The complete OSS migrator and server builder | Your Host applies the OSS set or builds on the server |

Pin all `rev`s to one full commit SHA and enable database features on driver crates:

```toml
[dependencies]
lorebay-core = { git = "https://github.com/lorebayai/lorebay", rev = "<commit>", features = ["postgres"] }
lorebay-database = { git = "https://github.com/lorebayai/lorebay", rev = "<commit>", features = ["postgres"] }
lorebay-mcp = { git = "https://github.com/lorebayai/lorebay", rev = "<commit>", features = ["postgres"] }
lorebay-server = { git = "https://github.com/lorebayai/lorebay", rev = "<commit>", features = ["postgres"] }
lorebay-types = { git = "https://github.com/lorebayai/lorebay", rev = "<commit>" }
```

Use `sqlite` for SQLite and Rust 1.101 or later. See the root [workspace manifest](../../../Cargo.toml).

Construct `LibraryState` with `LibraryState::new(...)?`. `NewTenant` takes ID,
kind and optional creator IDs. `CreateTenant` carries the account subject
and records the account and kind. Server writes may omit the caller.
Host-only `delete_tenant` takes an `ErasureRegistry` as its entry's sole
operation, erases the tenant's root scope key and re-erases deleted tenants until `tenant_purge_functions()` removes their rows. A Host purge function reading `space_tenant` or `space_person` must be named to sort before `tenant.`.
`delete_personal_namespace` leaves its slugs taken, naming nothing. `tenant_content_counts_in` reads a live tenant's content totals. Tenant
slugs use the shared reserved list. A namespace keeps the slugs it has had, up to
`spaces.advanced.old_names_kept` old ones, and each resolves to it; only
`release_tenant_slug` frees one while the namespace lasts. Hosts pass the actual
`TenantKind` to `change_tenant` and `tenant_slug_availability`; also pass
`settings.new_name_tries` to the latter. Names take <= 100 chars. Hosts get
Core migrations via `migrations()` and `OssMigrator` from `lorebay-server`.
Register theirs with `HostMigrations::of::<M>()` on `ServerBuilder::migrations`,
or `lorebay_database::migrate` with both. Runner owns locking, commit, rollback.

A person's `JoinSpace` preflight and write ask `CallerPolicy` with the requested target before resolving the space.
Direct agent `CreateSpace` asks `CallerPolicy` as the sponsor and `Entitlements::allow` with the acting agent.
Core asks `Entitlements::preview` about `RestoreSpace` only for a live archived space in the caller's organization.

A Host limiting Private spaces enables Entitlements for `CreateSpace` and `ChangeSpace` and matches `WriteSubject::SpaceVisibility`.
Creates carry the resolved org visibility. Edits carry the supplied visibility. Personal writes and edits without visibility omit the subject.
For `CreateSpace`, take `lock_tenant_for_person_change` (`FOR NO KEY UPDATE`) before counting.
For `ChangeSpace` with visibility, Core holds `lock_tenant_for_space_state` (`FOR UPDATE`) when it asks.
Call `count_private_spaces` on that transaction. It counts archived Private spaces too. Check the target's current visibility before charging for a transition to Private.

`run_write` forwards records. Handed writes call `finish_write` with records
and reservation (empty/`None` if unchanged); uncommitted ones release on drop.
`record_deletion_purge_functions(entitlements)` replays file/task quota/bytes.
Uploads scan UTF-8, PDF and Office (`office` offered) on a blocking thread: ~200 MB JSON parsing, ~100 MB text per [`capacity.previews_at_once`](../../../docs/configuration.md#everyday-settings) (~800 MB at [4](../../../docs/configuration.md#everyday-settings), ~12.8 GB at 64). Seal text/runs under version scope; purge on delete/erase.
`read_agent_file`: visible text (`files.advanced.scanned_text` max) or metadata.
People compare stored text: `files.advanced.largest_comparison` max per version.

Removal keeps historical names; rejoining resets `created_at` and clears `left`.
Active usernames are unique per tenant. Rejoining with the same ID and name
keeps history and takes the Host's username; admin removal sets `left` false.
Username filters prefer active people, then one former identity; ties find none.
People and agents call `list_people`; `list_directory_people` reads roles and
live agent counts through `CallerResolver` (null and zero by default). Org admins and their agents get caps and `grants`; others who may add to `PeopleListOptions.space` get caps alone.
Hosts supply `Caller.tenant_kind`, its `org_role` (None for Personal), and
`LibrarySettings.web_base`. `read_namespace` returns identity, canonical web
address, org role and `CallerPolicy::permissions` in its read transaction.
Hosts supply the target kind to `add_person`. `change_person_as` asks Entitlements with `WriteSubject::PersonChange`; a role delta records `before.role`/`after.role`. `change_person_with_role` records the same change as the server, with no caller.
A personal namespace keeps one person ID, even after removal. Hosts take
`lock_tenant_for_person_change` before selecting restoration candidates;
person writers hold that same lock through commit. Tenant-scoped access requires
a live tenant; ordinary child writes hold its key-share lock through commit.

The OSS migrator creates event log and job tables. Call `register_positions`
before writes. `EventLog::append` records events and runs consumers in the write
transaction. Read committed events from the pool or a read transaction.
`LogConsumerJob` resumes its saved position under a lease and publishes after
commit. `jobs()` includes event retention and export generation. Use
`keep_moment_facts`, `moment_facts` and `moment_fact_purge_functions()` for
historical names. Server registers Personal context purge.

Core exports `VENDORS` and `derive_vendor_mark` for vendor marks; `Caller`
carries an `AgentIdentity` stable across connections. An agent's space role is
capped by its sponsor's current role. Names and attribution need no Auth tables.
Owners and Admins decide pending joins, including returns after removal. The
assigned lead keeps waits and notices. Host approvals are independent, and
each person gives at most one OK. `approve_host_request` OKs a held join as the
server. `withdraw_host_request` ends it. `ServerWords` replaces or suppresses
six Host instruction places. `create_space_for_agent` makes the sponsor Owner
and admits the named agent. `remove_agent_for_sponsor`, for another sponsor's
agent, requires `manage_agents`; apply `end_sponsored_agent_work` in its
transaction and record the departure afterwards.
Run `moon run libs/rust/core:format libs/rust/core:lint libs/rust/core:build`
and `moon run root:crate-layers`, `libs/rust/core:integration` or
`:integration-postgres` (Docker), and `moon run root:generate-entities-core`.
