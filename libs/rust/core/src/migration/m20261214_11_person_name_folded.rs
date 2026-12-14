use sea_orm::DbBackend;
use sea_orm_migration::prelude::*;
use sea_orm_migration::schema::{text, text_null};
use uuid::Uuid;

use crate::domain::person_name_search_key;

use super::identifiers::SpacePerson;

#[derive(DeriveMigrationName)]
pub(crate) struct Migration;

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        if manager.get_database_backend() == DbBackend::Postgres {
            manager
                .alter_table(
                    Table::alter()
                        .table(SpacePerson::Table)
                        .add_column(text_null(SpacePerson::NameFolded))
                        .to_owned(),
                )
                .await?;
            backfill_name_folded(manager).await?;
            manager
                .alter_table(
                    Table::alter()
                        .table(SpacePerson::Table)
                        .modify_column(
                            ColumnDef::new(SpacePerson::NameFolded)
                                .not_null()
                                .default("")
                                .take(),
                        )
                        .to_owned(),
                )
                .await
        } else {
            manager
                .alter_table(
                    Table::alter()
                        .table(SpacePerson::Table)
                        .add_column(text(SpacePerson::NameFolded).default("").take())
                        .to_owned(),
                )
                .await?;
            backfill_name_folded(manager).await
        }
    }
}

async fn backfill_name_folded(manager: &SchemaManager<'_>) -> Result<(), DbErr> {
    let connection = manager.get_connection();
    let rows = connection
        .query_all(
            Query::select()
                .columns([SpacePerson::Id, SpacePerson::Name])
                .from(SpacePerson::Table),
        )
        .await?;
    for row in rows {
        let id: Uuid = row.try_get_by_index(0)?;
        let name: String = row.try_get_by_index(1)?;
        connection
            .execute(
                Query::update()
                    .table(SpacePerson::Table)
                    .value(SpacePerson::NameFolded, person_name_search_key(&name))
                    .and_where(Expr::col(SpacePerson::Id).eq(id)),
            )
            .await?;
    }
    Ok(())
}
