# Extending Lorebay

Hosts compose a Lorebay server from the OSS crates with
`Server::builder(config)` in `lorebay-server`. A host supplies adapters for
ports, registers its own routes, tools, jobs, migrations and request kinds, and
keeps its product identity outside the OSS crates.

See [libs/rust/server/README.md](README.md) and
[libs/rust/core/README.md](../core/README.md) for crate contracts.

## Ports and defaults

Each `ServerBuilder` port keeps its crate's default until replaced:

| Builder method | Default | Purpose |
| --- | --- | --- |
| `.account_store(...)` | `default_account_store()` (`DatabaseAccounts`) | Account credentials, sign-in checks, password/email flows, second step and identity deletion |
| `.users_file_accounts(...)` | None (required with `users_file`, and for `server_admins` on database accounts in a bootstrapped org) | Persisted mapping from usernames to account IDs; startup rejects a custom `account_store` combined with `users_file` |
| `.caller_policy(...)` | `AllowAll` | Per-call permissions and policy refusals |
| `.entitlements(...)` | `default_entitlements(...)` | Quotas, audit gate, feature previews and `limits_shown` |
| `.sign_up_policy(...)` | `default_sign_up_policy(&config.identity)` | Decides who may create a new account |
| `.sign_in_methods(...)` | `default_sign_in_methods()` (password, device code) | Sign-in methods listed in discovery and their routes |
| `.key_provider(...)` | `default_key_provider(...)` (`LocalKeyFile`) | Wraps and unwraps root scope keys and token-signing keys |

Blob storage (`local` or `s3`), bot checks (`none`, `turnstile`, `hcaptcha`),
email notifier (configured under `notifier`), preview renderer, live bus
(`in_process`, `postgres`) and job leases (`in_process`, `postgres`) are
configured through `ServerConfig` sections. `Server::builder` selects the
rate-limit store from the database backend (`DatabaseRateLimitStore` on
Postgres, `MemoryRateLimitStore` on SQLite).

## Registries and hooks

Register host extensions on `ServerBuilder` before `.run()`, `.serve(...)` or
`.build()`:

- **Routes and OpenAPI:** `.routes(Vec<HostRoute>)` and `.openapi(document)`.
  Each `HostRoute` picks `Listener::Public` or `Listener::Internal` and
  optional `surface` or `method_surfaces`. Namespaced routes mount under
  `/v1/namespaces/{namespace}/<prefix>` off reserved Core areas, and unsigned
  Public `/v1/` routes also mount on Internal. For Internal-only routes, wrap
  the router with `internal_only`, which requires `Listener::Internal`,
  problem rendering (`apply_problems`) and no route or method surfaces.
- **MCP:** `.mcp_server_name(name)` (default `Lorebay`) and
  `.mcp_tools(Vec<McpTool>)` (prefixed names, no duplicates).
- **Requests and Home widgets:** `.request_kinds(Vec<Arc<dyn HostRequestKind>>)`
  and `.widget_kinds(Vec<WidgetKindEntry>)`, each with a host prefix distinct
  from Core's.
- **Jobs, consumers and purge:** `.jobs(...)`, `.on_change(...)`,
  `.purge_functions(...)` and `.notification_types(...)` (with
  `.notification_handler_version(i32)`).
- **Words and catalogs:** `.server_words(ServerWords)` overrides or omits
  Core's words. Use `entry` with English for agents and `entry_message` with
  catalog messages for people. `.catalogs(HostCatalogs)` adds host message
  catalogs.
- **Problems and discovery:** `.problem_codes(Vec<ErrorCode>)`,
  `.edition(label)` (default `self-hosted`), `.extensions(Vec<HostExtension>)`
  and `.serves_pages(bool)`.
- **Migrations:** `.migrations(HostMigrations::of::<M>())` runs after
  `OssMigrator` under one lock and transaction, with a prefixed history table.
  `OSS_TABLES` protects OSS tables from host column changes, drops and
  incoming foreign keys.
- **Startup hooks:** `.on_library(...)` runs after Core's library opens,
  `.on_accounts(...)` runs after org/users-file/Server-admin setup,
  `.on_setup_link_used(...)` runs inside fresh setup-link acceptance, and
  `.initialize(...)` binds host adapters to opened `AppState` before serving.
- **Write-outcome observer:** `.on_write_outcome(Arc<dyn WriteOutcomeObserver>)`
  opts in to best-effort `AgentWriteOutcome` callbacks after authenticated
  agent writes complete on MCP or the Web API. Each observation carries IDs and
  codes only (`tenant_id`, `agent_sign_in_id`, optional `agent_id`,
  `vendor_code`, `operation`, optional primary `target_id`, `outcome`
  (`Succeeded` for committed `done`/`waiting` writes or `Refused { code }`),
  UTC `occurred_at`, and `replayed`). Request bodies, error details, names,
  slugs, person IDs, and idempotency keys are never passed. Person callers,
  bulk calls, auth/permission failures (`401`, `403 caller.*`,
  `403 agent.disconnected`), rate limits (`429`), timeouts (`408`),
  `idempotency.in_progress`, and server errors (`5xx`) are excluded. Callbacks
  run on a background task outside transactions and off the response path;
  returned errors and panics are logged at `WARN` with no other effect.
- **Command override:** `.command(ServerCommand)` bypasses clap parsing in
  `run()`.

## Capabilities and release gates

Discovery reads the installed adapters, routes and release gates to publish:

- `org_join_prompt`, `sign_up`, `account`, `flow_modes`, `sign_in_methods`,
  `bot_check`, `notifier_channels`, `many_orgs`, `create_org`, `limits_shown`,
  `preview_kinds` and `search_ranking`.

Release gates are declared as `Surface("name")` values. `.release(&[...])`
adds host surfaces (on by default); `release.<surface>` in config overrides
both Core and host surfaces. Closed unsigned gates answer `501
server.feature_unsupported` (`exit_code: 7`) after bearer verification.
Unknown `release.<surface>` names are logged and ignored.

See [libs/rust/server/src/release_gates.rs](src/release_gates.rs)
for Core's default surface states and
[libs/rust/server/src/capabilities.rs](src/capabilities.rs)
for discovery fields.

## Worked example: reference host

[libs/rust/server/examples/reference_host](examples/reference_host/README.md)
is a runnable host built solely through the public OSS crate APIs. In
[`main.rs`](examples/reference_host/main.rs), it:

1. Calls `lorebay_core::run_image_child()` first in `main()`.
2. Loads `ServerConfig` with `SectionSources` using the `LOREBAY_REF` prefix.
3. Wraps `default_sign_up_policy(&config.identity)` in `RefSignUp` (refusing
   addresses starting with `held-`).
4. Registers `RefCallerPolicy` (refusing writes to spaces starting with
   `Frozen ` and requiring an org admin for `DeleteTenant`).
5. Registers `VendorCheck` (`ref.vendor_check`), the `ref.vendor_checks` widget
   kind, `HostCatalogs`, `ServerWords`, `FakeHostedStore`, `.initialize(...)`,
   `.openapi(...)` and `.routes(...)`.

Build and run its API checks from the repository root:

```bash
cargo build --locked -p lorebay-server --example reference_host
cargo test --locked -p lorebay-server --test api reference_host::
```

For the web host contract, see
[libs/ts/web/README.md](../../ts/web/README.md) and
[apps/app/README.md](../../../apps/app/README.md).
