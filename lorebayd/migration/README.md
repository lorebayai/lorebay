# lorebayd-migration

Lorebay's schema migrations and migration history.

## Usage

The server opens its startup transaction and calls
`Migrator::up_in_transaction`, which applies the library's migrations first
and Lorebay's second without committing. The server owns the commit.
Run `moon run lorebayd/migration:format lorebayd/migration:lint lorebayd/migration:build`
from the workspace root. Run `moon run lorebayd/migration:generate-entities`
to regenerate Lorebay's entities from Postgres. `DATABASE_URL` selects an empty,
disposable Postgres database; without it the script starts and removes a
Postgres 18.7 container. SQLite uses the same generated files.
Run `moon run lorebayd/migration:entities-check` to check column types and the
generated diff. Run `moon run lorebayd/migration:integration` for the composed
migration CLI scenarios on SQLite and the documented Postgres test service.

## Docs

Start at the [docs overview](../../docs/overview.md).
