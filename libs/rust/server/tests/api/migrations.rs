use std::collections::{BTreeMap, BTreeSet};
use std::env;
use std::time::Duration;

use chrono::Utc;
use lorebay_database::{DatabaseOptions, HostMigrations, MIGRATION_LOCK, MigrateError, migrate};
use lorebay_server::{MigrationRefusal, OssMigrator, Server, ServerError};
use lorebay_testkit::database::{PostgresDatabase, SqliteFile, postgres, sqlite};
use sea_orm::sea_query::{
    Alias, ColumnDef, Expr, ExprTrait, ForeignKey as ForeignKeyBuilder, Func, IntoIden, Order,
    Query, Table,
};
use sea_orm::{
    ConnectOptions, ConnectionTrait, Database, DatabaseConnection, DbBackend, DbErr, DynIden,
    Statement, TransactionTrait,
};
use sea_orm_migration::{MigrationName, MigrationTrait, MigratorTrait, SchemaManager, async_trait};
use tokio::time::{sleep, timeout};
use uuid::Uuid;

use crate::STARTUP_TIMEOUT;
use crate::helpers::Fixture as ServerFixture;

#[tokio::test]
async fn postgres_schema_uses_uuid_and_timestamptz() {
    if env::var("LOREBAY_TEST_DATABASE").is_ok_and(|backend| backend != "postgres") {
        return;
    }
    let fixture = Fixture::open(DbBackend::Postgres).await;
    migrate(&fixture.database, OssMigrator, HostMigrations::default())
        .await
        .unwrap();
    let extension = fixture
        .database
        .query_one(
            Query::select()
                .column(Alias::new("extname"))
                .from(Alias::new("pg_extension"))
                .and_where(Expr::col(Alias::new("extname")).eq("pg_trgm")),
        )
        .await
        .unwrap();
    assert!(extension.is_some(), "OSS migrations create pg_trgm");
    let columns = fixture
        .database
        .query_all(
            Query::select()
                .columns([
                    Alias::new("table_name"),
                    Alias::new("column_name"),
                    Alias::new("data_type"),
                ])
                .from((Alias::new("information_schema"), Alias::new("columns")))
                .and_where(Expr::col(Alias::new("table_schema")).eq("public")),
        )
        .await
        .unwrap();
    assert!(!columns.is_empty());
    for row in columns {
        let table: String = row.try_get("", "table_name").unwrap();
        let column: String = row.try_get("", "column_name").unwrap();
        let data_type: String = row.try_get("", "data_type").unwrap();
        if table == "lorebay_migration" && column == "applied_at" {
            continue;
        }
        let expected = if matches!(
            table.as_str(),
            "erasure_journal_mark" | "export_revocation_position" | "restore_state"
        ) && column == "id"
        {
            Some("boolean")
        } else if table == "space_person" && column == "space_role_cap_set_by" {
            Some("text")
        } else if column == "id" || column.ends_with("_id") || column.ends_with("_by") {
            Some("uuid")
        } else if column.ends_with("_at") || column.ends_with("_until") {
            Some("timestamp with time zone")
        } else {
            None
        };
        if let Some(expected) = expected {
            assert_eq!(data_type, expected, "{table}.{column}");
        }
    }
    fixture.close().await;
}

struct ForeignKeyColumns {
    child_table: String,
    constraint_name: String,
    pairs: Vec<(Option<String>, Option<String>)>,
    parent_table: String,
}

