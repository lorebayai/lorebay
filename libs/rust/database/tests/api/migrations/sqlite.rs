use anyhow::Result;
use lorebay_testkit::database::sqlite;
use sea_orm::sea_query::{Expr, ExprTrait, Index};
use sea_orm::{DatabaseConnection, Statement};

use super::*;

#[tokio::test]
async fn migrate_refuses_replaced_sqlite_columns_and_rolls_back_both_histories() -> Result<()> {
    for host in [
        HostMigrations::of::<MiddleHost>(),
        HostMigrations::of::<LastHost>(),
    ] {
        let file = sqlite()?;
        let database = open(&file.path().display().to_string()).await?;
        migrate(
            &database,
            ProtectedSchema,
            HostMigrations::of::<AllowedHost>(),
        )
        .await?;
        let before = records(&database).await?;
        assert_eq!(before, vec![(1, "original content".to_owned())]);
        let history = histories(&database).await?;
        assert_eq!(history.0.len(), 1);
        assert_eq!(history.1.len(), 1);
        assert_no_guards(&database).await?;
        let error = migrate(&database, PendingSchema, host).await.unwrap_err();
        assert!(
            matches!(error, MigrateError::ChangesOssTable { table } if table == "oss_record"),
            "column-reference failures have the protected-table refusal type"
        );
        assert_eq!(records(&database).await?, before);
        assert_eq!(tail(&database).await?, "original tail");
        assert_eq!(host_value(&database).await?, "host content");
        assert_eq!(histories(&database).await?, history);
        assert_no_guards(&database).await?;
        database.close().await?;
    }
    Ok(())
}

#[tokio::test]
async fn migrate_keeps_unrelated_sqlite_errors_and_rolls_back_host_work() -> Result<()> {
    for (host, expected) in [
        (
            HostMigrations::of::<CollisionFailureHost>(),
            "error in trigger lorebay_protect_oss_record after drop column: no such column: old.content",
        ),
        (
            HostMigrations::of::<InstalledCollisionHost>(),
            "after drop column: no such column: old.content",
        ),
        (
            HostMigrations::of::<StatementFailureHost>(),
            "no such table: missing_table",
        ),
        (
            HostMigrations::of::<TriggerFailureHost>(),
            "error in trigger host_guard after drop column",
        ),
        (
            HostMigrations::of::<CustomFailureHost>(),
            "after drop column: no such column: old.tail",
        ),
    ] {
        let file = sqlite()?;
        let database = open(&file.path().display().to_string()).await?;
        migrate(
            &database,
            ProtectedSchema,
            HostMigrations::of::<AllowedHost>(),
        )
        .await?;
        let before = records(&database).await?;
        let history = histories(&database).await?;
        let error = migrate(&database, PendingSchema, host).await.unwrap_err();
        let MigrateError::Failed(error) = error else {
            panic!("unrelated Host errors must not become protected-table refusals");
        };
        assert!(error.to_string().contains(expected), "{error:#}");
        assert_eq!(records(&database).await?, before);
        assert_eq!(host_value(&database).await?, "host content");
        assert_eq!(histories(&database).await?, history);
        assert_no_guards(&database).await?;
        database.close().await?;
    }
    Ok(())
}

