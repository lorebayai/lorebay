# lorebay-database

`lorebay-database` opens SQLite and Postgres pools from `DatabaseOptions`. Pools
wait up to `database.wait` for a connection; opening a pool gives up after 5
seconds. `is_database_timeout` recognizes connection failures and timeouts
through an error's sources, and `rolled_back_code` returns the Postgres code of
an error that rolled its transaction back, which can be tried again. Use
`Database::connection` for reads and `cursor_timestamp` for keyset cursors.
`one_unless_held` reads a row for a write, locked on Postgres, and finds nothing
while another transaction holds it. `Database::write` gives work inside each
transaction the write time, `database.write_time`, on either backend. A timeout
rolls back the write. A commit that starts within the bound can run past it. On
SQLite, the write-lock wait has its own timeout of the same length.
`WriteError<E>` exposes its operation or database cause through
`std::error::Error::source` when `E` implements `Error + 'static`. `begin_write`
and `commit_write` bound work in a caller-managed transaction on the database
side, without a client-side timeout. A write open past half the write time,
however it was started and ended, adds one to `lorebay.db.write.slow`
and logs a warning with `open_ms` and `begin_ms`, the wait for a connection and,
on SQLite, for the write lock. A write that waited as long to begin and never
did is reported with `open_ms` 0. Bounded writes also record
`lorebay.db.write.duration`, `lorebay.db.write.begin_wait`,
`lorebay.db.write.errors` (excluding domain refusals), and
`lorebay.db.pool.connections` per backend and pool. Migration code opens a
separate read-write
connection through `DatabaseOptions::connect_for_migrations`. `RetentionRule`
specifies a table, its age column, and its retention window. `migrate` runs the
supplied OSS migrator, then `HostMigrations::of::<M>()`, in one transaction
under `MIGRATION_LOCK`, with awaited rollback on failure. The host's migrator
names its own prefixed history table; the default descriptor runs no host set.
OSS and host histories must differ. `MigrationSet::protected_tables` names the
OSS tables a Host must not drop, change columns on, or reference with foreign
keys; refusals use `MigrateError`. Implement `MigrationSet` to preserve typed
refusal errors; SeaORM migrators are adapted automatically. Custom migration
messages are returned without SeaORM's `Custom Error:` prefix. `begin_read` uses
repeatable-read isolation on Postgres.

## Usage

Run from the repository root:

```bash
moon run libs/rust/database:format libs/rust/database:lint libs/rust/database:build
moon run libs/rust/database:integration
moon run libs/rust/database:integration-postgres
```

The Postgres scenarios use Docker.

## Configuration

The server's [`capacity` keys](../../../docs/reference/server-owners/configuration.md#everyday-settings)
set the pool's size and wait, the write time and SQLite's check interval.
`DatabaseOptions::from_url` keeps their defaults.

Enable the `sqlite` and/or `postgres` Cargo features for the database
backends the Host uses. Both features are off by default. Opening a pool
requires the selected backend's feature. New SQLite files open with owner-only
permissions (mode `0600`). The runtime pool of a writable SQLite file sets
`journal_mode=WAL` and `synchronous=NORMAL`: a process crash loses no committed
write, and a power loss can lose the latest ones. A copy of the database then
needs its `-wal` file, or every pool closed. Migration pools, read-only pools
and in-memory databases keep their modes. `Database::durable` selects a separate
pool with `synchronous=FULL` for SQLite writes that must reach disk before
publishing to another store.

## Invariants

Set every time column in application code through SeaORM's typed binding
with UTC `DateTime` values. On SQLite, sqlx stores a single `+00:00` spelling
per instant via `to_rfc3339_opts(AutoSi, false)`, so comparing the stored
text gives timestamp order.