#[tokio::test]
async fn tenant_foreign_keys_carry_tenant_id() {
    for backend in selected_backends() {
        let fixture = Fixture::open(backend).await;
        migrate(&fixture.database, OssMigrator, HostMigrations::default())
            .await
            .unwrap();
        let tenant_tables = tables_with_tenant_id(&fixture.database).await;
        let foreign_keys = foreign_key_columns(&fixture.database).await;
        let mut checked = 0_usize;
        let mut violations = Vec::new();
        for fk in foreign_keys {
            let pairs = resolve_foreign_key_pairs(&fk);
            if !tenant_tables.contains(&fk.child_table) || !tenant_tables.contains(&fk.parent_table)
            {
                continue;
            }
            // Account-scoped rows in account_person are not tenant rows (data-model.md).
            if fk.parent_table == "account_person" {
                continue;
            }
            checked += 1;
            if !pairs
                .iter()
                .any(|(from, to)| from == "tenant_id" && to == "tenant_id")
            {
                violations.push(format!(
                    "{} ({}) {:?} -> {}",
                    fk.child_table, fk.constraint_name, pairs, fk.parent_table
                ));
            }
        }
        assert!(checked > 0, "expected at least one tenant foreign key");
        assert!(
            violations.is_empty(),
            "tenant foreign keys missing tenant_id -> tenant_id: {}",
            violations.join("; ")
        );
        fixture.close().await;
    }
}

fn resolve_foreign_key_pairs(fk: &ForeignKeyColumns) -> Vec<(String, String)> {
    assert!(
        !fk.pairs.is_empty(),
        "unresolved foreign key {} on {} -> {}",
        fk.constraint_name,
        fk.child_table,
        fk.parent_table
    );
    fk.pairs
        .iter()
        .map(|(from, to)| {
            let from = from.as_deref().unwrap_or_else(|| {
                panic!(
                    "unresolved child column on {} ({}) -> {}",
                    fk.child_table, fk.constraint_name, fk.parent_table
                )
            });
            let to = to.as_deref().unwrap_or_else(|| {
                panic!(
                    "unresolved parent column on {} ({}) -> {}",
                    fk.child_table, fk.constraint_name, fk.parent_table
                )
            });
            (from.to_owned(), to.to_owned())
        })
        .collect()
}

async fn tables_with_tenant_id(database: &DatabaseConnection) -> BTreeSet<String> {
    if database.get_database_backend() == DbBackend::Postgres {
        return database
            .query_all(
                Query::select()
                    .column(Alias::new("table_name"))
                    .from((Alias::new("information_schema"), Alias::new("columns")))
                    .and_where(Expr::col(Alias::new("table_schema")).eq("public"))
                    .and_where(Expr::col(Alias::new("column_name")).eq("tenant_id")),
            )
            .await
            .unwrap()
            .into_iter()
            .map(|row| row.try_get_by_index(0).unwrap())
            .collect();
    }
    let mut out = BTreeSet::new();
    for table in tables(database).await {
        let rows = database
            .query_all(
                Query::select()
                    .column(Alias::new("name"))
                    .from_function(
                        Func::cust(Alias::new("pragma_table_info")).arg(table.as_str()),
                        Alias::new("cols"),
                    )
                    .and_where(Expr::col(Alias::new("name")).eq("tenant_id")),
            )
            .await
            .unwrap();
        if !rows.is_empty() {
            out.insert(table);
        }
    }
    out
}

async fn foreign_key_columns(database: &DatabaseConnection) -> Vec<ForeignKeyColumns> {
    if database.get_database_backend() == DbBackend::Postgres {
        postgres_foreign_keys(database).await
    } else {
        sqlite_foreign_keys(database).await
    }
}

