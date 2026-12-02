Follow these playbook fragments:

- @../../playbook/languages/rust.md
- @../../playbook/topics/rust-services.md
- @../../playbook/topics/rust-http.md
- @../../playbook/topics/seaorm.md
- @../../playbook/topics/testing.md

## lorebayd conventions

### Crate

- `lorebay-daemon` builds the `lorebayd` executable.
- `main.rs` also runs `hash-password`, using sign-in's hash function
  ([Identity](../../docs/architecture/identity.md#3-accounts)), and `readiness`,
  which probes the configured HTTP `/readyz`. Neither command starts a server.
- The `lorebay-daemon-migration` crate, in `libs/rust/daemon-migration/`, owns
  Lorebay's schema migrations.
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
| Worker | `src/worker/` | The [background jobs](../../docs/architecture/system.md#6-background-jobs), calling domain functions, the library's cleanup rounds, or the local directory's own cleanup |
| Adapter | `src/library/` | Lorebay's implementations of the library's interfaces. They call the domain, data and storage layers; the caller resolver reads the request's credential with the transport's header parsing |
| Domain | `src/domain/` | Lorebay's own operations: permission checks, data rules and transactions |
| Data | `src/repository/`, `src/entity/`, `lorebay-daemon-migration` | The database layer |
| Storage | `src/storage/` | The [file storage layer](../../lib/docs/architecture/storage.md#3-file-storage) |

- Web API operations on shared content call the same public core functions
  as MCP. The embedded MCP router comes from `lorebay-mcp`.
- Web API handlers convert verified callers to the library's person ID,
  optional agent name and tenant ID before calling core.
- Domain functions check permissions for the operations they own, using
  the library's [permission matrix](../../lib/docs/contracts/access-control.md#4-permissions)
  and [Lorebay's own rows](../../docs/contracts/access-control.md#4-permissions),
  in the order of the
  [space and task checks](../../lib/docs/contracts/access-control.md#6-space-and-task-checks).
- Library writes and composed space creation use the library's write entry
  with Lorebay's transaction adapter.

### Transports

- Web API paths follow [Web API](../../docs/contracts/web-api.md#3-paths).
- The library's MCP layer converts its own errors.

### Configuration

- `main` also reads an optional env file, named by the `--dotenv` flag,
  before the process environment, which wins. `Config` holds, among others,
  the users file of [Identity](../../docs/architecture/identity.md#3-accounts)
  and the data directory of [Storage](../../docs/architecture/storage.md#3-layers).

### Startup

- Before serving, `run` refuses earlier-release data and applies both
  migration groups ([seaorm.md](../../playbook/topics/seaorm.md#migrations)).
  It then reads the users file, builds identity, storage and library state,
  and syncs the tenant and people.
- Only `main` calls `run`. The test start helper runs the executable on
  `127.0.0.1:0`, reads its bound address from the startup log and sends
  SIGTERM for shutdown. Its test-only forwarder retains the canonical origin
  across restarts without releasing and rebinding the port.
