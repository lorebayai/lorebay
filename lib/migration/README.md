# lorebay-lib-migration

The library's schema migrations and migration history.

## Usage

Enable the `sqlite` or `postgres` feature for the database your product uses.
Open and lock the product's startup transaction, then call
`Migrator::up_in_transaction` before applying any product migrations. The
product commits or rolls back the transaction.
For Postgres, use `MIGRATION_LOCK` as the transaction-scoped advisory key.
Enable `entity-generation` only for the disposable database helper and its binary.

Run `moon run lib/migration:format lib/migration:lint lib/migration:build`
from the workspace root. Run `moon run lib/migration:generate-entities` to
regenerate the core entities from Postgres. `DATABASE_URL` selects an empty,
disposable Postgres database; without it the script starts and removes a
Postgres 18.7 container. Both SQLite and Postgres use the generated files.
Run `moon run lib/migration:entities-check` to check the table prefix, column
types and generated diff.

## Docs

Start at the [library docs overview](../docs/overview.md).
