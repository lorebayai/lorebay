# lorebay-server

`lorebay-server` builds a server from the OSS crates. A host calls
`Server::builder(config)`, sets `users_file_accounts`, account store, sign-in methods,
sign-up policy, bot check, caller policy, entitlements, server words, edition and key provider,
adds routes, MCP tools, jobs, consumers, a setup-link callback, notifications, problem
codes, purges, migrations and surfaces, then calls `run()` to bind the role listeners
until SIGINT or SIGTERM. It drains connections and jobs for at most ten seconds before
closing the database. It also holds `OrgDirectory`, its default, Core's release table
and create migration. `build().await?` registers notification `purge_functions`
and Core's personal-context purge before journal replay, opens stores, migrates,
loads identity and builds library, auth and Web API states, returning the
Public router without binding listeners. Both insert absent `server_setting`
defaults (unlimited quotas, everyone as creators and admins as ownerless takers,
keeping existing values and timestamps), include `digest_defaults_consumer` and
notification consumers and delivery, relay, digest and retention jobs backed by `default_notifier` and `ServerNotificationDirectory`, and backfill missing account digest defaults before directory bootstrap. It adds
health, readiness, discovery, OpenAPI and problem fallback routes. With
`org.bootstrap` on, `finish_write` creates or renames the org (empty batch when
unchanged; `users_file` needs `users_file_accounts` without custom `account_store`).
`FileStreams` seal content; `jobs` uses opened parts, `initialize` binds host adapters and `mcp_server_name` defaults to `Lorebay`.

`run()` parses `serve` or `allowlist add|remove <address>`; `build()` does not.
Hosts pass `.command(ServerCommand)`; `try_parse_from` returns clap errors.
`.openapi(document)` registers full logical Host paths under its route prefixes;
documents omit disabled operations and unused schemas. Both `/v1/openapi.json`
URLs describe Public `/v1` alone; Internal `/openapi.json` includes Internal routes.
`.request_kinds(kinds)` registers kinds distinct from Core's and each other.
`.server_words(ServerWords)` overrides or suppresses Core's words at each
`ServerWordPlace`, such as the Inbox tail; missing entries use Core's words.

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

