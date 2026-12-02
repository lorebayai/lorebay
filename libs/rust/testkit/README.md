# lorebay-testkit

`lorebay-testkit` holds helpers for tests. `database::sqlite` gives a fresh
SQLite file and `database::postgres` a fresh database on the test Postgres
server. Crates take it as a dev-dependency only.

## Usage

Run from the repository root:

```bash
moon run libs/rust/testkit:format libs/rust/testkit:lint libs/rust/testkit:build
```
