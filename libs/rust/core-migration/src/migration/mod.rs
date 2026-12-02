use sea_orm_migration::prelude::*;
use sea_orm_migration::sea_orm::DatabaseTransaction;

mod m20261125_000001_create_space_tables;

pub struct Migrator;

impl Migrator {
    /// Applies pending migrations without committing the caller's startup transaction.
    pub async fn up_in_transaction(transaction: &DatabaseTransaction) -> Result<(), DbErr> {
        <Self as MigratorTrait>::up(transaction, None).await
    }
}

#[async_trait::async_trait]
impl MigratorTrait for Migrator {
    fn migration_table_name() -> DynIden {
        Alias::new("space_migration").into_iden()
    }
    fn migrations() -> Vec<Box<dyn MigrationTrait>> {
        vec![Box::new(m20261125_000001_create_space_tables::Migration)]
    }
}