| Key | Default | Meaning |
| --- | --- | --- |
| `roles` | `["serve", "work"]` | Nonempty list: `serve` opens Public and Internal; `work` opens Render and Internal for health and runs jobs. A server on SQLite runs one process with both roles; one role alone refuses the start, naming `roles`: add the other role, or use Postgres with `jobs.leases` and `live.bus` at `postgres` |
| `internal_listen_address` | None | Required by `run` for Internal; port 0 selects a free port |
| `render_listen_address` | None | Required by `run` when roles include `work`; port 0 selects a free port |
| `listen_address` | `127.0.0.1:8080` | The address the public listener binds |
| `database_url` | Required | Secret file-backed SQLite or Postgres URL (TCP host or Unix socket) |
| `data_directory` | `data` | Signing keys and local file storage |
| `web_process_url` | None | HTTP(S) upstream origin (default ports normalize) for streamed Public web fallback; unset serves no page; native health and API/MCP win; Internal/Render never forward |
| `bases.web` | `http://127.0.0.1:8080` | Public web base; omission logs one notice |
| `bases.api` | Web origin + `/api` | Web API `/v1`, OAuth protocol and issuer base |
| `bases.mcp` | Web origin + `/mcp` | Base of each namespace's MCP address, `<base>/<namespace>`, and allowed Origin |
| `bases.previews` | None | Base for unavailable `/previews/...` paths (501); omission uses the web base |
| `users_file`, `server_admins` | None, `[]` | Optional YAML or JSON users file; without one, the default store keeps accounts in the database. With one, each start joins or promotes each `server_admins` username, which the file must hold, as an org admin, and demotes no one |
| `org.name`, `org.slug` | `Team`, `team` | Name and slug of the bootstrap org |
| `org.bootstrap` | `true` | Creates or renames the org at start; off refuses a users file |
| `identity` | 900s access tokens, 2592000s refresh tokens | Required `hash_key` (64 lowercase hex characters, shared across processes); token lifetimes, sign-in and registration limits |
| `bot_check.provider`, `bot_check.site_key`, `bot_check.secret_key`, `bot_check.verify_url` | `none`, unset keys and URL | `turnstile` and `hcaptcha` both require a site key and secret key. A custom verification URL uses HTTPS or loopback HTTP. The server logs invalid settings and disables bot checks. |
| `release.<surface>` | On, except the surfaces listed below | Overrides for Core and host surfaces. With `release.pins = false` pin routes answer `501 server.feature_unsupported` and discovery and OpenAPI omit them. Unknown names are ignored and logged |
| `audit` | `false` | On keeps an audit log for every org; a Personal namespace keeps none |
| `storage` | Local key file under the data directory | Key file, object root and S3 settings |
| `live.bus` | `in_process` | `in_process` or `postgres`; share `postgres` across processes on one Postgres database; single-role Postgres with `in_process` refuses start, naming `live.bus` ([live](../live/README.md)) |
| `jobs.leases` | `in_process` | `in_process` serves one process with both roles. `postgres` needs a Postgres `database_url`. Several processes on one Postgres database, split by role or each with both, need `postgres` in every process. One role alone on Postgres with `in_process` refuses the start, naming `jobs.leases`. Several with both roles start without it, since a process can't see the others, but each then runs every leased job itself |
| `http`, `telemetry` | Each crate's defaults | HTTP proxies and telemetry |
| `notifier`, `notifications`, `previews` | Empty | Owning crate's config (`notifications`/`unsubscribe`/`inbox` on; `/v1/me/notification-settings` checks auth before email; `/inbox` & `{update}` `web_api`+`inbox`, counts & mark-read Internal, Public 404) |
| `credential_cleanup_interval_seconds` | `300` | Credential cleanup job interval in seconds |
| `timers.<name>` | `claim_lease=30m`, `quiet=4h`, `quiet_early=30m`, `request_reminder=4h`, `lapse=24h`, `digest=24h`, `sign_in_unused=45d`, `sign_in_disconnect=90d`, `sign_in_retention=30d`, `oauth_client_unused=7d` | Whole durations with `s`, `m`, `h` or `d`; 1 second to 3650 days |

Default-off surfaces are `comments` and `personal_spaces`.
Previews stay off discovery (`release.*previews` warn); public paths 501 without `exit_code`.

`ServerConfig::load(&SectionSources)` loads and validates the sectioned config.
Builder entry points refuse non-HTTPS bases outside loopback, unreserved first
segments and overlapping bases (except root web) before directory or database effects.
Duplicate job or lease keys among known jobs are refused before setup; collisions
with the purge job or orphan scan are checked after the store opens.
`release.<surface>` takes `true` or `false`, quoted or not, from JSON, dotenv or the environment; other values refuse loading with the full key.

`.release(&[Surface("host_surface")])` adds host surfaces, on by default.
Core defaults remain fixed; config overrides apply to both tables. Routes and jobs read `lorebay_types::Released` from state or `Parts`.

`HostRoute.listener` selects `Public` or `Internal`; unsigned Public `/v1/` entries also
answer on Internal. Namespaced paths use `/v1/namespaces/{namespace}/<prefix>` off reserved
Core areas. `surface` gates the router; `method_surfaces` gates individual methods and paths.
Limits default to JSON, 1 MiB bodies, 30s body idle, 120s whole body and 30s handler timeout.
Each group's limits apply independently, including `body_whole: None`. Unsigned closed gates
answer 501 `server.feature_unsupported` (`exit_code: 7`) after bearer verification and before
method/media/body checks. Signed callbacks stay on their declared listener, read within body
limits, then check the signature before either gate, returning its 401 as is. `internal_only`
requires `apply_problems` and `Listener::Internal`, and cannot be surfaced. Health stays ungated.
Internal sign-in, CLI sign-in and consent routes omit `exit_code`, 501 included.
`HostRoute.confirm_link_page` can choose the web path for an emailed confirm link.