#[tokio::test]
async fn migrate_allows_host_ddl_and_dml_and_removes_sqlite_guards() -> Result<()> {
    let file = sqlite()?;
    let database = open(&file.path().display().to_string()).await?;
    migrate(
        &database,
        ProtectedSchema,
        HostMigrations::of::<AllowedHost>(),
    )
    .await?;
    assert_eq!(
        records(&database).await?,
        vec![(1, "original content".into())]
    );
    assert_eq!(tail(&database).await?, "original tail");
    assert_eq!(host_value(&database).await?, "host content");
    let objects = database
        .query_all(
            Query::select()
                .column(Alias::new("name"))
                .from(Alias::new("sqlite_schema"))
                .and_where(Expr::col(Alias::new("name")).is_in([
                    "ref_data",
                    "ref_index",
                    "ref_view",
                    "ref_insert",
                ])),
        )
        .await?;
    let mut objects = objects
        .into_iter()
        .map(|row| row.try_get_by_index::<String>(0))
        .collect::<Result<Vec<_>, _>>()?;
    objects.sort();
    assert_eq!(objects, ["ref_data", "ref_index", "ref_insert", "ref_view"]);
    assert_no_guards(&database).await?;
    database
        .execute(
            &Table::alter()
                .table(Alias::new("oss_record"))
                .drop_column(Alias::new("tail"))
                .to_owned(),
        )
        .await?;
    database.close().await?;
    Ok(())
}

macro_rules! host {
    ($name:ident, $($migration:expr),+) => {
        struct $name;
        #[async_trait::async_trait]
        impl MigratorTrait for $name {
            fn migration_table_name() -> DynIden {
                Alias::new("ref_migration").into_iden()
            }
            fn migrations() -> Vec<Box<dyn MigrationTrait>> {
                vec![$(Box::new($migration)),+]
            }
        }
    };
}

host!(AllowedHost, AllowedChanges);
host!(MiddleHost, AllowedChanges, ReplaceColumn("content"));
host!(LastHost, AllowedChanges, ReplaceColumn("tail"));
host!(
    StatementFailureHost,
    AllowedChanges,
    OtherFailure::Statement
);
host!(TriggerFailureHost, AllowedChanges, OtherFailure::Trigger);
host!(CustomFailureHost, AllowedChanges, OtherFailure::Custom);
host!(
    CollisionFailureHost,
    AllowedChanges,
    OtherFailure::Collision
);
host!(
    InstalledCollisionHost,
    AllowedChanges,
    OtherFailure::InstalledCollision
);

struct PendingSchema;
struct PendingOssMigrations;
struct AdvanceOss;

#[async_trait::async_trait]
impl MigrationSet for PendingSchema {
    fn history_table(&self) -> DynIden {
        OssSchema::migration_table_name()
    }

    fn protected_tables(&self) -> &'static [&'static str] {
        &["oss_record"]
    }

    async fn apply(&self, transaction: &DatabaseTransaction) -> Result<()> {
        PendingOssMigrations::up(transaction, None).await?;
        Ok(())
    }
}

#[async_trait::async_trait]
impl MigratorTrait for PendingOssMigrations {
    fn migration_table_name() -> DynIden {
        OssSchema::migration_table_name()
    }

    fn migrations() -> Vec<Box<dyn MigrationTrait>> {
        vec![Box::new(CreateRecord), Box::new(AdvanceOss)]
    }
}

impl MigrationName for AdvanceOss {
    fn name(&self) -> &str {
        "advance_oss"
    }
}

#[async_trait::async_trait]
impl MigrationTrait for AdvanceOss {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager
            .get_connection()
            .execute(
                Query::update()
                    .table(Alias::new("oss_record"))
                    .value(Alias::new("tail"), "pending OSS migration"),
            )
            .await?;
        Ok(())
    }
}

struct AllowedChanges;
struct ReplaceColumn(&'static str);
enum OtherFailure {
    Collision,
    Custom,
    InstalledCollision,
    Statement,
    Trigger,
}

impl MigrationName for AllowedChanges {
    fn name(&self) -> &str {
        "allowed_changes"
    }
}
impl MigrationName for ReplaceColumn {
    fn name(&self) -> &str {
        "replace_column"
    }
}
impl MigrationName for OtherFailure {
    fn name(&self) -> &str {
        "other_failure"
    }
}

#[async_trait::async_trait]
impl MigrationTrait for AllowedChanges {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        allowed_objects(manager).await?;
        allowed_writes(manager.get_connection()).await
    }
}

