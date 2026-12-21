use sea_orm_migration::MigrationTrait;

mod m20261201_10_create_storage;

pub fn migrations() -> Vec<Box<dyn MigrationTrait>> {
    vec![Box::new(m20261201_10_create_storage::Migration)]
}
