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
  The source keeps `pages/` for the embedded consent pages and `domain/`
  for the tenant bootstrap. `lorebay-server` owns the library adapters and
  the local file store.

### Layers

Transports and workers call the owning crate's rules. The local-directory
worker calls `lorebay-server`'s local file store.

- The embedded MCP router comes from `lorebay-mcp`.
- `lorebay_auth::sync_people` calls the daemon's tenant bootstrap before
  synchronizing people.
- `AuthState` implements `FromRef<ServerState>`. Auth's routers extract
  their own state. `ServerState` implements `WebApiState`.
- Library writes use the library's write entry with Lorebay's transaction
  adapter, including the tenant bootstrap.

### Transports

- The library's MCP layer converts its own errors.
- `fallback.rs` holds the 404, 405 and readiness answers.

### Configuration

- `main` also reads an optional env file, named by the `--dotenv` flag,
  before the process environment, which wins. `Config` holds, among others,
  the users file and the data directory.

### Startup

- Before serving, `run` refuses earlier schemas and unknown migration
  versions, then applies the ordered OSS registry through
  `lorebay_database::migrate`; the daemon registers no host migrations.
  It then reads the users file, builds identity, storage and library state,
  and syncs the tenant and people.
- The daemon entry point is `lorebay_daemon::run`. Follow the shared
  [startup and shutdown contract](../../playbook/topics/rust-services.md#startup-and-shutdown).
- The helper's test-only forwarder retains the canonical origin across
  restarts without releasing and rebinding the port.