#[expect(
    clippy::disallowed_methods,
    reason = "SeaQuery cannot express pg_constraint array unnest with ordinality or name casts"
)]
async fn postgres_foreign_keys(database: &DatabaseConnection) -> Vec<ForeignKeyColumns> {
    let sql = "\
        SELECT \
            c.conname::text AS constraint_name, \
            child.relname::text AS child_table, \
            parent.relname::text AS parent_table, \
            child_attr.attname::text AS child_column, \
            parent_attr.attname::text AS parent_column \
        FROM pg_constraint c \
        JOIN pg_class child ON child.oid = c.conrelid \
        JOIN pg_namespace child_ns ON child_ns.oid = child.relnamespace \
        JOIN pg_class parent ON parent.oid = c.confrelid \
        JOIN pg_namespace parent_ns ON parent_ns.oid = parent.relnamespace \
        LEFT JOIN LATERAL unnest(c.conkey, c.confkey) WITH ORDINALITY \
            AS cols(child_attnum, parent_attnum, ord) ON TRUE \
        LEFT JOIN pg_attribute child_attr \
            ON child_attr.attrelid = c.conrelid \
           AND child_attr.attnum = cols.child_attnum \
           AND NOT child_attr.attisdropped \
        LEFT JOIN pg_attribute parent_attr \
            ON parent_attr.attrelid = c.confrelid \
           AND parent_attr.attnum = cols.parent_attnum \
           AND NOT parent_attr.attisdropped \
        WHERE c.contype = 'f' \
          AND child_ns.nspname = 'public' \
          AND parent_ns.nspname = 'public' \
        ORDER BY child.relname, c.conname, cols.ord";
    let rows = database
        .query_all_raw(Statement::from_string(DbBackend::Postgres, sql))
        .await
        .unwrap();
    group_foreign_keys(rows.into_iter().map(|row| {
        (
            (
                row.try_get("", "child_table").unwrap(),
                row.try_get("", "constraint_name").unwrap(),
            ),
            row.try_get("", "parent_table").unwrap(),
            row.try_get("", "child_column").unwrap(),
            row.try_get("", "parent_column").unwrap(),
        )
    }))
}

async fn sqlite_foreign_keys(database: &DatabaseConnection) -> Vec<ForeignKeyColumns> {
    let mut entries = Vec::new();
    for table in tables(database).await {
        let rows = database
            .query_all(
                Query::select()
                    .columns(["id", "table", "from", "to"].map(Alias::new))
                    .from_function(
                        Func::cust(Alias::new("pragma_foreign_key_list")).arg(table.as_str()),
                        Alias::new("fks"),
                    )
                    .order_by(Alias::new("id"), Order::Asc)
                    .order_by(Alias::new("seq"), Order::Asc),
            )
            .await
            .unwrap();
        for row in rows {
            let id: i64 = row.try_get("", "id").unwrap();
            entries.push((
                (table.clone(), format!("fk#{id}")),
                row.try_get("", "table").unwrap(),
                row.try_get("", "from").unwrap(),
                row.try_get("", "to").unwrap(),
            ));
        }
    }
    group_foreign_keys(entries)
}

fn group_foreign_keys(
    rows: impl IntoIterator<Item = ((String, String), String, Option<String>, Option<String>)>,
) -> Vec<ForeignKeyColumns> {
    let mut grouped: BTreeMap<(String, String), ForeignKeyColumns> = BTreeMap::new();
    for ((child_table, constraint_name), parent_table, from, to) in rows {
        let entry = grouped
            .entry((child_table.clone(), constraint_name.clone()))
            .or_insert_with(|| ForeignKeyColumns {
                child_table,
                constraint_name,
                pairs: Vec::new(),
                parent_table,
            });
        if from.is_some() || to.is_some() {
            entry.pairs.push((from, to));
        }
    }
    grouped.into_values().collect()
}

