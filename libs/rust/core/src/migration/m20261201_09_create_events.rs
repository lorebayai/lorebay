use sea_orm_migration::prelude::*;
use sea_orm_migration::schema::{
    big_integer, integer, json_binary, json_binary_null, small_integer, text,
    timestamp_with_time_zone, timestamp_with_time_zone_null, uuid, uuid_null,
};
use sea_orm_migration::sea_orm::DbBackend;

use super::length;

#[derive(DeriveMigrationName)]
pub(crate) struct Migration;

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        let backend = manager.get_database_backend();
        manager.create_table(event_table(backend)).await?;
        manager.create_table(moment_fact_table()).await?;
        manager
            .create_table(moment_fact_scope_table(backend))
            .await?;
        manager.create_table(consumer_position_table()).await?;
        manager.create_table(parked_event_table(backend)).await?;
        for index in [
            Index::create()
                .name("event_xid_seq_idx")
                .table(Event::Table)
                .col(Event::Xid)
                .col(Event::Seq)
                .to_owned(),
            Index::create()
                .name("event_occurred_at_idx")
                .table(Event::Table)
                .col(Event::OccurredAt)
                .to_owned(),
            Index::create()
                .name("event_tenant_id_kind_occurred_at_idx")
                .table(Event::Table)
                .col(Event::TenantId)
                .col(Event::Kind)
                .col(Event::OccurredAt)
                .to_owned(),
            Index::create()
                .name("moment_fact_tenant_id_idx")
                .table(MomentFact::Table)
                .col(MomentFact::TenantId)
                .to_owned(),
            Index::create()
                .name("moment_fact_held_until_idx")
                .table(MomentFact::Table)
                .col(MomentFact::HeldUntil)
                .to_owned(),
            Index::create()
                .name("moment_fact_scope_scope_kind_scope_id_event_id_idx")
                .table(MomentFactScope::Table)
                .col(MomentFactScope::ScopeKind)
                .col(MomentFactScope::ScopeId)
                .col(MomentFactScope::EventId)
                .to_owned(),
            Index::create()
                .name("parked_event_consumer_applied_at_idx")
                .table(ParkedEvent::Table)
                .col(ParkedEvent::Consumer)
                .col(ParkedEvent::AppliedAt)
                .to_owned(),
        ] {
            manager.create_index(index).await?;
        }
        Ok(())
    }
}

fn event_table(backend: DbBackend) -> TableCreateStatement {
    let mut table = Table::create();
    let seq = if backend == DbBackend::Sqlite {
        // SQLite numbers rows only through a column-level INTEGER PRIMARY KEY.
        ColumnDef::new(Event::Seq)
            .integer()
            .not_null()
            .extra("CONSTRAINT event_pkey PRIMARY KEY AUTOINCREMENT")
            .to_owned()
    } else {
        table.primary_key(Index::create().name("event_pkey").col(Event::Seq));
        big_integer(Event::Seq)
            .extra("GENERATED ALWAYS AS IDENTITY")
            .to_owned()
    };

    table
        .table(Event::Table)
        .col(seq)
        .col(uuid(Event::Id))
        .col(big_integer(Event::Xid))
        .col(text(Event::Kind))
        .col(small_integer(Event::SchemaVersion))
        .col(text(Event::Operation))
        .col(uuid_null(Event::TenantId))
        .col(uuid_null(Event::AccountId))
        .col(uuid_null(Event::SpaceId))
        .col(json_binary_null(Event::Actor))
        .col(json_binary(Event::Refs))
        .col(json_binary_null(Event::States))
        .col(json_binary(Event::Recipients))
        .col(json_binary(Event::Metadata))
        .col(timestamp_with_time_zone(Event::OccurredAt))
        .index(Index::create().name("event_id_key").col(Event::Id).unique())
        .check(("event_kind_check", length(Event::Kind).between(3, 128)))
        .check((
            "event_schema_version_check",
            Expr::col(Event::SchemaVersion).gte(1),
        ))
        .check((
            "event_operation_check",
            length(Event::Operation).between(1, 64),
        ))
        .check((
            "event_tenant_id_account_id_check",
            Expr::col(Event::TenantId)
                .is_not_null()
                .and(Expr::col(Event::AccountId).is_null())
                .or(Expr::col(Event::TenantId)
                    .is_null()
                    .and(Expr::col(Event::AccountId).is_not_null())),
        ))
        .check(("event_xid_check", Expr::col(Event::Xid).gte(0)));
    table
}

