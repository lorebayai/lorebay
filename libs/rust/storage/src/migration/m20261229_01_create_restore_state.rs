use sea_orm_migration::prelude::*;

#[derive(DeriveMigrationName)]
pub(crate) struct Migration;

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        use RestoreState as R;
        manager
            .create_table(
                Table::create()
                    .table(R::Table)
                    .col(ColumnDef::new(R::Id).boolean().not_null())
                    .primary_key(Index::create().name("restore_state_pkey").col(R::Id))
                    .check((
                        Alias::new("restore_state_id_check"),
                        Expr::col(R::Id).eq(true),
                    ))
                    .col(ColumnDef::new(R::Seq).big_integer().not_null())
                    .col(ColumnDef::new(R::MarkedAt).timestamp_with_time_zone())
                    .col(ColumnDef::new(R::HoldId).uuid())
                    .col(ColumnDef::new(R::RestorePoint).timestamp_with_time_zone())
                    .col(ColumnDef::new(R::SeenSeq).big_integer().not_null())
                    .col(ColumnDef::new(R::SeenAt).timestamp_with_time_zone())
                    .col(ColumnDef::new(R::ReleasedAt).timestamp_with_time_zone())
                    .col(ColumnDef::new(R::KeepUntil).timestamp_with_time_zone())
                    .to_owned(),
            )
            .await?;
        manager
            .get_connection()
            .execute(
                Query::insert()
                    .into_table(R::Table)
                    .columns([R::Id, R::Seq, R::SeenSeq])
                    .values_panic([true.into(), 0_i64.into(), 0_i64.into()]),
            )
            .await?;
        Ok(())
    }
}

#[derive(DeriveIden)]
enum RestoreState {
    Table,
    Id,
    Seq,
    MarkedAt,
    HoldId,
    RestorePoint,
    SeenSeq,
    SeenAt,
    ReleasedAt,
    KeepUntil,
}
