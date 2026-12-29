use sea_orm_migration::prelude::*;

use crate::erasure::database_now;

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
                    .col(
                        ColumnDef::new(R::CreatedAt)
                            .timestamp_with_time_zone()
                            .not_null(),
                    )
                    .col(
                        ColumnDef::new(R::UpdatedAt)
                            .timestamp_with_time_zone()
                            .not_null(),
                    )
                    .to_owned(),
            )
            .await?;
        let database = manager.get_connection();
        let now = database_now(database).await?;
        database
            .execute(
                Query::insert()
                    .into_table(R::Table)
                    .columns([R::Id, R::Seq, R::SeenSeq, R::CreatedAt, R::UpdatedAt])
                    .values_panic([
                        true.into(),
                        0_i64.into(),
                        0_i64.into(),
                        now.into(),
                        now.into(),
                    ]),
            )
            .await?;
        Ok(())
    }
}

#[derive(DeriveIden)]
enum RestoreState {
    CreatedAt,
    HoldId,
    Id,
    KeepUntil,
    MarkedAt,
    ReleasedAt,
    RestorePoint,
    SeenAt,
    SeenSeq,
    Seq,
    Table,
    UpdatedAt,
}
