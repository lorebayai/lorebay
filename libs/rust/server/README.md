# lorebay-server

`lorebay-server` builds a server from the OSS crates. A host calls
`Server::builder(config)`, sets its account store, entitlements and key
provider, adds its own routes, MCP tools, jobs, change consumers,
notification types, purge functions, migrations and surfaces, then calls `run()`
to bind the role listeners until SIGINT or SIGTERM. It drains connections
and host workers for at most ten seconds before closing the database. The crate
also holds the org directory port, `OrgDirectory`, its default, Core's release
table, and its create migration. `build().await?`
creates the data directory, opens the database, applies migrations, loads the
optional users file and signing key, and constructs the library, auth and Web
API states, returning the Public router without binding listeners. It adds
health, readiness and problem fallback routes. With `org.bootstrap` on, the org
directory creates or renames the org at start, with or without a users file.
Org changes commit through Core's `finish_write` with their full records;
an unchanged org forwards an empty collection in the original transaction.
It then syncs the users file's people. `consent_pages` supplies the host's
embedded pages;
`LocalDirectory` holds the URL-based file store. `workers` registers host loops
that receive the opened parts and a stop signal. `mcp_server_name` sets the MCP
server name, which defaults to `Lorebay`.

Register a host migrator with `.migrations(HostMigrations::of::<M>())`, using
`HostMigrations` from `lorebay-database`. The unit value `OssMigrator`
applies every numbered migration into `lorebay_migration`. The host's
migrator uses its own prefixed history table. One lock and transaction
cover both sets. `OSS_TABLES` names the tables protected from Host column
changes, drops and incoming foreign keys. Registration refusals use
`ServerError`.
Old history tables, earlier schemas and unknown OSS versions refuse startup.
Refusals remain `MigrationRefusal` errors in the returned error chain, so a
Host can supply its own recovery instructions.

## Usage

Run from the repository root:

```bash
moon run libs/rust/server:format libs/rust/server:lint libs/rust/server:build libs/rust/server:integration
moon run libs/rust/server:entity-generator
cargo run -p lorebay-server --features entity-generation \
  --bin prepare-entity-database -- <disposable-postgres-url> --require-empty
```

## Configuration

| Key | Default | Meaning |
| --- | --- | --- |
| `roles` | `["serve", "work"]` | Nonempty list: `serve` opens Public and Internal; `work` opens Render and Internal for health |
| `internal_listen_address` | None | Required by `run` for Internal; port 0 selects a free port |
| `render_listen_address` | None | Required by `run` when roles include `work`; port 0 selects a free port |
| `listen_address` | `127.0.0.1:8080` | The address the public listener binds |
| `database_url` | Required | Secret file-backed SQLite or Postgres URL (TCP host or Unix socket) |
| `data_directory` | `data` | Signing keys and local file storage |
| `public_url` | `http://127.0.0.1:8080` | Public origin for library and file URLs |
| `users_file` | None | Optional YAML or JSON users file |
| `org.name`, `org.slug` | `Team`, `team` | Name and slug of the bootstrap org |
| `org.bootstrap` | `true` | Creates or renames the org at start; off refuses a users file |
| `identity` | 900s access tokens, 2592000s refresh tokens | Token lifetimes, sign-in and registration limits |
| `upload_url_lifetime_seconds` | `900` | Upload and download URL lifetime |
| `upload_size_limit_bytes` | `5000000000` | Maximum upload size |
| `upload_concurrency_limit` | `4` | Concurrent uploads |
| `upload_idle_timeout_seconds` | `30` | Upload read timeout |
| `abandoned_file_lifetime_seconds` | `86400` | Abandoned file cleanup age |
| `orphaned_file_lifetime_seconds` | `86400` | Orphaned file cleanup age |
| `release.<surface>` | On, except `personal_spaces` | Overrides for Core and host surfaces; unknown names are ignored and logged |
| `audit` | `false` | Parsed; no effect on `lorebayd` |
| `storage` | Local key file under the data directory | Key file, object root and S3 settings |
| `http`, `jobs`, `telemetry` | Each crate's defaults | HTTP proxies, leases and telemetry |
| `notifier`, `notifications`, `previews`, `live` | Empty | Owning crate's configuration |
| `file_cleanup_interval_seconds` | `3600` | File worker interval |
| `credential_cleanup_interval_seconds` | `300` | Credential worker interval |
| `unused_client_lifetime_seconds` | `2592000` | Unused client cleanup age |

`LOREBAY__ROLES=serve,work` sets roles in dotenv or the environment.
`ServerConfig::load(&SectionSources)` loads and validates the sectioned config.
Builder entry points validate before touching directories or databases.

`release.<surface>` accepts `true` or `false`, quoted or not, from JSON,
dotenv or the environment. After these sources merge, any other value
refuses loading with the full key.

`.release(&[Surface("host_surface")])` adds host surfaces, on by default.
Core defaults remain fixed; config overrides apply to both tables.
Routes and workers read `lorebay_types::Released` from state or `Parts`.

`HostRoute.listener` selects `Public` or `Internal`; optional `surface` gates
its routes. Struct literals must supply `surface`; its builder defaults to
`None`. Closed surfaces answer 501 `server.feature_unsupported`, carrying
response field `exit_code: 7`, before method, media-type or body checks.
They verify a sent bearer first where a verifier exists; no credential and
no-verifier groups answer 501 directly. `internal_only` from `lorebay-http`
confines OSS routes to Internal and needs an outer `apply_problems` to
render its refusal body. A `HostRoute` with a surface must not contain
`internal_only` routes; use `HostRoute.listener = Listener::Internal` when
the host route must be Internal-only. Health stays ungated.
