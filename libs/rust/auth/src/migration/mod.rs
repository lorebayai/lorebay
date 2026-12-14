use sea_orm_migration::prelude::*;

mod identifiers;
mod m20261201_02_create_accounts;
mod m20261201_03_create_agents;
mod m20261201_16_create_sign_up;
mod m20261213_01_agent_sign_in_index;
mod m20261213_02_agent_sign_in_ended_at_idx;

pub fn migrations() -> Vec<Box<dyn MigrationTrait>> {
    vec![
        Box::new(m20261201_02_create_accounts::Migration),
        Box::new(m20261201_03_create_agents::Migration),
        Box::new(m20261201_16_create_sign_up::Migration),
        Box::new(m20261213_01_agent_sign_in_index::Migration),
        Box::new(m20261213_02_agent_sign_in_ended_at_idx::Migration),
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
