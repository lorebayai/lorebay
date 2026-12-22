use sea_orm_migration::MigrationTrait;

mod m20261201_18_create_server;
mod m20261201_22_create_preview_grants;

pub fn migrations() -> Vec<Box<dyn MigrationTrait>> {
    vec![
        Box::new(m20261201_18_create_server::Migration),
        Box::new(m20261201_22_create_preview_grants::Migration),
    ]
}