fn moment_fact_table() -> TableCreateStatement {
    Table::create()
        .table(MomentFact::Table)
        .col(uuid(MomentFact::EventId))
        .col(uuid_null(MomentFact::TenantId))
        .col(uuid_null(MomentFact::AccountId))
        .col(json_binary(MomentFact::Recipients))
        .col(json_binary(MomentFact::Names))
        .col(timestamp_with_time_zone_null(MomentFact::HeldUntil))
        .col(timestamp_with_time_zone(MomentFact::CreatedAt))
        .col(timestamp_with_time_zone(MomentFact::UpdatedAt))
        .primary_key(
            Index::create()
                .name("moment_fact_pkey")
                .col(MomentFact::EventId),
        )
        .check((
            "moment_fact_tenant_id_account_id_check",
            Expr::col(MomentFact::TenantId)
                .is_not_null()
                .and(Expr::col(MomentFact::AccountId).is_null())
                .or(Expr::col(MomentFact::TenantId)
                    .is_null()
                    .and(Expr::col(MomentFact::AccountId).is_not_null())),
        ))
        .to_owned()
}

fn moment_fact_scope_table(backend: DbBackend) -> TableCreateStatement {
    let mut table = Table::create();
    let mut event_id = uuid(MomentFactScope::EventId);
    if backend == DbBackend::Sqlite {
        // SeaQuery omits names when rendering SQLite table-level foreign keys.
        event_id.extra("CONSTRAINT moment_fact_scope_event_id_fkey REFERENCES moment_fact(event_id) ON DELETE NO ACTION");
    } else {
        table.foreign_key(
            ForeignKey::create()
                .name("moment_fact_scope_event_id_fkey")
                .from(MomentFactScope::Table, MomentFactScope::EventId)
                .to(MomentFact::Table, MomentFact::EventId)
                .on_delete(ForeignKeyAction::NoAction),
        );
    }
    table
        .table(MomentFactScope::Table)
        .col(event_id)
        .col(text(MomentFactScope::ScopeKind))
        .col(uuid(MomentFactScope::ScopeId))
        .col(json_binary(MomentFactScope::NameIds))
        .col(timestamp_with_time_zone(MomentFactScope::CreatedAt))
        .primary_key(
            Index::create()
                .name("moment_fact_scope_pkey")
                .col(MomentFactScope::EventId)
                .col(MomentFactScope::ScopeKind)
                .col(MomentFactScope::ScopeId),
        )
        .check((
            "moment_fact_scope_scope_kind_check",
            Expr::col(MomentFactScope::ScopeKind).is_in(["file", "record", "space"]),
        ));
    table
}

fn consumer_position_table() -> TableCreateStatement {
    Table::create()
        .table(ConsumerPosition::Table)
        .col(text(ConsumerPosition::Consumer))
        .col(big_integer(ConsumerPosition::PositionXid))
        .col(big_integer(ConsumerPosition::PositionSeq))
        .col(big_integer(ConsumerPosition::PublishedXid))
        .col(big_integer(ConsumerPosition::PublishedSeq))
        .col(big_integer(ConsumerPosition::Epoch))
        .col(integer(ConsumerPosition::HandlerVersion))
        .col(integer(ConsumerPosition::HostHandlerVersion))
        .col(uuid_null(ConsumerPosition::FanOutEventId))
        .col(uuid_null(ConsumerPosition::FanOutRecipientId))
        .col(uuid_null(ConsumerPosition::PublishedFanOutEventId))
        .col(uuid_null(ConsumerPosition::PublishedFanOutRecipientId))
        .col(timestamp_with_time_zone(ConsumerPosition::CreatedAt))
        .col(timestamp_with_time_zone(ConsumerPosition::UpdatedAt))
        .primary_key(
            Index::create()
                .name("consumer_position_pkey")
                .col(ConsumerPosition::Consumer),
        )
        .check((
            "consumer_position_consumer_check",
            length(ConsumerPosition::Consumer).between(1, 128),
        ))
        .check((
            "consumer_position_epoch_check",
            Expr::col(ConsumerPosition::Epoch).gte(0),
        ))
        .check((
            "consumer_position_handler_version_check",
            Expr::col(ConsumerPosition::HandlerVersion).gte(0),
        ))
        .check((
            "consumer_position_host_handler_version_check",
            Expr::col(ConsumerPosition::HostHandlerVersion).gte(0),
        ))
        .check((
            "consumer_position_fan_out_check",
            fan_out_pair(
                ConsumerPosition::FanOutEventId,
                ConsumerPosition::FanOutRecipientId,
            ),
        ))
        .check((
            "consumer_position_published_fan_out_check",
            fan_out_pair(
                ConsumerPosition::PublishedFanOutEventId,
                ConsumerPosition::PublishedFanOutRecipientId,
            ),
        ))
        .to_owned()
}

