Follow these playbook fragments:

- @../../playbook/languages/rust.md
- @../../playbook/topics/rust-services.md
- @../../playbook/topics/rust-http.md
- @../../playbook/topics/seaorm.md
- @../../playbook/topics/testing.md

## lorebayd conventions

### Crate

- `lorebay-daemon` builds the `lorebayd` executable.
- `main.rs` also runs `hash-password`, using sign-in's hash function, and
  `readiness`, which probes the configured HTTP `/readyz`. Neither command
  starts a server.
- `lorebay-auth` owns sign-in, OAuth, caller verification and user and
  agent routes. The daemon implements `ConsentPages` with its embedded pages.
- `lorebay-auth` owns sign-in migrations and entities. `lorebay-core` owns
  tenancy, spaces, members and content migrations and entities.
- `lorebay-web-api` owns Web API handlers and file content URLs.
  The source keeps `pages/` for the embedded consent pages and `worker/`
  for host cleanup loops. `lorebay-server` owns tenant bootstrap, the
  library adapters and the local file store.

### Layers

Transports and workers call the owning crate's rules. The local-directory
worker calls `lorebay-server`'s local file store.

- The server builder assembles the MCP, auth and Web API routes and states.
- The builder runs tenant bootstrap and `lorebay_auth::sync_people`.
- Library writes use the library's write entry with the library's
  transaction adapter, including tenant bootstrap.

### Transports

- The library's MCP layer converts its own errors.
- The server builder applies health, readiness and problem fallbacks.

### Configuration

- `main` also reads an optional env file, named by the `--dotenv` flag,
  before the process environment, which wins. `Config` holds, among others,
  the users file and the data directory.

### Startup

- `run` validates Config, then calls `Server::builder` with the mapped
  server configuration, embedded consent pages, host cleanup workers and
  MCP server name `lorebayd`.
- The builder migrates, loads identity and storage, syncs tenant and people,
  starts workers, serves, drains shutdown and closes the database.
- The daemon registers no host migrations. It maps typed migration refusals
  to operator recovery messages using Config; Postgres messages include
  only the database URL's path, never its credentials or full URL.
- The daemon entry point is `lorebay_daemon::run`. Follow the shared
  [startup and shutdown contract](../../playbook/topics/rust-services.md#startup-and-shutdown).
- The helper's test-only forwarder retains the canonical origin across
  restarts without releasing and rebinding the port.
