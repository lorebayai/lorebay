# lorebay-database

`lorebay-database` opens SQLite and Postgres pools from `DatabaseOptions`.
Pools wait up to 30 seconds for a connection; opening a pool gives up after
5 seconds. `is_database_timeout` recognizes pool and backend write timeouts
through an error's sources.
Use `Database::connection` for reads and `fetch_page` for keyset pages.
`Database::write` gives work inside each transaction 1 second on either
backend. A timeout rolls back the write. A commit that starts within the
bound can run past it. On SQLite, the write-lock wait has its own 1-second
timeout. `WriteError<E>` exposes its operation or database cause through
`std::error::Error::source` when `E` implements `Error + 'static`.
Migration code opens a separate read-write connection through
`DatabaseOptions::connect_for_migrations`. `RetentionRule` specifies a
table, its age column, and its retention window. `open_database` selects
a configured URL or a SQLite file in the data directory. `migrate`
runs the supplied OSS migrator, then `HostMigrations::of::<M>()`, in one
transaction under `MIGRATION_LOCK`, with awaited rollback on failure. The
host's migrator names its own prefixed history table; the default descriptor
runs no host set. OSS and host histories must differ. Implement
`MigrationSet` to preserve typed refusal errors; SeaORM migrators are
adapted automatically. Custom migration messages are returned without
SeaORM's `Custom Error:` prefix. `begin_read` uses repeatable-read isolation
on Postgres.

## Usage

Run from the repository root:

```bash
moon run libs/rust/database:format libs/rust/database:lint libs/rust/database:build
moon run libs/rust/database:integration
moon run libs/rust/database:integration-postgres
```

The Postgres scenarios use Docker.

## Configuration

Enable the `sqlite` and/or `postgres` Cargo features for the database
backends the Host uses. Both features are off by default. Opening a pool
requires the selected backend's feature. New SQLite files open with owner-only
permissions (mode `0600`).

## Invariants

Set every time column in application code through SeaORM's typed binding
with UTC `DateTime` values. On SQLite, sqlx stores a single `+00:00` spelling
per instant via `to_rfc3339_opts(AutoSi, false)`, so comparing the stored
text gives timestamp order.
