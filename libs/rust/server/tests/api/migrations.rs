use std::collections::BTreeSet;
use std::env;
use std::time::Duration;

use chrono::Utc;
use lorebay_auth::Config as IdentityConfig;
use lorebay_database::{DatabaseOptions, HostMigrations, MIGRATION_LOCK, MigrateError, migrate};
use lorebay_server::{
    MigrationRefusal, OSS_TABLES, OrgConfig, OssMigrator, Server, ServerConfig, ServerError,
};
use lorebay_testkit::database::{PostgresDatabase, SqliteFile, postgres, sqlite};
use lorebay_types::Secret;
use sea_orm::sea_query::ForeignKey as ForeignKeyBuilder;
use sea_orm::sea_query::{Alias, ColumnDef, Expr, ExprTrait, Func, IntoIden, Query, Table};
use sea_orm::{
    ConnectOptions, ConnectionTrait, Database, DatabaseConnection, DbBackend, DbErr, DynIden,
    Statement, TransactionTrait,
};
use sea_orm_migration::{MigrationName, MigrationTrait, MigratorTrait, SchemaManager, async_trait};
use tempfile::TempDir;
use tokio::time::{sleep, timeout};
use uuid::Uuid;

use crate::STARTUP_TIMEOUT;
use crate::helpers::{
    Fixture as ServerFixture, TEST_HASH_KEY, users_file_builder, write_users_file,
};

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
            "erasure_journal_mark" | "export_revocation_position"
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
async fn builder_applies_host_migrations_before_serving() {
    for backend in selected_backends() {
        let fixture = Fixture::open(backend).await;
        let directory = TempDir::new().unwrap();
        let config = ServerConfig::builder()
            .identity(
                IdentityConfig::builder()
                    .hash_key(Some(Secret::from(TEST_HASH_KEY.to_owned())))
                    .build(),
            )
            .data_directory(directory.path())
            .database_url(Some(Secret::from(fixture.url.clone())))
            .org(
                OrgConfig::builder()
                    .name(Some("Team".to_owned()))
                    .slug(Some("team".to_owned()))
                    .build(),
            )
            .build();
        let router = Server::builder(config)
            .migrations(HostMigrations::of::<Host>())
            .build()
            .await
            .unwrap();
        assert!(
            SchemaManager::new(&fixture.database)
                .has_table("ref_run")
                .await
                .unwrap()
        );
        drop(router);
        fixture.close().await;
    }
}

