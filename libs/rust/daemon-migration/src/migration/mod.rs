use lorebay_core_migration::Migrator as LibraryMigrator;
use sea_orm_migration::prelude::*;
use sea_orm_migration::sea_orm::DatabaseTransaction;

mod m20261125_000001_create_product_tables;

pub struct Migrator;

impl Migrator {
    /// Applies the library then product schema without committing the startup transaction.
    pub async fn up_in_transaction(transaction: &DatabaseTransaction) -> Result<(), DbErr> {
        LibraryMigrator::up_in_transaction(transaction).await?;
        <Self as MigratorTrait>::up(transaction, None).await
    }
}

#[async_trait::async_trait]
impl MigratorTrait for Migrator {
    fn migrations() -> Vec<Box<dyn MigrationTrait>> {
        vec![Box::new(m20261125_000001_create_product_tables::Migration)]
    }
}