#[tokio::test]
async fn one_migration_lock_one_ordered_run() {
    for backend in selected_backends() {
        let fixture = Fixture::open(backend).await;
        let first = fixture.connect().await;
        let second = fixture.connect().await;
        let holder = fixture.connect().await;
        let lock = if backend == DbBackend::Postgres {
            let transaction = holder.begin().await.unwrap();
            transaction
                .query_one(
                    Query::select()
                        .expr(Func::cust(Alias::new("pg_advisory_xact_lock")).arg(MIGRATION_LOCK)),
                )
                .await
                .unwrap();
            Some(transaction)
        } else {
            None
        };
        let starting = [first, second].map(|database| {
            tokio::spawn(async move {
                let migrated = migrate(&database, OssMigrator, HostMigrations::of::<Host>()).await;
                database.close().await.unwrap();
                migrated.unwrap();
            })
        });
        if let Some(lock) = lock {
            wait_for_migrations(&fixture.database).await;
            assert!(tables(&fixture.database).await.is_empty());
            lock.commit().await.unwrap();
        }
        holder.close().await.unwrap();
        for start in starting {
            timeout(STARTUP_TIMEOUT, start).await.unwrap().unwrap();
        }
        let rows = fixture
            .database
            .query_all(
                Query::select()
                    .column(Alias::new("ordinal"))
                    .from(Alias::new("ref_run")),
            )
            .await
            .unwrap();
        assert_eq!(rows.len(), 2);
        let actual: BTreeSet<i32> = rows
            .into_iter()
            .map(|row| row.try_get("", "ordinal").unwrap())
            .collect();
        assert_eq!(actual, BTreeSet::from([1, 2]));
        fixture.close().await;
    }
}

#[tokio::test]
async fn one_migration_lock_one_ordered_run_rolls_back_host_failure() {
    for backend in selected_backends() {
        let fixture = Fixture::open(backend).await;
        assert!(
            migrate(
                &fixture.database,
                OssMigrator,
                HostMigrations::of::<FailingHost>()
            )
            .await
            .is_err()
        );
        assert!(tables(&fixture.database).await.is_empty());
        migrate(&fixture.database, OssMigrator, HostMigrations::of::<Host>())
            .await
            .unwrap();
        fixture.close().await;
    }
}

#[tokio::test]
async fn migrate_refuses_database_that_holds_earlier_tenancy_migration() {
    for backend in selected_backends() {
        let fixture = Fixture::open(backend).await;
        let database = &fixture.database;
        migrate(database, OssMigrator, HostMigrations::default())
            .await
            .unwrap();
        let history = "lorebay_migration";
        let first = versions(database, history).await.pop_first().unwrap();
        let rename = Query::update()
            .table(Alias::new(history))
            .value(Alias::new("version"), "m20261201_01_create_tenancy")
            .and_where(Expr::col(Alias::new("version")).eq(first))
            .to_owned();
        database.execute(&rename).await.unwrap();
        // Sorts first, so the old name must be looked for before any unknown one.
        let unknown = Query::insert()
            .into_table(Alias::new(history))
            .columns([Alias::new("version"), Alias::new("applied_at")])
            .values_panic(["m20260101_00_unknown".into(), 0_i64.into()])
            .to_owned();
        database.execute(&unknown).await.unwrap();
        let before = (tables(database).await, versions(database, history).await);

        let error = migrate(database, OssMigrator, HostMigrations::of::<Host>())
            .await
            .unwrap_err();

        assert!(
            matches!(&error, MigrateError::Failed(error) if error.downcast_ref() == Some(&MigrationRefusal::EarlierSchema)),
            "{error:#}"
        );
        let after = (tables(database).await, versions(database, history).await);
        assert_eq!(after, before);
        assert!(!after.0.contains("ref_run"), "host migrations ran");
        fixture.close().await;
    }
}

fn selected_backends() -> Vec<DbBackend> {
    match env::var("LOREBAY_TEST_DATABASE").as_deref() {
        Ok("sqlite") => vec![DbBackend::Sqlite],
        Ok("postgres") => vec![DbBackend::Postgres],
        _ => vec![DbBackend::Sqlite, DbBackend::Postgres],
    }
}

struct Fixture {
    database: DatabaseConnection,
    url: String,
    _sqlite: Option<SqliteFile>,
    postgres: Option<PostgresDatabase>,
}

impl Fixture {
    async fn open(backend: DbBackend) -> Self {
        let (file, postgres, url) = if backend == DbBackend::Postgres {
            let postgres = postgres().await.unwrap();
            let url = postgres.url();
            (None, Some(postgres), url)
        } else {
            let file = sqlite().unwrap();
            let url = format!("sqlite://{}?mode=rwc", file.path().display());
            (Some(file), None, url)
        };
        Self {
            database: connect(&url).await,
            url,
            _sqlite: file,
            postgres,
        }
    }

