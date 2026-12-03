# lorebay-database

`lorebay-database` is the crate for connecting to SQLite and Postgres,
migrating under one lock, cursors and bounded writes. It exports
`RetentionRule`, which names the rows of a table the retention job deletes.

## Usage

Run from the repository root:

```bash
moon run libs/rust/database:format libs/rust/database:lint libs/rust/database:build
```
