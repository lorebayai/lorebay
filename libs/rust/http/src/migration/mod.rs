use sea_orm_migration::MigrationTrait;

mod m20261201_11_create_http;

pub fn migrations() -> Vec<Box<dyn MigrationTrait>> {
    vec![Box::new(m20261201_11_create_http::Migration)]
}
