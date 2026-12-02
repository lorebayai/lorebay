# lorebay-daemon-migration

Lorebay's schema migrations and migration history.

## Usage

The server opens its startup transaction and calls
`Migrator::up_in_transaction`, which applies the library's migrations first
and Lorebay's second without committing. The server owns the commit.
Run `moon run libs/rust/daemon-migration:format libs/rust/daemon-migration:lint libs/rust/daemon-migration:build`
from the workspace root. Run `moon run libs/rust/daemon-migration:generate-entities`
to regenerate Lorebay's entities from Postgres. `DATABASE_URL` selects an empty,
disposable Postgres database; without it the script starts and removes a
Postgres 18.7 container. SQLite uses the same generated files.
Run `moon run libs/rust/daemon-migration:entities-check` to check column types and the
generated diff. Run `moon run services/daemon:integration` for the server's startup
scenarios on SQLite.

## Docs

Start at the [docs overview](../../../docs/overview.md).
