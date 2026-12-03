# lorebay-database

`lorebay-database` opens SQLite and Postgres pools from `DatabaseOptions`.
Use `Database::connection` for reads and `fetch_page` for keyset pages.
`Database::write` runs each write in one transaction, with a 1-second
transaction bound on Postgres and a 1-second write-lock wait on SQLite.
Migration code opens a separate read-write connection through
`DatabaseOptions::connect_for_migrations`. `RetentionRule` specifies a
table, its age column, and its retention window. `open_database` selects
a configured URL or a SQLite file in the data directory. `migrate_database`
runs a supplied migration operation in one transaction under the shared
`MIGRATION_LOCK`. `begin_read` uses repeatable-read isolation on Postgres.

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
backends the Host uses.
