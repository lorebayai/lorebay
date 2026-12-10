# lorebay-server

`lorebay-server` builds a server from the OSS crates. A host calls
`Server::builder(config)`, sets `users_file_accounts`, account store, caller
policy, entitlements and key provider, adds routes, MCP tools, jobs, change
consumers, notifications, purges, migrations and surfaces, then calls `run()`
to bind the role listeners until SIGINT or SIGTERM. It drains connections
and jobs for at most ten seconds before closing the database. The crate
also holds the org directory port, `OrgDirectory`, its default, Core's release
table and create migration. `build().await?` opens stores, migrates, loads
identity and constructs the library, auth and Web API states, returning the
Public router without binding listeners. Both entry points insert absent
`server_setting` defaults: unlimited quotas, everyone as creators and admins
as ownerless takers; existing values and timestamps survive restarts. It adds
health, readiness, discovery and problem fallback routes. With `org.bootstrap`
on, it creates or renames the org at start, with or without a users file.
Org changes commit through Core's `finish_write` with their full records; an
unchanged org forwards an empty batch. A `users_file` requires
`users_file_accounts` (and no custom `account_store`) to provision and sync.
`consent_pages` gives embedded host pages; `LocalDirectory` stores files by URL.
`jobs` adds host jobs using configured leases and opened parts from the context.
`mcp_server_name` sets the MCP server name, which defaults to `Lorebay`.

`run()` parses process arguments (`serve` by default, or `allowlist add|remove <address>`).
Hosts flatten `ServerCommand` and pass `.command(command)` to bypass parsing.
`ServerCommand::try_parse_from` accepts argument sources and returns clap
errors. `build()` never parses arguments.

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

```bash
moon run libs/rust/server:format libs/rust/server:lint libs/rust/server:build libs/rust/server:integration
moon run libs/rust/server:generate-entities
moon run libs/rust/server:entities-check
```

## Configuration

| Key | Default | Meaning |
| --- | --- | --- |
| `roles` | `["serve", "work"]` | Nonempty list: `serve` opens Public and Internal; `work` opens Render and Internal for health and runs jobs |
| `internal_listen_address` | None | Required by `run` for Internal; port 0 selects a free port |
| `render_listen_address` | None | Required by `run` when roles include `work`; port 0 selects a free port |
| `listen_address` | `127.0.0.1:8080` | The address the public listener binds |
| `database_url` | Required | Secret file-backed SQLite or Postgres URL (TCP host or Unix socket) |
| `data_directory` | `data` | Signing keys and local file storage |
| `web_process_url` | None | HTTP(S) upstream origin (default ports normalize) for streamed Public web fallback; unset forwards nothing; native consent page, health and API/MCP win; Internal/Render never forward |
| `bases.web` | `http://127.0.0.1:8080` | Public web and signed-file base; omission logs one notice |
| `bases.api` | Web origin + `/api` | Web API `/v1`, OAuth protocol and issuer base |
| `bases.mcp` | Web origin + `/mcp` | MCP endpoint and allowed Origin |
| `bases.previews` | None | Optional preview base; omission serves native `/previews` beneath web |
| `users_file` | None | Optional YAML or JSON users file |
| `org.name`, `org.slug` | `Team`, `team` | Name and slug of the bootstrap org |
| `org.bootstrap` | `true` | Creates or renames the org at start; off refuses a users file |
| `identity` | 900s access tokens, 2592000s refresh tokens | Required `hash_key` (64 lowercase hex characters, shared across processes); token lifetimes, sign-in and registration limits |
| `upload_url_lifetime_seconds` | `900` | Upload and download URL lifetime |
| `upload_size_limit_bytes` | `5000000000` | Maximum upload size |
| `upload_concurrency_limit`, `upload_idle_timeout_seconds` | `4`, `30` | Concurrent uploads and upload read timeout |
| `abandoned_file_lifetime_seconds`, `orphaned_file_lifetime_seconds` | `86400` | Abandoned and orphaned file cleanup ages |
| `release.<surface>` | On, except `personal_spaces` | Overrides for Core and host surfaces; unknown names are ignored and logged |
| `audit` | `false` | On keeps an audit log for every org; a Personal namespace keeps none |
| `storage` | Local key file under the data directory | Key file, object root and S3 settings |
| `http`, `jobs`, `telemetry` | Each crate's defaults | HTTP proxies, leases and telemetry |
| `notifier`, `notifications`, `previews`, `live` | Empty | Owning crate's configuration |
| `file_cleanup_interval_seconds`, `credential_cleanup_interval_seconds` | `3600`, `300` | File and credential cleanup job intervals in seconds |
| `timers.<name>` | `claim_lease=30m`, `quiet=4h`, `quiet_early=30m`, `request_reminder=4h`, `lapse=24h`, `digest=24h`, `sign_in_unused=45d`, `sign_in_disconnect=90d`, `oauth_client_unused=7d` | Whole durations with `s`, `m`, `h` or `d`; 1 second to 3650 days |

`LOREBAY__ROLES=serve,work` sets roles in dotenv or the environment.
`ServerConfig::load(&SectionSources)` loads and validates the sectioned config.
Builder entry points refuse non-HTTPS bases outside loopback, unreserved first
segments and overlaps (except root web) before directory or database effects.
`release.<surface>` accepts `true` or `false`, quoted or not, from JSON,
dotenv or the environment. After these sources merge, any other value
refuses loading with the full key.

`.release(&[Surface("host_surface")])` adds host surfaces, on by default.
Core defaults remain fixed; config overrides apply to both tables.
Routes and jobs read `lorebay_types::Released` from state or `Parts`.

`HostRoute.listener` selects `Public` or `Internal`; optional `surface` gates
its routes; optional `signature` checks callbacks. Limits default to JSON,
1 MiB bodies, 30s body idle, 120s whole body and 30s handler timeout.
Each group's limits apply independently, including `body_whole: None`.
Closed surfaces answer 501 `server.feature_unsupported` (`exit_code: 7`)
before method/media checks. Signed routes first read within body limits,
then check the signature, returning its 401 as is. Unsigned 501 precedes
body checks, after bearer verification where a verifier exists.
`internal_only` requires `apply_problems`; surfaced groups cannot use it.
Internal-only groups select `Listener::Internal`. Health stays ungated.
