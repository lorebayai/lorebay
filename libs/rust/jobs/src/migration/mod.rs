use sea_orm_migration::MigrationTrait;

mod m20261201_12_create_jobs;

pub fn migrations() -> Vec<Box<dyn MigrationTrait>> {
    vec![Box::new(m20261201_12_create_jobs::Migration)]
}
