use sea_orm_migration::MigrationTrait;

mod m20261201_16_create_sign_up;
mod m20261201_17_create_profile;

pub fn migrations() -> Vec<Box<dyn MigrationTrait>> {
    vec![
        Box::new(m20261201_16_create_sign_up::Migration),
        Box::new(m20261201_17_create_profile::Migration),
    ]
}
