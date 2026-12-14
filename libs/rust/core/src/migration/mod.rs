use sea_orm_migration::prelude::*;

mod identifiers;
mod m20261201_01_create_tenancy;
mod m20261201_04_create_spaces;
mod m20261201_05_create_tasks;
mod m20261201_06_create_knowledge;
mod m20261201_07_create_requests;
mod m20261201_08_create_files;
mod m20261201_09_create_events;
mod m20261212_10_agent_departures;
mod m20261214_01_member_admitted_at;
mod m20261214_11_person_name_folded;

pub fn migrations() -> Vec<Box<dyn MigrationTrait>> {
    vec![
        Box::new(m20261201_01_create_tenancy::Migration),
        Box::new(m20261201_04_create_spaces::Migration),
        Box::new(m20261201_05_create_tasks::Migration),
        Box::new(m20261201_06_create_knowledge::Migration),
        Box::new(m20261201_07_create_requests::Migration),
        Box::new(m20261201_08_create_files::Migration),
        Box::new(m20261201_09_create_events::Migration),
        Box::new(m20261212_10_agent_departures::Migration),
        Box::new(m20261214_01_member_admitted_at::Migration),
        Box::new(m20261214_11_person_name_folded::Migration),
    ]
}

fn index<T: IntoIden>(
    name: &str,
    table: T,
    columns: impl IntoIterator<Item = T>,
) -> IndexCreateStatement {
    let mut index = Index::create();
    index.name(name).table(table.into_iden());
    for column in columns {
        index.col(column.into_iden());
    }
    index
}
