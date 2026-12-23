# Rust Services

How a Rust service is laid out, configured, started and shipped, whatever
protocols it serves. Imported by the `AGENTS.md` of every Rust service.
[rust-http.md](rust-http.md) adds the rules for REST edge services, and
[seaorm.md](seaorm.md) the rules for services that store data.

## Crate

- A service is a library crate with a thin `src/main.rs`, so the start
  helper of its integration tests builds it through the same entry point as
  `main` ([testing.md](testing.md#black-box)).
- The library exposes only what `main.rs` and the start helper use: the
  `Config` type, the entry point `run` and what it takes beside its
  listeners, and the entry point of each operator subcommand `main` runs:
  `migrate`, when the service stores data, and any other, with their
  inputs. Every other item is `pub(crate)`.
- A service's source follows this layout, with only the folders it needs:

  ```text
  src/
  ├── main.rs       Loads Config, starts telemetry, binds the listeners and
  │                 calls run, or runs a subcommand
  ├── lib.rs        Declares modules; re-exports Config, run, the subcommands
  │                 and their inputs
  ├── config.rs     Config
  ├── server.rs     run and ServiceState
  ├── domain/       Domain functions and their errors, one module per area
  ├── api/          The REST transport (rust-http.md)
  ├── worker/       Background loops, one file per loop, and the runner that
  │                 starts and stops them
  ├── client/       Clients of other services and providers
  ├── migration/    Schema migrations (seaorm.md)
  ├── entity/       Generated SeaORM entities (seaorm.md)
  └── repository/   Repositories (seaorm.md)
  ```

## Layers

Transports and workers call the domain, and the domain calls data and
clients:

| Layer | Lives in | Owns |
| --- | --- | --- |
| Transport | `src/api/` for REST; one folder per protocol | Converting requests into domain inputs, and domain results into responses |
| Worker | `src/worker/` | Background loops that call domain functions on a schedule or a signal, as a transport does per request |
| Domain | `src/domain/` | Business rules, authorization and transactions |
| Data | `src/repository/`, `src/entity/`, `src/migration/` | Reading and writing tables, and the schema |
| Client | `src/client/` | Calling other services and providers, behind traits the domain defines |

- A **domain function** performs one business operation, such as creating a
  story. A transport handler calls one domain function per request, so every
  protocol a service serves shares the same rules. A precondition every
  request shares, such as checking the caller's user record, may run first
  as a domain function of its own, in an extractor.
- Domain functions must not use transport types: no axum, utoipa or HTTP
  types, and no request or response structs. They take typed inputs and the
  caller's user ID, never a `Principal`.
- A domain function that writes opens one transaction, passes it to every
  repository and helper it calls, and commits once. A helper that joins a
  caller's transaction takes it as a parameter and never commits or rolls
  back.
- Domain functions decide authorization from the service's own data,
  and deny with lorebay-problem's `PERMISSION_DENIED`.

## Errors

- Each domain area has one error enum, per
  [rust.md](../languages/rust.md#errors-and-data-structures), that converts
  into `Problem` with `From`, as
  [lorebay-problem](../../libs/rust/problem/README.md) shows.
- A service's own codes are `ErrorCode` constants in the domain module that
  returns them, under that area's category. Codes several services share
  come from lorebay-problem's catalog.
- Database, I/O and other internal failures convert with
  `Problem::internal`, so their cause reaches the logs and never the caller.
- Transports define no codes of their own. Protocol-level rejections come
  from the transport libs, such as lorebay-http's `validation.*` codes.

## Configuration

- `src/config.rs` holds one `Config` struct, which `main` loads with
  lorebay-config's `load`. Its env prefix is its Host's prefix when the
  service is a Host's server, such as `LOREBAY` for `lorebayd` in
  `services/daemon`, and otherwise its folder name in upper snake case:
  `services/media-api` reads `MEDIA_API__<SECTION>__<FIELD>`.
- In a service that isn't a Host's server, `Config` holds
  `profile: EnvProfile`, each lib's settings under the section name its README
  uses (`telemetry`, `http`, `auth`), the `database` section of
  [seaorm.md](seaorm.md#dependencies) when the service stores data, and the
  service's own keys. A Host's server takes lorebay-server's `ServerConfig`.
- A service that isn't a Host's server binds `listen_address`, which
  defaults to `0.0.0.0:8080`. One that serves BFF-only routes beside public
  ones also binds `internal_listen_address`, which defaults to
  `0.0.0.0:8081` ([rust-http.md](rust-http.md#policies-and-exposure)).
- A Host's server takes its listener keys, with each key's default or lack
  of one, from
  [lorebay-server](../../libs/rust/server/README.md#configuration).
- A service may start in roles. Its `roles` key lists the roles a process
  runs, each with its own listeners and workers, and defaults to every
  role.
- Secrets are `Secret` fields.
- `main` exits only when configuration cannot be loaded, such as a value of
  the wrong type. While the database is reachable, the service starts with
  default configuration: `run` logs one `error!` for each missing or invalid
  credential or provider setting, naming the key and never its value, and
  only the features that need it fail, as if the provider were unreachable.
  Database, listener, HTTP and telemetry settings must be valid.
- Local values live in the service's gitignored `.env`. `.env.example` names
  every key and holds no value.

## Startup and shutdown

1. `main` loads `Config`, starts telemetry with lorebay-telemetry's `init`
   and holds its guard until it returns, binds the listeners its roles
   serve, and calls `run` with them and lorebay-http's `shutdown_signal()`.
2. `run` connects to the service's stores and applies pending migrations
   ([seaorm.md](seaorm.md#migrations)).
3. `run` builds `ServiceState`, and Core's state in a service that embeds
   the Core library. It builds the routers its listeners serve, starts the
   workers of the roles it runs, marks `Readiness` ready, and serves until
   the shutdown future resolves.
4. One shutdown signal stops `serve`, every worker and every open stream, so
   draining never waits on a stream. lorebay-http's `serve` marks readiness
   draining and waits for in-flight requests; workers stop taking work and
   finish what they hold. `run` then closes its store connections and
   returns, and `main` drops the telemetry guard, which flushes spans and
   metrics.

- `run` takes its listeners and the shutdown future as parameters. It never
  binds a port, reads environment variables or listens for process signals.
- The start helper calls `run` with test configuration, each listener bound
  to `127.0.0.1:0` and a shutdown future it controls. It never calls telemetry's
  `init`
  ([lorebay-telemetry](../../libs/rust/telemetry/README.md#invariants)).
- `ServiceState` holds the long-lived resources, such as the database
  connection, the `AuthGuard` and provider clients. `run` builds it once and
  passes it to handlers, which pass what they need to domain functions.
  Nothing opens a connection per request.

## Container image

- A service's `Dockerfile` builds the binary in a build stage with
  `cargo build --release --locked --package lorebay-<name>`, and copies only
  the binary into the runtime stage.
- Both stages use base images pinned by version and digest. The runtime
  stage runs the binary as a non-root user.
- The image holds no secret and no environment's configuration. Config is
  read at start, so one image serves every environment.
