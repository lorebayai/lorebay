use sea_orm_migration::prelude::*;
use sea_orm_migration::schema::timestamp_with_time_zone_null;

#[derive(DeriveMigrationName)]
pub(crate) struct Migration;

#[derive(DeriveIden)]
enum ErasureJournalMark {
    Table,
    TombstoneCutoff,
}

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager
            .alter_table(
                Table::alter()
                    .table(ErasureJournalMark::Table)
                    .add_column(timestamp_with_time_zone_null(
                        ErasureJournalMark::TombstoneCutoff,
                    ))
                    .take(),
            )
            .await
    }
}
