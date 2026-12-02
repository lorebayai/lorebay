use sea_orm_migration::MigrationTrait;

mod m20261201_13_create_live;

pub fn migrations() -> Vec<Box<dyn MigrationTrait>> {
    vec![Box::new(m20261201_13_create_live::Migration)]
}
