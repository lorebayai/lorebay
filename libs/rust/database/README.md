# lorebay-database

`lorebay-database` is the crate for connecting to SQLite and Postgres,
migrating under one lock, cursors and bounded writes. It exports
`RetentionRule`, which specifies a table, its age column, and its retention
window. `open_database` selects a configured URL or a SQLite file in the
data directory. `migrate_database` runs a supplied migration operation in
one transaction under the shared lock. `begin_read` uses repeatable-read
isolation on Postgres.

## Usage

Run from the repository root:

```bash
moon run libs/rust/database:format libs/rust/database:lint libs/rust/database:build
```

## Configuration

Enable the `sqlite` and/or `postgres` Cargo features for the database
backends the Host uses.