fn parked_event_table(backend: DbBackend) -> TableCreateStatement {
    let constraint = "parked_event_consumer_fkey";
    let mut table = Table::create();
    let mut consumer = text(ParkedEvent::Consumer);
    if backend == DbBackend::Sqlite {
        // SeaQuery omits names when rendering SQLite table-level foreign keys.
        consumer.extra(format!(
            "CONSTRAINT {constraint} REFERENCES consumer_position(consumer) ON DELETE NO ACTION"
        ));
    } else {
        table.foreign_key(
            ForeignKey::create()
                .name(constraint)
                .from(ParkedEvent::Table, ParkedEvent::Consumer)
                .to(ConsumerPosition::Table, ConsumerPosition::Consumer)
                .on_delete(ForeignKeyAction::NoAction),
        );
    }

    table
        .table(ParkedEvent::Table)
        .col(consumer)
        .col(uuid(ParkedEvent::EventId))
        .col(big_integer(ParkedEvent::Xid))
        .col(big_integer(ParkedEvent::Seq))
        .col(small_integer(ParkedEvent::SchemaVersion))
        .col(text(ParkedEvent::Error))
        .col(integer(ParkedEvent::Attempts))
        .col(uuid_null(ParkedEvent::LastRecipientId))
        .col(uuid_null(ParkedEvent::PublishedRecipientId))
        .col(timestamp_with_time_zone(ParkedEvent::ParkedAt))
        .col(timestamp_with_time_zone_null(ParkedEvent::AppliedAt))
        .col(timestamp_with_time_zone_null(ParkedEvent::PublishedAt))
        .col(timestamp_with_time_zone(ParkedEvent::UpdatedAt))
        .primary_key(
            Index::create()
                .name("parked_event_pkey")
                .col(ParkedEvent::Consumer)
                .col(ParkedEvent::EventId),
        )
        .check((
            "parked_event_error_check",
            length(ParkedEvent::Error).between(1, 128),
        ))
        .check((
            "parked_event_attempts_check",
            Expr::col(ParkedEvent::Attempts).gte(0),
        ));
    table
}

fn fan_out_pair(event: ConsumerPosition, recipient: ConsumerPosition) -> Expr {
    let event = Expr::col(event);
    let recipient = Expr::col(recipient);
    event
        .clone()
        .is_null()
        .and(recipient.clone().is_null())
        .or(event.is_not_null().and(recipient.is_not_null()))
}

#[derive(DeriveIden)]
enum ConsumerPosition {
    Consumer,
    CreatedAt,
    Epoch,
    FanOutEventId,
    FanOutRecipientId,
    HandlerVersion,
    HostHandlerVersion,
    PositionSeq,
    PositionXid,
    PublishedFanOutEventId,
    PublishedFanOutRecipientId,
    PublishedSeq,
    PublishedXid,
    Table,
    UpdatedAt,
}

#[derive(DeriveIden)]
enum Event {
    AccountId,
    Actor,
    Id,
    Kind,
    Metadata,
    OccurredAt,
    Operation,
    Recipients,
    Refs,
    SchemaVersion,
    Seq,
    SpaceId,
    States,
    Table,
    TenantId,
    Xid,
}

#[derive(DeriveIden)]
enum MomentFact {
    AccountId,
    CreatedAt,
    EventId,
    HeldUntil,
    Names,
    Recipients,
    Table,
    TenantId,
    UpdatedAt,
}

#[derive(DeriveIden)]
enum ParkedEvent {
    AppliedAt,
    Attempts,
    Consumer,
    Error,
    EventId,
    LastRecipientId,
    ParkedAt,
    PublishedAt,
    PublishedRecipientId,
    SchemaVersion,
    Seq,
    Table,
    UpdatedAt,
    Xid,
}

#[derive(DeriveIden)]
enum MomentFactScope {
    CreatedAt,
    EventId,
    NameIds,
    ScopeId,
    ScopeKind,
    Table,
}