async fn allowed_objects(manager: &SchemaManager<'_>) -> Result<(), DbErr> {
    manager
        .create_table(
            Table::create()
                .table(Alias::new("ref_data"))
                .col(ColumnDef::new(Alias::new("id")).integer().primary_key())
                .col(ColumnDef::new(Alias::new("content")).text())
                .to_owned(),
        )
        .await?;
    manager
        .alter_table(
            Table::alter()
                .table(Alias::new("ref_data"))
                .add_column(ColumnDef::new(Alias::new("extra")).text())
                .to_owned(),
        )
        .await?;
    manager
        .create_index(
            Index::create()
                .name("ref_index")
                .table(Alias::new("oss_record"))
                .col(Alias::new("id"))
                .to_owned(),
        )
        .await?;
    let database = manager.get_connection();
    execute(
        database,
        "CREATE VIEW ref_view AS SELECT id FROM oss_record",
    )
    .await?;
    execute(database, "CREATE TRIGGER ref_insert AFTER INSERT ON ref_data BEGIN UPDATE ref_data SET extra = 'recorded' WHERE id = new.id; END").await?;
    Ok(())
}

async fn allowed_writes(database: &impl ConnectionTrait) -> Result<(), DbErr> {
    database
        .execute(
            Query::insert()
                .into_table(Alias::new("ref_data"))
                .columns([Alias::new("id"), Alias::new("content")])
                .values_panic([1.into(), "host content".into()]),
        )
        .await?;
    database
        .execute(
            Query::insert()
                .into_table(Alias::new("oss_record"))
                .columns([Alias::new("id"), Alias::new("content"), Alias::new("tail")])
                .values_panic([1.into(), "original content".into(), "original tail".into()])
                .values_panic([2.into(), "temporary".into(), "temporary".into()]),
        )
        .await?;
    database
        .execute(
            Query::update()
                .table(Alias::new("oss_record"))
                .value(Alias::new("content"), "updated")
                .and_where(Expr::col(Alias::new("id")).eq(2)),
        )
        .await?;
    database
        .execute(
            Query::delete()
                .from_table(Alias::new("oss_record"))
                .and_where(Expr::col(Alias::new("id")).eq(2)),
        )
        .await?;
    Ok(())
}

#[async_trait::async_trait]
impl MigrationTrait for ReplaceColumn {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        change_host_value(manager.get_connection()).await?;
        manager
            .alter_table(
                Table::alter()
                    .table(Alias::new("oss_record"))
                    .drop_column(Alias::new(self.0))
                    .to_owned(),
            )
            .await?;
        manager
            .alter_table(
                Table::alter()
                    .table(Alias::new("oss_record"))
                    .add_column(ColumnDef::new(Alias::new(self.0)).text())
                    .to_owned(),
            )
            .await
    }
}

#[async_trait::async_trait]
impl MigrationTrait for OtherFailure {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        let database = manager.get_connection();
        change_host_value(database).await?;
        match self {
            Self::Collision => host_trigger_failure(database, "lorebay_protect_oss_record").await,
            Self::InstalledCollision => {
                let guard = installed_guard(database).await?;
                host_trigger_failure(database, &guard).await
            }
            Self::Custom => {
                let guard = installed_guard(database).await?;
                Err(DbErr::Custom(format!(
                    "error in trigger {guard} after drop column: no such column: old.tail"
                )))
            }
            Self::Statement => execute(database, "INSERT INTO missing_table VALUES(1)").await,
            Self::Trigger => {
                execute(database, "CREATE TEMP TRIGGER host_guard BEFORE DELETE ON main.ref_data BEGIN SELECT old.content; END").await?;
                manager
                    .alter_table(
                        Table::alter()
                            .table(Alias::new("ref_data"))
                            .drop_column(Alias::new("content"))
                            .to_owned(),
                    )
                    .await
            }
        }
    }
}

