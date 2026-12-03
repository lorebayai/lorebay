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
- `lorebay-daemon-migration`, in `libs/rust/daemon-migration/`, owns sign-in
  schema migrations and generates their entities in `libs/rust/auth/src/entity/`.
  Core's migrations own spaces and members.
- The source keeps `api/` for Web API handlers, `files/` for
  file content URLs, `pages/` for the embedded consent pages and `domain/`
  for the tenant bootstrap. `lorebay-server` owns the library adapters and
  the local file store.

### Layers

Transports and workers call the owning crate's rules. The local-directory
worker calls `lorebay-server`'s local file store.

- Web API operations on shared content call the same public core functions
  as MCP. The embedded MCP router comes from `lorebay-mcp`.
- Web API handlers convert verified callers to the library's person ID,
  optional agent name and tenant ID before calling Core.
- Space creation and member operations call `lorebay_core::members`;
  `lorebay_auth::sync_people` calls the daemon's tenant bootstrap before
  synchronizing people.
- `AuthState` implements `FromRef<ServerState>`. Auth's routers extract
  their own state.
- Library writes use the library's write entry with Lorebay's transaction
  adapter, including the tenant bootstrap.

### Transports

- The library's MCP layer converts its own errors.

### Configuration

- `main` also reads an optional env file, named by the `--dotenv` flag,
  before the process environment, which wins. `Config` holds, among others,
  the users file and the data directory.

### Startup

- Before serving, `run` refuses earlier-release data and applies both
  migration groups ([seaorm.md](../../playbook/topics/seaorm.md#migrations)).
  It then reads the users file, builds identity, storage and library state,
  and syncs the tenant and people.
- The daemon entry point is `lorebay_daemon::run`. Follow the shared
  [startup and shutdown contract](../../playbook/topics/rust-services.md#startup-and-shutdown).
- The helper's test-only forwarder retains the canonical origin across
  restarts without releasing and rebinding the port.
