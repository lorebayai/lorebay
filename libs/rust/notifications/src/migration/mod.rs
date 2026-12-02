use sea_orm_migration::MigrationTrait;

mod m20261201_14_create_notifications;

pub fn migrations() -> Vec<Box<dyn MigrationTrait>> {
    vec![Box::new(m20261201_14_create_notifications::Migration)]
}
