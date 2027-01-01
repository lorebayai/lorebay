use sea_orm_migration::prelude::*;

mod identifiers;
mod m20261201_01_create_tenants;
mod m20261201_03_create_spaces;
mod m20261201_04_create_goals;
mod m20261201_05_create_tasks;
mod m20261201_06_create_knowledge;
mod m20261201_07_create_requests;
mod m20261201_08_create_files;
mod m20261201_09_create_events;
mod m20261201_10_create_comments;
mod m20261201_11_create_exports;
mod m20261201_12_create_pins;
mod m20261201_19_create_catch_up;
mod m20261201_21_create_previews;
mod m20261201_22_create_home;
mod m20261201_23_create_space_layout;
mod m20261201_24_create_search;
mod m20261201_25_create_setup_card;
mod m20261201_26_create_view_choices;

mod m20261201_27_create_org_joins;
mod m20270101_01_index_task_deletion_links;

/// Core's numbered database migrations, applied via `OssMigrator` or `lorebay_database::migrate`.
pub fn migrations() -> Vec<Box<dyn MigrationTrait>> {
    vec![
        Box::new(m20261201_01_create_tenants::Migration),
        Box::new(m20261201_03_create_spaces::Migration),
        Box::new(m20261201_04_create_goals::Migration),
        Box::new(m20261201_05_create_tasks::Migration),
        Box::new(m20261201_06_create_knowledge::Migration),
        Box::new(m20261201_07_create_requests::Migration),
        Box::new(m20261201_08_create_files::Migration),
        Box::new(m20261201_09_create_events::Migration),
        Box::new(m20261201_10_create_comments::Migration),
        Box::new(m20261201_11_create_exports::Migration),
        Box::new(m20261201_12_create_pins::Migration),
        Box::new(m20261201_19_create_catch_up::Migration),
        Box::new(m20261201_21_create_previews::Migration),
        Box::new(m20261201_22_create_home::Migration),
        Box::new(m20261201_23_create_space_layout::Migration),
        Box::new(m20261201_24_create_search::Migration),
        Box::new(m20261201_25_create_setup_card::Migration),
        Box::new(m20261201_26_create_view_choices::Migration),
        Box::new(m20261201_27_create_org_joins::Migration),
        Box::new(m20270101_01_index_task_deletion_links::Migration),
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

// `length` counts characters, and a B-tree index limits its entry in bytes.
pub(super) fn byte_length(column: impl IntoColumnRef) -> Expr {
    Func::cust(Alias::new("octet_length"))
        .arg(Expr::col(column))
        .into()
}

pub(super) fn composite_fk<F, T, C1, C2>(
    name: &str,
    from_table: F,
    from_columns: C1,
    to_table: T,
    to_columns: C2,
) -> ForeignKeyCreateStatement
where
    F: IntoIden,
    T: IntoIden,
    C1: IdenList,
    C2: IdenList,
{
    ForeignKey::create()
        .name(name)
        .from(from_table, from_columns)
        .to(to_table, to_columns)
        .on_delete(ForeignKeyAction::NoAction)
        .to_owned()
}
