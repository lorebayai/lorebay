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
- The `lorebay-daemon-migration` crate, in `libs/rust/daemon-migration/`, owns
  sign-in schema migrations; Core's migrations own spaces and members.
- Beside the folders of
  [rust-services.md](../../playbook/topics/rust-services.md#crate), the
  source has `library/` for Lorebay's implementations of the library
  interfaces, `oauth/` for the OAuth endpoints and the authorization page,
  `pages/` for the embedded web pages, `files/` for file content URLs served
  with the local directory backend, and `storage/` for the file storage
  layer and its backends.

### Layers

Transports and workers call Lorebay's domain functions and the library's
operations; the local-directory job calls the storage layer. The domain
calls the database layer.

| Layer | Lives in | Owns |
| --- | --- | --- |
| Transport | `src/api/`, `src/oauth/`, `src/pages/`, `src/files/` | Converting a protocol's requests into domain inputs, and domain results back |
| Worker | `src/worker/` | The background jobs, calling domain functions, the library's cleanup rounds, or the local directory's own cleanup |
| Adapter | `src/library/` | Lorebay's implementations of the library's interfaces. They call the domain, data and storage layers; the caller resolver reads the request's credential with the transport's header parsing |
| Domain | `src/domain/` | Lorebay's own operations: permission checks, data rules and transactions |
| Data | `src/repository/`, `src/entity/`, `lorebay-daemon-migration` | The database layer |
| Storage | `src/storage/` | The file storage layer and its backends |

- Web API operations on shared content call the same public core functions
  as MCP. The embedded MCP router comes from `lorebay-mcp`.
- Web API handlers convert verified callers to the library's person ID,
  optional agent name and tenant ID before calling core.
- Domain functions check permissions for the operations they own, using
  the library's permission rules and Lorebay's own, in the library's order
  of space and task checks.
- Space creation and member operations call `lorebay_core::members`;
  the daemon runs the tenant bootstrap. Library writes use the library's
  write entry with Lorebay's transaction adapter.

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
