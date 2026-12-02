# Rust Services

How a Rust service, a crate that builds a server executable, is laid out,
configured, started and shipped. Imported by the `AGENTS.md` of every Rust
service. [rust-http.md](rust-http.md) adds the rules for the Web API it
serves, and [seaorm.md](seaorm.md) the rules for the data it stores.

## Crate

- A service is a library crate with a thin `src/main.rs`, so its
  integration tests start the executable built from the same entry point
  ([testing.md](testing.md#black-box)).
- The library exposes only what `main.rs` and the test configuration use:
  `Config`, the entry point `run`, and the entry point of each subcommand
  `main` runs, with their inputs. Every other item is `pub(crate)`.
- A service's source follows this layout, with only the folders it needs.
  Its `AGENTS.md` lists any further folder:

  ```text
  src/
  ├── main.rs       Parses arguments, loads Config, starts logging, binds the
  │                 listener and calls run, or runs a subcommand
  ├── lib.rs        Declares modules; re-exports Config, run and the
  │                 subcommands
  ├── config.rs     Config
  ├── server.rs     run and the server state
  ├── api/          The Web API (rust-http.md)
  ├── domain/       Domain functions and their errors, one module per area
  ├── worker/       Background jobs, one file per job
  ├── entity/       Generated SeaORM entities (seaorm.md)
  └── repository/   Repositories (seaorm.md)
  ```

## Layers

Transports and workers call the domain, and the domain calls the data
layer:

| Layer | Lives in | Owns |
| --- | --- | --- |
| Transport | `src/api/`; one folder per protocol | Converting requests into domain inputs, and domain results into responses |
| Worker | `src/worker/` | Background jobs that call domain functions on a schedule, as a transport does per request |
| Domain | `src/domain/` | Business rules, permission checks and transactions |
| Data | `src/repository/`, `src/entity/` and the service's migration crate | Reading and writing tables, and the schema |

- A **domain function** performs one business operation, such as adding a
  space member. A transport handler calls one domain function per request,
  so every protocol a service serves shares the same rules.
- Domain functions must not use transport types: no axum, HTTP or MCP
  types, and no request or response structs. They take typed inputs and the
  verified caller, never a raw token.
- Domain functions check the permissions of the operations they own.
  Transports never check permissions.
- A domain function that writes opens one transaction, passes it to every
  repository and helper it calls, and commits once. A helper that joins a
  caller's transaction takes it as a parameter and never commits or rolls
  back.

## Errors

- Each domain area has one error enum, per
  [rust.md](../languages/rust.md#errors-and-data-structures). Each transport
  converts it into its protocol's error with `From`, in one place.
- Database, I/O and other internal failures are logged with their cause
  and reach the caller only as an internal error.

## Configuration

- `src/config.rs` holds one `Config` struct, which `main` loads with
  lorebay-base's `load_config`, in layers: the defaults, then an optional
  config file named by a command-line flag, then environment variables. The
  variables carry the executable's name in upper snake case as their prefix,
  such as `LOREBAYD__`, and join nested keys with `__`.
- Secrets are `Secret` fields from lorebay-types.
- `main` exits on a config error before anything starts. The error names
  the key and never its value.
- The service's README lists every config key, its variable, its default
  and its values.

## Startup and shutdown

1. `main` loads `Config`, starts logging with lorebay-base's
   `init_logging`, binds the listen address, and calls `run` with the
   listener and a shutdown future that resolves on SIGINT or SIGTERM.
2. `run` opens the database and applies its migrations
   ([seaorm.md](seaorm.md#migrations)) before it serves any request.
3. `run` builds the server state and routers, starts its workers, and
   serves until the shutdown future resolves.
4. On shutdown, `run` stops accepting connections and waits for in-flight
   requests, and the workers finish the job they hold. `run` then closes the
   database and returns.

- `run` takes the listener and the shutdown future as parameters. It never
  binds a port, reads environment variables or listens for process signals.
- The server state holds the long-lived resources, such as the database
  connection and the file storage backend. `run` builds it once and passes
  it to handlers, which pass what they need to domain functions. Nothing
  opens a connection per request.

## Container image

- A service's image copies only the release binary into a base image
  pinned by version and digest, and runs it as a non-root user.
- The image holds no secret and no deployment's configuration. Config is
  read at start, so one image serves every deployment.
