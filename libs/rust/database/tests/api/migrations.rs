#[cfg(feature = "postgres")]
use crate::helpers::{Backend, backend};
use anyhow::Result;
use lorebay_database::{DatabaseOptions, HostMigrations, MigrateError, MigrationSet, migrate};
#[cfg(feature = "postgres")]
use lorebay_testkit::database::postgres;
#[cfg(feature = "postgres")]
use sea_orm::Statement;
use sea_orm::sea_query::{Alias, ColumnDef, IntoIden, Order, Query, Table};
use sea_orm::{ConnectionTrait, DatabaseTransaction, DbBackend, DbErr, DynIden};
use sea_orm_migration::{MigrationName, MigrationTrait, MigratorTrait, SchemaManager, async_trait};

#[cfg(feature = "postgres")]
#[tokio::test]
async fn migrate_refuses_replaced_postgres_column_and_preserves_data_and_history() -> Result<()> {
    if backend() != Backend::Postgres {
        return Ok(());
    }
    let fixture = postgres().await?;
    let options = DatabaseOptions::from_url(fixture.url().into())?;
    let database = options.connect_for_migrations().await?;
    migrate(&database, ProtectedSchema, HostMigrations::default()).await?;
    database
        .execute(
            Query::insert()
                .into_table(Alias::new("oss_record"))
                .columns([Alias::new("id"), Alias::new("content")])
                .values_panic([1.into(), "original content".into()]),
        )
        .await?;
    let before = records(&database).await?;
    assert_eq!(before, vec![(1, "original content".to_owned())]);
    let history = migration_history(&database).await?;
    assert_eq!(history.len(), 1);
    let error = migrate(
        &database,
        ProtectedSchema,
        HostMigrations::of::<HostSchema>(),
    )
    .await
    .expect_err("replacing an OSS column must refuse startup");
    assert!(matches!(error, MigrateError::ChangesOssTable { table } if table == "oss_record"));
    assert_eq!(records(&database).await?, before);
    assert_eq!(migration_history(&database).await?, history);
    assert!(
        !SchemaManager::new(&database)
            .has_table("ref_migration")
            .await?
    );
    database.close().await?;
    Ok(())
}

struct ProtectedSchema;
struct OssSchema;
#[cfg(feature = "postgres")]
struct HostSchema;
struct CreateRecord;
#[cfg(feature = "postgres")]
struct ReplaceContent;

#[async_trait::async_trait]
impl MigrationSet for ProtectedSchema {
    fn history_table(&self) -> DynIden {
        OssSchema::migration_table_name()
    }

    fn protected_tables(&self) -> &'static [&'static str] {
        &["oss_record"]
    }

    async fn apply(&self, transaction: &DatabaseTransaction) -> Result<()> {
        OssSchema::up(transaction, None).await?;
        Ok(())
    }
}

#[async_trait::async_trait]
impl MigratorTrait for OssSchema {
    fn migration_table_name() -> DynIden {
        Alias::new("oss_migration").into_iden()
    }

    fn migrations() -> Vec<Box<dyn MigrationTrait>> {
        vec![Box::new(CreateRecord)]
    }
}

#[cfg(feature = "postgres")]
#[async_trait::async_trait]
impl MigratorTrait for HostSchema {
    fn migration_table_name() -> DynIden {
        Alias::new("ref_migration").into_iden()
    }

    fn migrations() -> Vec<Box<dyn MigrationTrait>> {
        vec![Box::new(ReplaceContent)]
    }
}

impl MigrationName for CreateRecord {
    fn name(&self) -> &str {
        "create_record"
    }
}

#[async_trait::async_trait]
impl MigrationTrait for CreateRecord {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        let mut content = ColumnDef::new(Alias::new("content"));
        content.text();
        if manager.get_database_backend() == DbBackend::Postgres {
            content.not_null();
        }
        manager
            .create_table(
                Table::create()
                    .table(Alias::new("oss_record"))
                    .col(ColumnDef::new(Alias::new("id")).integer().primary_key())
                    .col(content)
                    .col(ColumnDef::new(Alias::new("tail")).text())
                    .to_owned(),
            )
            .await
    }
}

#[cfg(feature = "postgres")]
impl MigrationName for ReplaceContent {
    fn name(&self) -> &str {
        "replace_content"
    }
}

#[cfg(feature = "postgres")]
#[async_trait::async_trait]
impl MigrationTrait for ReplaceContent {
    #[expect(
        clippy::disallowed_methods,
        reason = "SeaQuery cannot express dropping a column default after the same-shape replacement"
    )]
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        let database = manager.get_connection();
        for sql in [
            "ALTER TABLE oss_record DROP COLUMN content",
            "ALTER TABLE oss_record ADD COLUMN content text NOT NULL DEFAULT 'reset'",
            "ALTER TABLE oss_record ALTER COLUMN content DROP DEFAULT",
        ] {
            database
                .execute_raw(Statement::from_string(database.get_database_backend(), sql))
                .await?;
        }
        Ok(())
    }
}

async fn records(database: &impl ConnectionTrait) -> Result<Vec<(i32, String)>, DbErr> {
    database
        .query_all(
            Query::select()
                .columns([Alias::new("id"), Alias::new("content")])
                .from(Alias::new("oss_record"))
                .order_by(Alias::new("id"), Order::Asc),
        )
        .await?
        .into_iter()
        .map(|row| Ok((row.try_get_by_index(0)?, row.try_get_by_index(1)?)))
        .collect()
}

async fn migration_history(database: &impl ConnectionTrait) -> Result<Vec<(String, i64)>, DbErr> {
    database
        .query_all(
            Query::select()
                .columns([Alias::new("version"), Alias::new("applied_at")])
                .from(Alias::new("oss_migration"))
                .order_by(Alias::new("version"), Order::Asc),
        )
        .await?
        .into_iter()
        .map(|row| Ok((row.try_get_by_index(0)?, row.try_get_by_index(1)?)))
        .collect()
}

#[cfg(feature = "sqlite")]
mod sqlite;
