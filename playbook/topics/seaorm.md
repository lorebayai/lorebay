# SeaORM

How a Rust crate stores data through SeaORM: dependencies, migrations,
generated entities, repositories, schema, queries and transactions. SQLite
is the backend the rules are written for; a rule that differs on Postgres,
the library's other backend
([Library architecture](../../lib/docs/architecture/library.md#41-database-backends-and-dependencies)),
says so. Imported
by the `AGENTS.md` of every Rust project that uses SeaORM.

## Dependencies

- Workspace dependencies set `default-features = false` and `runtime-tokio`
  for both crates, plus `macros` for `sea-orm`. They select no driver.
- A crate that opens SQLite connections enables `sqlx-sqlite`. A Postgres
  consumer enables `sqlx-postgres`. The library's core and migration
  crates each expose `sqlite` and `postgres` features for their SeaORM
  dependency. MCP forwards those features to core.
- The tables hold only INTEGER and TEXT
  ([Data model](../../lib/docs/architecture/data-model.md#3-conventions)), so no
  `with-*` feature is needed until a column needs one.
- `sea-orm-cli` runs at the version of the workspace's `sea-orm`.

## Layout

- The library owns `libs/rust/core-migration/` and Lorebay owns
  `libs/rust/daemon-migration/`. Each crate exports its `Migrator`. Its
  `src/migration/mod.rs` lists its migrations in order. Each migration is one
  file named `mYYYYMMDD_NNNNNN_<verb>_<table>.rs`, such as
  `m20261125_000001_create_space_tables.rs`.
- `src/entity/` holds the generated entities, one file per table.
- `src/repository/<table>.rs` holds one table's repository, named for the
  table without the library's `space_` prefix, such as
  `src/repository/task.rs` for `space_task`.

## Migrations

- The data model docs are the schema's home: the
  [library's](../../lib/docs/architecture/data-model.md) for its migrations
  and [Lorebay's](../../docs/architecture/data-model.md) for `lorebayd`'s.
  The schema each group of migrations builds must match its doc's SQLite
  DDL, and a schema change updates that doc in the same pull request.
- Migrations use SeaORM's schema builder: `DeriveIden` enums for table and
  column names, the `schema` helpers and `SchemaManager`. Partial indexes
  use the index builder's `and_where`, and CHECK constraints the table
  builder's `check`.
- Integer columns must use the big integer type (`big_integer`,
  `big_integer_null` or `ColumnDef::big_integer`), so they are 64-bit on
  Postgres and remain INTEGER on SQLite.
- The application must generate every primary key before the insert.
  Migrations must declare TEXT NOT NULL primary keys with no auto-increment
  or database default, as
  [Data model](../../lib/docs/architecture/data-model.md#3-conventions)
  requires.
- Until the team's first fixed deployment, migrations may be edited in
  place and no upgrade path is written. Changes that leave older databases
  or data directories unusable must say so in the affected artifact's
  CHANGELOG. After that deployment, applied migrations must never be
  edited, renamed or reordered; a schema change must use a new migration.
- `down` reverses `up` and runs only against disposable databases.
- `run` applies the library migrations first and the product migrations
  second in one transaction before it serves any request. Each group
  records its own history. The product opens and locks the startup
  transaction: SQLite uses its immediate write lock, and a Postgres caller
  uses a transaction-scoped advisory lock. It calls the library's
  `Migrator::up_in_transaction` before its own migrations and alone owns
  commit and rollback. A failed migration rolls back both groups and stops
  startup.

## Entities

- Each migration crate runs `sea-orm-cli generate entity` on a disposable
  Postgres database for its own tables. The library applies only its
  migrations and generates `libs/rust/core/src/entity/`. Lorebay applies
  both groups and selects only its tables for `services/daemon/src/entity/`.
  Generated relations stay within each group.
- Both backends use the same generated entity files. `DATABASE_URL` selects
  an empty disposable database; when unset, the script starts a disposable
  Postgres container. The Postgres generator ignores partial unique indexes
  when inferring unconditional uniqueness, so generation keeps those indexes.
  Multi-column unique indexes must have fixed names; migrations define the
  indexes, and generated entities' `unique_key` attributes are not a schema
  source. `moon ci` regenerates and checks the diff, column types and library
  table prefix. Commit the generated entities with the migration and never
  edit them by hand.
- Generated entities are exempt from the
  [data struct rule](../languages/rust.md#errors-and-data-structures), because
  `sea-orm-cli` owns their definitions.
- Each migration crate README names its generation command. Run
  `moon run :generate-entities` to run both. Regenerate the affected entities
  in the same commit as a migration change and format them with `cargo fmt`.
- Lint exceptions the generated code needs go on the `mod entity;`
  declaration as `#[expect(clippy::<lint>, reason = "...")]`, with
  sea-orm-cli named in the reason. Generated files are never patched to
  satisfy a lint.
- Entities carry no behavior, so the generated `ActiveModelBehavior` impls
  stay empty. Domain functions set IDs, keys, timestamps and derived values.
- Statuses and kinds must remain `String` in generated entities, as
  sea-orm-cli emits them. Their enum types belong in the domain layer, added
  with their first consumer. The domain layer must convert between these
  enums and entity strings at its boundary; CHECK constraints guard the
  stored values.

## Repositories

- A **repository** owns one table. It is a struct borrowing a connection,
  generic over `ConnectionTrait`, so the same methods run on the pool and
  inside a transaction.
- Repository methods take and return entity `Model`s, `ActiveModel`s and
  plain filter values, except that a read-only listing across several
  tables may return a projection struct defined beside the repository.
  They hold no business rule and never commit or roll back.
- Domain functions build `ActiveModel`s, setting keys and timestamps.
  Transports never build `ActiveModel`s.
- `run` opens one `DatabaseConnection` per process and holds it in its
  state. On SQLite, its connect options turn on foreign keys for every
  connection and set a busy timeout, so a writer waits for the current one
  instead of failing.

## Queries

Queries use the first of these that can express them:

1. SeaORM's entity API: `find` and `filter`, `insert` and `insert_many`,
   `update_many`, `delete_many`, and `on_conflict` for upserts.
2. sea-query's builders, for subqueries, CTEs, `RETURNING`, aggregates and
   `LIKE` with an `ESCAPE` character.
3. Raw SQL, only for a construct neither can express.

- Columns are named through entity `Column`s or `DeriveIden`, and values are
  bound through the builders. No value is ever formatted into a SQL string.
- Whenever a workspace crate depends on SeaORM, `clippy.toml` lists SeaORM's
  raw-SQL entry points under `disallowed-methods`: `Statement::from_string`,
  `Statement::from_sql_and_values`, `ConnectionTrait::execute_unprepared` and
  sea-query's `Expr::cust` family.
- A raw-SQL exception uses
  `#[expect(clippy::disallowed_methods, reason = "...")]` on the narrowest
  item, with a reason naming the missing builder capability.
- Queries never run once per row when a bulk form exists: read with
  `is_in`, write with `insert_many`, upsert with `on_conflict`, update and
  delete by predicate, and aggregate in SQL. Inputs are deduplicated before
  they reach a query. A per-row query that cannot be avoided carries a
  comment saying why.

## Transactions

- Keep file storage calls and outbound HTTP requests outside write
  transactions. See the [operation order](../../lib/docs/architecture/library.md#71-run-one-write).
- On SQLite, a transaction that writes must begin with
  `begin_with_options` and `SqliteTransactionMode::Immediate`, taking the
  write lock before its first read. A deferred transaction that reads and
  then writes fails with `SQLITE_BUSY` when another connection writes in
  between, and the busy timeout cannot recover it. SQLite has no
  `FOR UPDATE`; the immediate write lock takes its place.
- On Postgres, a transaction that reads a row and then writes it must lock
  the row in that read with `FOR UPDATE`. Code that runs on both backends
  does both: it begins as SQLite requires and locks as Postgres requires.
- A read that needs one consistent view across several queries runs in a
  deferred transaction; a single query needs none.

## Tests

- Server integration scenarios must run on both SQLite and Postgres, with a
  fresh database per scenario ([testing.md](testing.md#black-box)). The start
  helper must apply migrations through server startup, as production does.
- The library's scenarios run on Postgres: each creates its own database
  and applies the library's `Migrator`, as
  [Library architecture](../../lib/docs/architecture/library.md#15-tests-on-postgres)
  describes.