async fn installed_guard(database: &impl ConnectionTrait) -> Result<String, DbErr> {
    database
        .query_one(
            Query::select()
                .column(Alias::new("name"))
                .from(Alias::new("sqlite_temp_schema"))
                .and_where(Expr::col(Alias::new("type")).eq("trigger"))
                .and_where(Expr::col(Alias::new("tbl_name")).eq("oss_record")),
        )
        .await?
        .ok_or_else(|| DbErr::RecordNotFound("installed migration guard".into()))?
        .try_get_by_index(0)
}

async fn host_trigger_failure(database: &impl ConnectionTrait, name: &str) -> Result<(), DbErr> {
    let name = name.replace('"', "\"\"");
    execute(
        database,
        &format!(
            "CREATE TRIGGER main.\"{name}\" BEFORE DELETE ON ref_data BEGIN SELECT old.content; END"
        ),
    )
    .await?;
    database
        .execute(
            &Table::alter()
                .table(Alias::new("ref_data"))
                .drop_column(Alias::new("content"))
                .to_owned(),
        )
        .await?;
    Ok(())
}

async fn open(path: &str) -> Result<DatabaseConnection> {
    Ok(
        DatabaseOptions::from_url(format!("sqlite://{path}").into())?
            .connect_for_migrations()
            .await?,
    )
}

async fn change_host_value(database: &impl ConnectionTrait) -> Result<(), DbErr> {
    database
        .execute(
            Query::update()
                .table(Alias::new("ref_data"))
                .value(Alias::new("content"), "discarded"),
        )
        .await?;
    Ok(())
}

async fn histories(
    database: &impl ConnectionTrait,
) -> Result<(Vec<(String, i64)>, Vec<(String, i64)>), DbErr> {
    let oss = migration_history(database).await?;
    let host = database
        .query_all(
            Query::select()
                .columns([Alias::new("version"), Alias::new("applied_at")])
                .from(Alias::new("ref_migration"))
                .order_by(Alias::new("version"), Order::Asc),
        )
        .await?
        .into_iter()
        .map(|row| Ok((row.try_get_by_index(0)?, row.try_get_by_index(1)?)))
        .collect::<Result<Vec<_>, DbErr>>()?;
    Ok((oss, host))
}

async fn tail(database: &impl ConnectionTrait) -> Result<String, DbErr> {
    database
        .query_one(
            Query::select()
                .column(Alias::new("tail"))
                .from(Alias::new("oss_record")),
        )
        .await?
        .ok_or_else(|| DbErr::RecordNotFound("migration fixture row".into()))?
        .try_get_by_index(0)
}

async fn host_value(database: &impl ConnectionTrait) -> Result<String, DbErr> {
    database
        .query_one(
            Query::select()
                .column(Alias::new("content"))
                .from(Alias::new("ref_data")),
        )
        .await?
        .ok_or_else(|| DbErr::RecordNotFound("migration fixture row".into()))?
        .try_get_by_index(0)
}

#[expect(
    clippy::disallowed_methods,
    reason = "SeaQuery cannot express SQLite trigger and view definitions or the deliberately invalid migration statement"
)]
async fn execute(database: &impl ConnectionTrait, sql: &str) -> Result<(), DbErr> {
    database
        .execute_raw(Statement::from_string(DbBackend::Sqlite, sql))
        .await?;
    Ok(())
}

async fn assert_no_guards(database: &impl ConnectionTrait) -> Result<(), DbErr> {
    let guards = database
        .query_all(
            Query::select()
                .column(Alias::new("name"))
                .from(Alias::new("sqlite_temp_schema"))
                .and_where(Expr::col(Alias::new("type")).eq("trigger"))
                .and_where(Expr::col(Alias::new("name")).like("lorebay_protect_%")),
        )
        .await?;
    assert!(
        guards.is_empty(),
        "migration guards must not remain on the connection"
    );
    Ok(())
}
