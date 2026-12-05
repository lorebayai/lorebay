use sea_orm_migration::prelude::*;
use sea_orm_migration::schema::{json_binary, text, timestamp_with_time_zone, uuid, uuid_null};

#[derive(DeriveMigrationName)]
pub(crate) struct Migration;

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager
            .create_table(
                Table::create()
                    .table(LiveOutbox::Table)
                    .col(uuid(LiveOutbox::Id))
                    .col(text(LiveOutbox::ScopeKind))
                    .col(uuid_null(LiveOutbox::TenantId))
                    .col(uuid_null(LiveOutbox::ScopeId))
                    .col(json_binary(LiveOutbox::Kinds))
                    .col(timestamp_with_time_zone(LiveOutbox::CreatedAt))
                    .primary_key(Index::create().name("live_outbox_pkey").col(LiveOutbox::Id))
                    .check((
                        "live_outbox_scope_kind_check",
                        Expr::col(LiveOutbox::ScopeKind).is_in([
                            "account",
                            "all",
                            "live_view",
                            "space",
                            "tenant",
                        ]),
                    ))
                    .to_owned(),
            )
            .await?;
        manager
            .create_index(
                Index::create()
                    .name("live_outbox_created_at_idx")
                    .table(LiveOutbox::Table)
                    .col(LiveOutbox::CreatedAt)
                    .to_owned(),
            )
            .await
    }
}

#[derive(DeriveIden)]
enum LiveOutbox {
    CreatedAt,
    Id,
    Kinds,
    ScopeId,
    ScopeKind,
    Table,
    TenantId,
}