    async fn connect(&self) -> DatabaseConnection {
        connect(&self.url).await
    }

    async fn close(self) {
        self.database.close().await.unwrap();
        if let Some(postgres) = self.postgres {
            postgres.remove().await.unwrap();
        }
    }
}

async fn connect(url: &str) -> DatabaseConnection {
    let mut options = ConnectOptions::new(url);
    options
        .max_connections(1)
        .sqlx_logging(false)
        .map_sqlx_sqlite_opts(|options| options.foreign_keys(true).busy_timeout(STARTUP_TIMEOUT));
    Database::connect(options).await.unwrap()
}

async fn tables(database: &DatabaseConnection) -> BTreeSet<String> {
    let query = if database.get_database_backend() == DbBackend::Postgres {
        Query::select()
            .column(Alias::new("table_name"))
            .from((Alias::new("information_schema"), Alias::new("tables")))
            .and_where(Expr::col(Alias::new("table_schema")).eq("public"))
            .to_owned()
    } else {
        Query::select()
            .column(Alias::new("name"))
            .from(Alias::new("sqlite_master"))
            .and_where(Expr::col(Alias::new("type")).eq("table"))
            .to_owned()
    };
    database
        .query_all(&query)
        .await
        .unwrap()
        .into_iter()
        .map(|row| row.try_get_by_index(0).unwrap())
        .collect()
}

async fn versions(database: &DatabaseConnection, history: &str) -> BTreeSet<String> {
    database
        .query_all(
            Query::select()
                .column(Alias::new("version"))
                .from(Alias::new(history)),
        )
        .await
        .unwrap()
        .into_iter()
        .map(|row| row.try_get_by_index(0).unwrap())
        .collect()
}