#[tokio::test]
async fn migration_refusal_preserves_schema_and_typed_reason() {
    for backend in selected_backends() {
        for (history, version, expected) in [
            ("space_migration", "old", MigrationRefusal::EarlierSchema),
            (
                "lorebay_migration",
                "m20990101_99_unknown",
                MigrationRefusal::NewerBuild {
                    version: "m20990101_99_unknown".into(),
                },
            ),
        ] {
            let fixture = Fixture::open(backend).await;
            fixture
                .database
                .execute(
                    Table::create()
                        .table(Alias::new(history))
                        .col(ColumnDef::new(Alias::new("version")).text())
                        .col(ColumnDef::new(Alias::new("applied_at")).big_integer()),
                )
                .await
                .unwrap();
            fixture
                .database
                .execute(
                    Query::insert()
                        .into_table(Alias::new(history))
                        .columns([Alias::new("version"), Alias::new("applied_at")])
                        .values_panic([version.into(), 0_i64.into()]),
                )
                .await
                .unwrap();
            let before = tables(&fixture.database).await;
            let error = migrate(&fixture.database, OssMigrator, HostMigrations::default())
                .await
                .unwrap_err();
            assert_eq!(
                match &error {
                    MigrateError::Failed(error) => error.downcast_ref::<MigrationRefusal>(),
                    _ => None,
                },
                Some(&expected)
            );
            assert_eq!(tables(&fixture.database).await, before);
            assert_eq!(
                versions(&fixture.database, history).await,
                BTreeSet::from([version.into()])
            );
            fixture.close().await;
        }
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

#[tokio::test]
async fn appearance_migration_upgrades_earlier_database_without_data_loss() {
    let fixture = ServerFixture::unmigrated().await;
    let options = DatabaseOptions::from_url(fixture.config.database_url.clone().unwrap()).unwrap();
    let database = options.connect_for_migrations().await.unwrap();
    migrate(&database, OssMigrator, HostMigrations::default())
        .await
        .unwrap();
    let tenant_id = Uuid::now_v7();
    let account_id = Uuid::now_v7();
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
    database
        .execute(
            Query::insert()
                .into_table(Alias::new("account"))
                .columns(
                    [
                        "id",
                        "namespace_tenant_id",
                        "name",
                        "time_zone",
                        "signed_in_before",
                        "display_revision",
                        "created_at",
                        "updated_at",
                    ]
                    .map(Alias::new),
                )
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
async fn oss_migrations_accept_previous_release_person_writes() {
    let fixture = ServerFixture::unmigrated().await;
    let options = DatabaseOptions::from_url(fixture.config.database_url.clone().unwrap()).unwrap();
    let database = options.connect_for_migrations().await.unwrap();
    migrate(&database, OssMigrator, HostMigrations::default())
        .await
        .unwrap();
    let mut actual = tables(&database).await;
    actual.remove("lorebay_migration");
    actual.remove("sqlite_sequence");
    let expected: BTreeSet<String> = OSS_TABLES.iter().copied().map(str::to_owned).collect();
    assert_eq!(actual, expected);
    for table in ["preview_grant", "render_job"] {
        assert_space_index(&database, table).await;
    }
    let tenant_id = Uuid::now_v7();
    let now = Utc::now().fixed_offset();
    database
        .execute(
            Query::insert()
                .into_table(Alias::new("space_tenant"))
                .columns(["id", "name", "slug", "created_at"].map(Alias::new))
                .values_panic([tenant_id.into(), "Team".into(), "team".into(), now.into()]),
        )
        .await
        .unwrap();
    let cols = [
        "id",
        "tenant_id",
        "username",
        "name",
        "context_owner",
        "created_at",
    ];
    assert!(
        database
            .execute(
                Query::insert()
                    .into_table(Alias::new("space_person"))
                    .columns(cols.map(Alias::new))
                    .values_panic([
                        Uuid::now_v7().into(),
                        tenant_id.into(),
                        "alice".into(),
                        "Alice".into(),
                        Uuid::now_v7().into(),
                        now.into(),
                    ]),
            )
            .await
            .is_ok(),
        "previous-release writers omit name_folded"
    );
    database.close().await.unwrap();
    fixture.close().await;
}

async fn assert_space_index(database: &DatabaseConnection, table: &str) {
    let (catalog, table_col, def_col) = match database.get_database_backend() {
        DbBackend::Postgres => ("pg_indexes", "tablename", "indexdef"),
        _ => ("sqlite_master", "tbl_name", "sql"),
    };
    let rows = database
        .query_all(
            Query::select()
                .column(Alias::new(def_col))
                .from(Alias::new(catalog))
                .and_where(Expr::col(Alias::new(table_col)).eq(table)),
        )
        .await
        .unwrap();
    assert!(
        rows.iter().any(|row| {
            row.try_get_by_index::<Option<String>>(0)
                .unwrap()
                .is_some_and(|sql| {
                    let sql = sql.replace(['"', ' '], "").to_ascii_lowercase();
                    sql.contains("(space_id)") || sql.contains("(space_id,")
                })
        }),
        "{table} needs an index leading on space_id"
    );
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
    for table in ["ref_child", "space_tenant"] {
        assert!(error.to_string().contains(table));
    }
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

#[tokio::test]
async fn host_table_replacement_refuses_startup_and_preserves_rows_and_history() {
    let mut fixture = ServerFixture::unmigrated().await;
    fixture.config.users_file = Some(write_users_file(
        fixture.directory.path(),
        "users.json",
        &["alice"],
    ));
    drop(
        users_file_builder(fixture.config.clone())
            .build()
            .await
            .unwrap(),
    );
    let options = DatabaseOptions::from_url(fixture.config.database_url.clone().unwrap()).unwrap();
    let database = options.connect_for_migrations().await.unwrap();
    let before = tenant_names(&database).await;
    assert_eq!(before, vec!["Our organization", "alice"]);
    let history = versions(&database, "lorebay_migration").await;
    database.close().await.unwrap();
    let mut config = fixture.config.clone();
    config.users_file = None;
    let error = Server::builder(config)
        .migrations(HostMigrations::of::<ReplacingHost>())
        .build()
        .await
        .unwrap_err();
    assert!(
        matches!(error.downcast_ref::<ServerError>(), Some(ServerError::HostMigrationChangesOssTable { table }) if table == "space_tenant"),
        "{error:#}"
    );
    let database = options.connect_for_migrations().await.unwrap();
    assert_eq!(tenant_names(&database).await, before);
    assert_eq!(versions(&database, "lorebay_migration").await, history);
    assert!(!tables(&database).await.contains("ref_migration"));
    database.close().await.unwrap();
    fixture.close().await;
}

async fn tenant_names(database: &DatabaseConnection) -> Vec<String> {
    let mut names: Vec<String> = database
        .query_all(
            Query::select()
                .column(Alias::new("name"))
                .from(Alias::new("space_tenant")),
        )
        .await
        .unwrap()
        .into_iter()
        .map(|row| row.try_get_by_index(0).unwrap())
        .collect();
    names.sort();
    names
}

#[tokio::test]
async fn host_cross_schema_foreign_key_refuses_startup_and_rolls_back() {
    if env::var("LOREBAY_TEST_DATABASE").is_ok_and(|backend| backend != "postgres") {
        return;
    }
    let fixture = Fixture::open(DbBackend::Postgres).await;
    let directory = TempDir::new().unwrap();
    let config = ServerConfig::builder()
        .identity(
            IdentityConfig::builder()
                .hash_key(Some(Secret::from(TEST_HASH_KEY.to_owned())))
                .build(),
        )
        .data_directory(directory.path())
        .database_url(Some(Secret::from(fixture.url.clone())))
        .build();
    let error = Server::builder(config)
        .migrations(HostMigrations::of::<CrossSchemaHost>())
        .build()
        .await
        .unwrap_err();
    assert!(
        matches!(error.downcast_ref::<ServerError>(), Some(ServerError::HostForeignKeyIntoOssTable { table, oss_table }) if table == "ref.space_tenant" && oss_table == "space_tenant"),
        "{error:#}"
    );
    assert!(tables(&fixture.database).await.is_empty());
    let schemas = fixture
        .database
        .query_all(
            Query::select()
                .column(Alias::new("schema_name"))
                .from((Alias::new("information_schema"), Alias::new("schemata")))
                .and_where(Expr::col(Alias::new("schema_name")).eq("ref")),
        )
        .await
        .unwrap();
    assert!(schemas.is_empty());
    fixture.close().await;
}

#[tokio::test]
async fn host_generated_sqlite_column_refuses_startup_and_rolls_back() {
    let fixture = Fixture::open(DbBackend::Sqlite).await;
    let directory = TempDir::new().unwrap();
    let config = ServerConfig::builder()
        .identity(
            IdentityConfig::builder()
                .hash_key(Some(Secret::from(TEST_HASH_KEY.to_owned())))
                .build(),
        )
        .data_directory(directory.path())
        .database_url(Some(Secret::from(fixture.url.clone())))
        .build();
    let error = Server::builder(config)
        .migrations(HostMigrations::of::<GeneratedColumnHost>())
        .build()
        .await
        .unwrap_err();
    assert!(
        matches!(error.downcast_ref::<ServerError>(), Some(ServerError::HostMigrationChangesOssTable { table }) if table == "space_tenant"),
        "{error:#}"
    );
    assert!(tables(&fixture.database).await.is_empty());
    fixture.close().await;
}

struct ReplacingHost;
struct CrossSchemaHost;
struct GeneratedColumnHost;
host_migrator!(ReplacingHost, ReplaceTable);
host_migrator!(CrossSchemaHost, CrossSchemaForeignKey);
host_migrator!(GeneratedColumnHost, AddGeneratedColumn);

#[derive(Default)]
struct ReplaceTable;
impl MigrationName for ReplaceTable {
    fn name(&self) -> &str {
        "ref_replacetable"
    }
}
#[derive(Default)]
struct CrossSchemaForeignKey;
impl MigrationName for CrossSchemaForeignKey {
    fn name(&self) -> &str {
        "ref_crossschema"
    }
}
#[derive(Default)]
struct AddGeneratedColumn;
impl MigrationName for AddGeneratedColumn {
    fn name(&self) -> &str {
        "ref_generatedcolumn"
    }
}

#[async_trait::async_trait]
impl MigrationTrait for ReplaceTable {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        let database = manager.get_connection();
        if database.get_database_backend() == DbBackend::Postgres {
            for sql in [
                "CREATE TABLE ref_shadow (LIKE space_tenant INCLUDING ALL)",
                "DROP TABLE space_tenant CASCADE",
                "ALTER TABLE ref_shadow RENAME TO space_tenant",
            ] {
                hostile_ddl(database, sql).await?;
            }
        } else {
            let row = database
                .query_one(
                    Query::select()
                        .column(Alias::new("sql"))
                        .from(Alias::new("sqlite_master"))
                        .and_where(Expr::col(Alias::new("name")).eq("space_tenant")),
                )
                .await?
                .unwrap();
            let original: String = row.try_get_by_index(0)?;
            hostile_ddl(database, "PRAGMA defer_foreign_keys = ON").await?;
            hostile_ddl(database, "DROP TABLE space_tenant").await?;
            hostile_ddl(database, &original).await?;
        }
        Ok(())
    }
}

#[async_trait::async_trait]
impl MigrationTrait for CrossSchemaForeignKey {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        let database = manager.get_connection();
        hostile_ddl(database, "CREATE SCHEMA ref").await?;
        hostile_ddl(
            database,
            "CREATE TABLE ref.space_tenant (tenant_id uuid REFERENCES public.space_tenant(id))",
        )
        .await
    }
}

#[async_trait::async_trait]
impl MigrationTrait for AddGeneratedColumn {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        hostile_ddl(
            manager.get_connection(),
            "ALTER TABLE space_tenant ADD COLUMN ref_alias TEXT GENERATED ALWAYS AS (name) VIRTUAL",
        )
        .await
    }
}

#[expect(
    clippy::disallowed_methods,
    reason = "SeaQuery cannot express LIKE INCLUDING ALL, SQLite generated column DDL or deferred foreign-key pragmas"
)]
async fn hostile_ddl(database: &impl ConnectionTrait, sql: &str) -> Result<(), DbErr> {
    database
        .execute_raw(Statement::from_string(
            database.get_database_backend(),
            sql.to_owned(),
        ))
        .await?;
    Ok(())
}
