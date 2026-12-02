use sea_orm_migration::MigrationTrait;

mod m20261201_09_create_events;

pub fn migrations() -> Vec<Box<dyn MigrationTrait>> {
    vec![Box::new(m20261201_09_create_events::Migration)]
}
