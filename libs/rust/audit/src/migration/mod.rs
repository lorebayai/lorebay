use sea_orm_migration::MigrationTrait;

mod m20261201_15_create_audit;

pub fn migrations() -> Vec<Box<dyn MigrationTrait>> {
    vec![Box::new(m20261201_15_create_audit::Migration)]
}
