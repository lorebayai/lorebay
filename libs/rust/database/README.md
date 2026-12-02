# lorebay-database

`lorebay-database` is the crate for connecting to SQLite and Postgres,
migrating under one lock, cursors and bounded writes. It exports nothing
yet.

## Usage

Run from the repository root:

```bash
moon run libs/rust/database:format libs/rust/database:lint libs/rust/database:build
```
