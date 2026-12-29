use sea_orm_migration::prelude::*;

pub(crate) mod identifiers;
mod m20261201_02_create_accounts;
mod m20261201_04_create_agents;
mod m20261201_16_create_sign_up;
mod m20261201_27_create_appearance;
mod m20261229_02_create_operator_act;

pub fn migrations() -> Vec<Box<dyn MigrationTrait>> {
    vec![
        Box::new(m20261201_02_create_accounts::Migration),
        Box::new(m20261201_04_create_agents::Migration),
        Box::new(m20261201_16_create_sign_up::Migration),
        Box::new(m20261201_27_create_appearance::Migration),
        Box::new(m20261229_02_create_operator_act::Migration),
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

pub(super) fn length(column: impl IntoColumnRef) -> Expr {
    Func::cust(Alias::new("length"))
        .arg(Expr::col(column))
        .into()
}
