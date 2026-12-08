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
- `lorebay-auth` owns sign-in migrations and entities; `lorebay-core` owns
  tenancy, spaces, members and content migrations and entities; `lorebay-daemon`
  owns the Host `lorebayd_users_file_account` migration and entity.
- `lorebay-web-api` owns Web API handlers and file content URLs.
  The source keeps `pages/` for the embedded consent pages and `worker/`
  for host cleanup jobs. `lorebay-server` owns tenant bootstrap, the
  library adapters and the local file store.

### Layers

Transports and jobs call the owning crate's rules. The local-directory
job calls `lorebay-server`'s local file store.

- The server builder assembles the MCP, auth and Web API routes and states.
- The builder runs tenant bootstrap and applies loaded users-file accounts.
- Library writes use the library's write entry with the library's
  transaction adapter, including tenant bootstrap.

### Transports

- The library's MCP layer converts its own errors.
- The server builder applies health, readiness and problem fallbacks.

### Configuration

- `main` loads `lorebay_server::ServerConfig` from `--config`, `--dotenv`
  and `LOREBAY__` variables, with process values taking precedence.

### Startup

- `run` calls `Server::builder` with `ServerConfig`, embedded consent
  pages, `HostMigrations::of::<migration::Migrator>()`, host cleanup jobs,
  `DaemonUsersFileAccounts` and MCP server name `lorebayd`.
- The builder migrates, loads identity and storage, syncs tenant and people,
  starts jobs, serves, drains shutdown and closes the database.
- The daemon registers its Host migration set (`lorebayd_migration`). It maps
  typed migration refusals
  to operator recovery messages using `ServerConfig`; Postgres messages include
  only the database URL's path, never its credentials or full URL.
- `lorebayd` departs from the shared startup and shutdown contract: its
  `main` binds no listener or shutdown future, and `run` takes neither.
  `run` serves through the builder's `run()`, which binds the role listeners
  and stops on SIGINT or SIGTERM.
- `lorebayd`'s Internal and Render listener addresses have no default and
  are required when the process roles open them.
- The start helper runs the `lorebayd` binary and stops it with SIGTERM.
- The helper's test-only forwarder retains the canonical origin across
  restarts without releasing and rebinding the port.
