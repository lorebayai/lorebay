use sea_orm::sea_query::Alias;
use sea_orm_migration::prelude::*;

mod m20261208_01_create_users_file_accounts;

pub(crate) struct Migrator;

#[async_trait::async_trait]
impl MigratorTrait for Migrator {
    fn migration_table_name() -> DynIden {
        Alias::new("lorebayd_migration").into_iden()
    }

    fn migrations() -> Vec<Box<dyn MigrationTrait>> {
        vec![Box::new(m20261208_01_create_users_file_accounts::Migration)]
    }
}
