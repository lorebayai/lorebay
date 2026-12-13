use sea_orm_migration::prelude::*;
use sea_orm_migration::schema::{
    boolean, json_binary, text, text_null, timestamp_with_time_zone, uuid, uuid_null,
};

#[derive(DeriveMigrationName)]
pub(crate) struct Migration;

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager.create_table(audit_event_table()).await?;
        manager
            .create_index(
                Index::create()
                    .name("audit_event_tenant_id_occurred_at_idx")
                    .table(AuditEvent::Table)
                    .col(AuditEvent::TenantId)
                    .col(AuditEvent::OccurredAt)
                    .col(AuditEvent::EventId)
                    .to_owned(),
            )
            .await?;
        manager
            .create_index(
                Index::create()
                    .name("audit_event_occurred_at_idx")
                    .table(AuditEvent::Table)
                    .col(AuditEvent::OccurredAt)
                    .to_owned(),
            )
            .await
    }
}

fn audit_event_table() -> TableCreateStatement {
    Table::create()
        .table(AuditEvent::Table)
        .col(uuid(AuditEvent::EventId))
        .col(uuid(AuditEvent::TenantId))
        .col(text(AuditEvent::Kind))
        .col(text_null(AuditEvent::ActorKind))
        .col(uuid_null(AuditEvent::ActorPersonId))
        .col(uuid_null(AuditEvent::ActorAgentId))
        .col(uuid_null(AuditEvent::ActorSignInId))
        .col(uuid_null(AuditEvent::ActorTokenId))
        .col(text_null(AuditEvent::ActorChannel))
        .col(text_null(AuditEvent::TargetKind))
        .col(uuid_null(AuditEvent::TargetId))
        .col(text_null(AuditEvent::TargetKey))
        .col(text_null(AuditEvent::TargetToken))
        .col(uuid_null(AuditEvent::SpaceId))
        .col(json_binary(AuditEvent::Codes))
        .col(boolean(AuditEvent::IsDeletion))
        .col(timestamp_with_time_zone(AuditEvent::OccurredAt))
        .col(timestamp_with_time_zone(AuditEvent::CreatedAt))
        .primary_key(
            Index::create()
                .name("audit_event_pkey")
                .col(AuditEvent::EventId),
        )
        .check((
            "audit_event_kind_check",
            length(Expr::col(AuditEvent::Kind)).between(3, 128),
        ))
        .check((
            "audit_event_actor_kind_check",
            Expr::col(AuditEvent::ActorKind)
                .is_null()
                .or(Expr::col(AuditEvent::ActorKind).is_in(["agent", "person"])),
        ))
        .check((
            "audit_event_actor_channel_check",
            Expr::col(AuditEvent::ActorChannel)
                .is_null()
                .or(Expr::col(AuditEvent::ActorChannel).is_in(["cli", "mcp", "web", "web_api"])),
        ))
        .check((
            "audit_event_target_kind_check",
            optional_length(AuditEvent::TargetKind, 64),
        ))
        .check((
            "audit_event_target_key_check",
            optional_length(AuditEvent::TargetKey, 128),
        ))
        .check((
            "audit_event_target_token_check",
            optional_length(AuditEvent::TargetToken, 64),
        ))
        .to_owned()
}

fn length(column: Expr) -> Expr {
    Func::cust(Alias::new("length")).arg(column).into()
}

fn optional_length(column: AuditEvent, max: i32) -> Expr {
    let column = Expr::col(column);
    column.clone().is_null().or(length(column).between(1, max))
}

#[derive(DeriveIden)]
enum AuditEvent {
    ActorAgentId,
    ActorChannel,
    ActorKind,
    ActorPersonId,
    ActorSignInId,
    ActorTokenId,
    Codes,
    CreatedAt,
    EventId,
    IsDeletion,
    Kind,
    OccurredAt,
    SpaceId,
    Table,
    TargetId,
    TargetKey,
    TargetKind,
    TargetToken,
    TenantId,
}
