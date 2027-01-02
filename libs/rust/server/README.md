# lorebay-server

`lorebay-server` builds the server from the OSS crates. Hosts call `Server::builder(config)`
to supply adapters and register routes, MCP tools, jobs, consumers, notifications, problem
codes, purges, migrations and surfaces. `.on_write_outcome(...)` observes completed
authenticated agent writes (IDs and codes only) off the response path. `run()` binds the configured listeners and handles
SIGINT and SIGTERM. `ServerBuilder::serve(listeners, shutdown)` takes a caller's shutdown
future and pre-bound `ServerListeners`: Public for `Serve`, Internal for either role, and
Render for `Work`. Omit Public and Render when their role is absent. Both entry points
drain connections and jobs within `shutdown.time` before closing the database.
`build().await?` opens stores, migrates and returns the Public router without binding listeners.
Assembly registers notification and personal-context purges before journal replay. A hold returns the held router before identity and account setup.
When marks cannot be listed, `build()` returns an error and the serving entry points answer health probes until they exit for a supervised retry.
Regular startup inserts absent `server_setting` defaults and backfills missing digest defaults before directory bootstrap.
The server registers health, readiness, discovery, OpenAPI and problem fallback routes, plus
notification consumers and jobs backed by `default_notifier` and `ServerNotificationDirectory`.
The defaults give unlimited quotas, allow everyone to create, and allow admins to take ownerless records.
With `org.bootstrap` on, `finish_write` creates or renames the org and writes an empty batch
when unchanged. A `users_file` needs `users_file_accounts` without a custom `account_store`.
`FileStreams` seal content; `jobs` uses opened parts, `initialize` binds host adapters and `mcp_server_name` defaults to `Lorebay`.
Hosts use `AppState::host_files(tenant_id)` to read, write and delete sealed files
under `ext/tenants/<tenant_id>/`. The Host authorizes access and owns the file metadata.
`run()` parses `serve`, `allowlist add|remove <address>`,
`rotate-signing-key`, `restore hold|status|release <hold_id>`,
`account export|close`, `email test --to <address>`, `message send`,
`record erase`, `org owner|delete` or `act finish|cancel|list`
([operator commands](../../../docs/server/internals/account-commands.md)) unless
`.command(ServerCommand)` is set. `try_parse_from` returns clap errors.
`sign_in.advanced.operator_wait` sets the wait for every waiting operator act.
`.openapi(document)` registers full logical Host paths under its route prefixes;
documents omit disabled operations and unused schemas. Both `/v1/openapi.json`
URLs describe Public `/v1` alone; Internal `/openapi.json` includes Internal routes.
`.request_kinds(kinds)` registers kinds distinct from Core's and each other; one
may change people, show details to its parties alone, ask a fresh sign-in, or
name nobody from `route`.
Auth registers disconnect, add/change/remove-person and personal-token
`control_operations`.
`.widget_kinds(kinds)` adds kinds to Home's gallery, each named `<prefix>.<name>`.
`.server_words(ServerWords)` takes English strings for `ServerWordPlace` and
catalog messages for `PersonWordPlace`. Missing entries use Core's words.
`PersonWordPlace::AccountJoinPrompt` turns on `org_join_prompt` (empty gives
null). `entry_message_with_surface` gates it. `RouteAsk.space` is optional for
org joins.
Register a host migrator with `.migrations(HostMigrations::of::<M>())` from
`lorebay-database`. `OssMigrator` applies every numbered migration into
`lorebay_migration`; the host's migrator uses its own prefixed history table.
One lock and transaction cover both sets. `OSS_TABLES` protects its tables
from Host column changes, drops and incoming foreign keys, using `ServerError`.
Prior history tables, earlier schemas and unknown OSS versions refuse startup.
`MigrationRefusal` stays in the error chain for Host recovery instructions.

## Usage

```bash
moon run libs/rust/server:format libs/rust/server:lint libs/rust/server:build libs/rust/server:integration
moon run root:generate-entities-server
moon run root:entities-check-server
```

## Configuration

Every server key, default and range is listed in
[Configuration reference](../../../docs/reference/server-owners/configuration.md).

Public answers 404 to `…/preview[/text|/listing]` and
`…/preview-grants[/renewals]`; Public `/previews/…` carries no `exit_code`.
`ServerConfig::load` and `check(&mut Group)` report all; start logs numbers set.
Builder entry points refuse non-HTTPS bases outside loopback, unreserved first
segments and overlapping bases (except root web) before directory or database effects.
Duplicate job or lease keys among known jobs are refused before setup; collisions
with the purge job or orphan scan are checked after the store opens.
`release.<surface>` takes `true` or `false`, quoted or not, from JSON, dotenv or the environment; other values refuse loading with the full key.
`.release(&[Surface("host_surface")])` adds host surfaces, on by default. `.catalogs(…)` adds a Host's messages.
Core defaults remain fixed; config overrides apply to both tables. Routes and jobs read `lorebay_types::Released` from state or `Parts`.
`HostRoute.listener` selects `Public` or `Internal`; unsigned Public `/v1/` entries also
answer on Internal. Namespaced paths use `/v1/namespaces/{namespace}/<prefix>` off reserved
Core areas. `surface` gates the router; `method_surfaces` gates individual methods and paths.
Unset limits are `capacity`'s; `Unbounded` stays. Unsigned closed gates
answer 501 `server.feature_unsupported` (`exit_code: 7`) after bearer verification and before
method/media/body checks. Signed callbacks stay on their declared listener, read within body
limits, then check the signature before either gate, returning its 401 as is. `internal_only`
requires `apply_problems` and `Listener::Internal`, and cannot be surfaced. Health stays ungated.
Internal sign-in, CLI sign-in and consent routes omit `exit_code`, 501 included.
`HostRoute.confirm_link_page` can choose the web path for an emailed confirm link; `second_step` admits sessions held at that step.
