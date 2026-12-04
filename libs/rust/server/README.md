# lorebay-server

`lorebay-server` builds a server from the OSS crates. A host calls
`Server::builder(config)`, sets an adapter for any port whose default it
replaces, adds its own routes, MCP tools, jobs, change consumers,
notification types, migrations and surfaces, then calls `run()` to serve
on `server.bind` until SIGINT or SIGTERM. `serve(listener, shutdown)` takes
a bound listener and a shutdown future. Both drain connections and host
workers for at most ten seconds before closing the database.
The crate also holds the org directory and release gates
ports, `OrgDirectory` and `ReleaseGates`, with their defaults, and its
create migration. `build().await?` creates the data directory, opens the
database, applies migrations, loads the optional users file and signing key,
and constructs the library, auth and Web API states. It adds health,
readiness and problem fallback routes. With a users file it creates or
renames the tenant and syncs its people; without one it uses an empty user
list.
`consent_pages` supplies the host's embedded pages; `LocalDirectory` holds
the URL-based file store. `workers` registers host loops that receive the
opened parts and a stop signal. `mcp_server_name` sets the MCP server name,
which defaults to `Lorebay`.

Register a host migrator with `.migrations(HostMigrations::of::<M>())`, using
`HostMigrations` from `lorebay-database`. The unit value `OssMigrator`
applies every numbered migration into `lorebay_migration`. The host's
migrator uses its own prefixed history table. One lock and transaction
cover both sets.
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
| `server.bind` | `127.0.0.1:8080` | The address the public listener binds |
| `database_url` | None | Use SQLite in the data directory, or the supplied Postgres URL |
| `data_directory` | `data` | Database, signing keys and local file storage |
| `public_url` | `http://127.0.0.1:8080` | Public origin for library and file URLs |
| `users_file` | None | Optional YAML or JSON users file |
| `tenant_slug` | `lorebay` | Tenant joined by users-file people; changing it renames the tenant |
| `auth` | 900s access tokens, 2592000s refresh tokens | Token lifetimes, sign-in and registration limits |
| `upload_url_lifetime_seconds` | `900` | Upload and download URL lifetime |
| `upload_size_limit_bytes` | `5000000000` | Maximum upload size |
| `upload_concurrency_limit` | `4` | Concurrent uploads |
| `upload_idle_timeout_seconds` | `30` | Upload read timeout |
| `abandoned_file_lifetime_seconds` | `86400` | Abandoned file cleanup age |
| `orphaned_file_lifetime_seconds` | `86400` | Orphaned file cleanup age |