async fn wait_for_migrations(database: &DatabaseConnection) {
    timeout(STARTUP_TIMEOUT, async {
        loop {
            let waiting = database
                .query_all(
                    Query::select()
                        .column(Alias::new("pid"))
                        .from(Alias::new("pg_locks"))
                        .and_where(Expr::col(Alias::new("locktype")).eq("advisory"))
                        .and_where(
                            Expr::col(Alias::new("objid"))
                                .cast_as(Alias::new("bigint"))
                                .eq(MIGRATION_LOCK & i64::from(u32::MAX)),
                        )
                        .and_where(Expr::col(Alias::new("granted")).eq(false))
                        .and_where(
                            Expr::col(Alias::new("database")).in_subquery(
                                Query::select()
                                    .column(Alias::new("oid"))
                                    .from(Alias::new("pg_database"))
                                    .and_where(
                                        Expr::col(Alias::new("datname"))
                                            .eq(Func::cust(Alias::new("current_database"))),
                                    )
                                    .to_owned(),
                            ),
                        ),
                )
                .await
                .unwrap();
            if waiting.len() == 2 {
                break;
            }
            sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .expect("both starters wait behind the shared migration lock");
}

struct Host;
struct FailingHost;
struct First;
struct Second;
struct Failure;

#[async_trait::async_trait]
impl MigratorTrait for Host {
    fn migration_table_name() -> DynIden {
        Alias::new("ref_migration").into_iden()
    }
    fn migrations() -> Vec<Box<dyn MigrationTrait>> {
        vec![Box::new(First), Box::new(Second)]
    }
}

#[async_trait::async_trait]
impl MigratorTrait for FailingHost {
    fn migration_table_name() -> DynIden {
        Alias::new("ref_migration").into_iden()
    }
    fn migrations() -> Vec<Box<dyn MigrationTrait>> {
        vec![Box::new(First), Box::new(Failure)]
    }
}

impl MigrationName for First {
    fn name(&self) -> &str {
        "z_first"
    }
}
impl MigrationName for Second {
    fn name(&self) -> &str {
        "a_second"
    }
}
impl MigrationName for Failure {
    fn name(&self) -> &str {
        "failure"
    }
}

#[async_trait::async_trait]
impl MigrationTrait for First {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        assert!(manager.has_table("export_revocation_position").await?);
        let connection = manager.get_connection();
        manager
            .create_table(
                Table::create()
                    .table(Alias::new("ref_run"))
                    .col(
                        ColumnDef::new(Alias::new("ordinal"))
                            .integer()
                            .not_null()
                            .primary_key(),
                    )
                    .to_owned(),
            )
            .await?;
        connection
            .execute(
                Query::insert()
                    .into_table(Alias::new("ref_run"))
                    .columns([Alias::new("ordinal")])
                    .values_panic([1.into()]),
            )
            .await?;
        Ok(())
    }
}

#[async_trait::async_trait]
impl MigrationTrait for Second {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager
            .get_connection()
            .execute(
                Query::insert()
                    .into_table(Alias::new("ref_run"))
                    .columns([Alias::new("ordinal")])
                    .values_panic([2.into()]),
            )
            .await?;
        Ok(())
    }
}

#[async_trait::async_trait]
impl MigrationTrait for Failure {
    async fn up(&self, _manager: &SchemaManager) -> Result<(), DbErr> {
        Err(DbErr::Custom("host migration failed".into()))
    }
}

async fn seed_account_row(database: &DatabaseConnection, account_id: Uuid) {
    let tenant_id = Uuid::now_v7();
    let now = Utc::now().fixed_offset();
    database
        .execute(
            Query::insert()
                .into_table(Alias::new("space_tenant"))
                .columns(["id", "name", "slug", "created_at"].map(Alias::new))
                .values_panic([tenant_id.into(), "Alice".into(), "alice".into(), now.into()]),
        )
        .await
        .unwrap();
    let columns = [
        "id",
        "namespace_tenant_id",
        "name",
        "time_zone",
        "signed_in_before",
        "display_revision",
        "created_at",
        "updated_at",
    ];
    database
        .execute(
            Query::insert()
                .into_table(Alias::new("account"))
                .columns(columns.map(Alias::new))
                .values_panic([
                    account_id.into(),
                    tenant_id.into(),
                    "Alice".into(),
                    "UTC".into(),
                    false.into(),
                    3_i64.into(),
                    now.into(),
                    now.into(),
                ]),
        )
        .await
        .unwrap();
}

#[tokio::test]
async fn appearance_migration_upgrades_earlier_database_without_data_loss() {
    let fixture = ServerFixture::unmigrated().await;
    let options = DatabaseOptions::from_url(fixture.config.database_url.clone().unwrap()).unwrap();
    let database = options.connect_for_migrations().await.unwrap();
    migrate(&database, OssMigrator, HostMigrations::default())
        .await
        .unwrap();
    let account_id = Uuid::now_v7();
    seed_account_row(&database, account_id).await;
    database
        .execute(Table::drop().table(Alias::new("appearance")))
        .await
        .unwrap();
    database
        .execute(
            Query::delete()
                .from_table(Alias::new("lorebay_migration"))
                .and_where(Expr::col(Alias::new("version")).eq("m20261201_27_create_appearance")),
        )
        .await
        .unwrap();
    assert!(!tables(&database).await.contains("appearance"));
    migrate(&database, OssMigrator, HostMigrations::default())
        .await
        .unwrap();
    assert!(tables(&database).await.contains("appearance"));
    let row = database
        .query_one(
            Query::select()
                .column(Alias::new("display_revision"))
                .from(Alias::new("account"))
                .and_where(Expr::col(Alias::new("id")).eq(account_id)),
        )
        .await
        .unwrap()
        .unwrap();
    assert_eq!(row.try_get_by_index::<i64>(0).unwrap(), 3);
    fixture.close().await;
}

#[tokio::test]
async fn host_migration_changing_an_oss_table_fails_startup_with_its_name() {
    for host in [
        HostMigrations::of::<ChangingHost>(),
        HostMigrations::of::<DroppingHost>(),
    ] {
        let fixture = ServerFixture::unmigrated().await;
        let error = Server::builder(fixture.config.clone())
            .migrations(host)
            .build()
            .await
            .unwrap_err();
        assert!(
            matches!(error.downcast_ref::<ServerError>(), Some(ServerError::HostMigrationChangesOssTable { table }) if table == "space_tenant"),
            "{error:#}"
        );
        assert!(error.to_string().contains("space_tenant"));
        assert_rolled_back(&fixture).await;
        fixture.close().await;
    }
}

#[tokio::test]
async fn host_foreign_key_into_an_oss_table_fails_startup_with_its_name() {
    let fixture = ServerFixture::unmigrated().await;
    let error = Server::builder(fixture.config.clone())
        .migrations(HostMigrations::of::<ReferencingHost>())
        .build()
        .await
        .unwrap_err();
    assert!(
        matches!(error.downcast_ref::<ServerError>(), Some(ServerError::HostForeignKeyIntoOssTable { table, oss_table }) if table == "ref_child" && oss_table == "space_tenant")
    );
    assert_rolled_back(&fixture).await;
    fixture.close().await;
}

async fn assert_rolled_back(fixture: &ServerFixture) {
    let options = DatabaseOptions::from_url(fixture.config.database_url.clone().unwrap()).unwrap();
    let database = options.connect_for_migrations().await.unwrap();
    assert!(tables(&database).await.is_empty());
    database.close().await.unwrap();
}

struct ChangingHost;
struct DroppingHost;
struct ReferencingHost;

macro_rules! host_migrator {
    ($host:ty, $migration:ty) => {
        #[async_trait::async_trait]
        impl MigratorTrait for $host {
            fn migration_table_name() -> DynIden {
                Alias::new("ref_migration").into_iden()
            }
            fn migrations() -> Vec<Box<dyn MigrationTrait>> {
                vec![Box::new(<$migration>::default())]
            }
        }
    };
}

host_migrator!(ChangingHost, AddColumn);
host_migrator!(DroppingHost, DropTable);
host_migrator!(ReferencingHost, ForeignKey);

#[derive(Default)]
struct AddColumn;
impl MigrationName for AddColumn {
    fn name(&self) -> &str {
        "ref_addcolumn"
    }
}
#[derive(Default)]
struct DropTable;
impl MigrationName for DropTable {
    fn name(&self) -> &str {
        "ref_droptable"
    }
}
#[derive(Default)]
struct ForeignKey;
impl MigrationName for ForeignKey {
    fn name(&self) -> &str {
        "ref_foreignkey"
    }
}

#[async_trait::async_trait]
impl MigrationTrait for AddColumn {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager
            .alter_table(
                Table::alter()
                    .table(Alias::new("space_tenant"))
                    .add_column(ColumnDef::new(Alias::new("ref_value")).text())
                    .to_owned(),
            )
            .await
    }
}

#[async_trait::async_trait]
impl MigrationTrait for DropTable {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager
            .drop_table(
                Table::drop()
                    .table(Alias::new("space_tenant"))
                    .cascade()
                    .to_owned(),
            )
            .await
    }
}

#[async_trait::async_trait]
impl MigrationTrait for ForeignKey {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager
            .create_table(
                Table::create()
                    .table(Alias::new("ref_child"))
                    .col(ColumnDef::new(Alias::new("tenant_id")).uuid())
                    .foreign_key(
                        ForeignKeyBuilder::create()
                            .name("ref_child_tenant_fkey")
                            .from(Alias::new("ref_child"), Alias::new("tenant_id"))
                            .to(Alias::new("space_tenant"), Alias::new("id")),
                    )
                    .to_owned(),
            )
            .await
    }
}
