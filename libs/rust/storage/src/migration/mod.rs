use sea_orm_migration::MigrationTrait;

mod m20261201_10_create_storage;
mod m20261229_01_create_restore_state;

pub fn migrations() -> Vec<Box<dyn MigrationTrait>> {
    vec![
        Box::new(m20261201_10_create_storage::Migration),
        Box::new(m20261229_01_create_restore_state::Migration),
    ]
}
