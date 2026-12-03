use std::collections::BTreeSet;

use anyhow::Result;
use lorebay_database::MigrationSet;
use sea_orm::sea_query::{Alias, IntoIden, Order, Query};
use sea_orm::{ConnectionTrait, DatabaseTransaction, DynIden};
use sea_orm_migration::{MigrationTrait, MigratorTrait, SchemaManager, async_trait};
use thiserror::Error;

/// Reasons startup refuses a schema before applying any migration.
#[derive(Clone, Debug, Eq, Error, PartialEq)]
pub enum MigrationRefusal {
    #[error("Database was written by an earlier release.")]
    EarlierSchema,
    #[error(
        "Database holds migration {version}, which this build doesn't have; it was written by a newer build."
    )]
    NewerBuild { version: String },
}

/// The ordered OSS set, returning typed schema refusals for Hosts to present.
#[derive(Clone, Copy, Debug, Default)]
pub struct OssMigrator;

#[async_trait::async_trait]
impl MigrationSet for OssMigrator {
    fn history_table(&self) -> DynIden {
        OssMigrationSet::migration_table_name()
    }

    async fn apply(&self, database: &DatabaseTransaction) -> Result<()> {
        reject_unknown_versions(database).await?;
        reject_earlier_schema(database).await?;
        OssMigrationSet::up(database, None).await?;
        Ok(())
    }
}

struct OssMigrationSet;

#[async_trait::async_trait]
impl MigratorTrait for OssMigrationSet {
    fn migration_table_name() -> DynIden {
        Alias::new("lorebay_migration").into_iden()
    }

    fn migrations() -> Vec<Box<dyn MigrationTrait>> {
        let mut migrations: Vec<_> = [
            lorebay_core::migrations(),
            lorebay_storage::migrations(),
            lorebay_http::migrations(),
            lorebay_jobs::migrations(),
            lorebay_live::migrations(),
            lorebay_notifications::migrations(),
            lorebay_audit::migrations(),
            lorebay_auth::migrations(),
            crate::migrations(),
        ]
        .into_iter()
        .flatten()
        .collect();
        // A crate's files aren't adjacent in the order, so the file names set it.
        migrations.sort_by(|left, right| left.name().cmp(right.name()));
        migrations
    }
}

async fn reject_unknown_versions(database: &DatabaseTransaction) -> Result<()> {
    if !SchemaManager::new(database)
        .has_table("lorebay_migration")
        .await?
    {
        return Ok(());
    }
    let known: BTreeSet<_> = OssMigrationSet::migrations()
        .into_iter()
        .map(|migration| migration.name().to_owned())
        .collect();
    let rows = database
        .query_all(
            Query::select()
                .column(Alias::new("version"))
                .from(OssMigrationSet::migration_table_name())
                .order_by(Alias::new("version"), Order::Asc),
        )
        .await?;
    for row in rows {
        let version: String = row.try_get_by_index(0)?;
        if !known.contains(&version) {
            return Err(MigrationRefusal::NewerBuild { version }.into());
        }
    }
    Ok(())
}

async fn reject_earlier_schema(database: &DatabaseTransaction) -> Result<()> {
    let manager = SchemaManager::new(database);
    if manager.has_table("space_migration").await?
        || manager.has_table("seaql_migrations").await?
        || manager.has_table("space_artifact").await?
        || (manager.has_table("lorebay_migration").await?
            && !manager.has_table("space_tenant").await?)
    {
        return Err(MigrationRefusal::EarlierSchema.into());
    }
    Ok(())
}
