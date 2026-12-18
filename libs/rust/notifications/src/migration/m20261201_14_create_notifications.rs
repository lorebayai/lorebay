use chrono::Utc;
use sea_orm_migration::prelude::*;
use sea_orm_migration::schema::{
    boolean, integer, integer_null, json_binary, json_binary_null, small_integer,
    small_integer_null, text, text_null, timestamp_with_time_zone, timestamp_with_time_zone_null,
    uuid, uuid_null,
};
use sea_orm_migration::sea_orm::DbBackend;

#[derive(DeriveMigrationName)]
pub(crate) struct Migration;

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        for table in [
            notification_table(),
            notification_read_table(),
            notification_code_table(),
            notification_code_length_table(),
            notification_preference_table(),
            notification_delivery_table(manager.get_database_backend()),
            notification_batch_window_table(),
            notification_relay_item_table(),
            digest_setting_table(),
            notification_generation_table(),
        ] {
            manager.create_table(table).await?;
        }
        for index in notification_indexes()
            .into_iter()
            .chain(notification_delivery_indexes())
            .chain(notification_batch_window_indexes())
            .chain(notification_relay_item_indexes())
            .chain(digest_setting_indexes())
            .chain(scope_indexes())
            .chain(account_indexes())
            .chain(notification_generation_indexes())
        {
            manager.create_index(index).await?;
        }
        seed_generation(manager).await
    }
}

fn notification_indexes() -> [IndexCreateStatement; 5] {
    [
        Index::create()
            .name("notification_account_id_tenant_id_id_idx")
            .table(Notification::Table)
            .col(Notification::AccountId)
            .col(Notification::TenantId)
            .col(Notification::Id)
            .to_owned(),
        Index::create()
            .name("notification_event_id_generation_account_id_idx")
            .table(Notification::Table)
            .col(Notification::EventId)
            .col(Notification::Generation)
            .col(Notification::AccountId)
            .to_owned(),
        Index::create()
            .name("notification_occurred_at_idx")
            .table(Notification::Table)
            .col(Notification::OccurredAt)
            .col(Notification::Id)
            .to_owned(),
        Index::create()
            .name("notification_code_hold_idx")
            .table(NotificationCode::Table)
            .col(NotificationCode::AwaitingDisappearance)
            .col(NotificationCode::HeldUntil)
            .col(NotificationCode::NotificationId)
            .to_owned(),
        Index::create()
            .name("notification_code_notification_id_key")
            .table(NotificationCode::Table)
            .col(NotificationCode::NotificationId)
            .unique()
            .to_owned(),
    ]
}

fn notification_delivery_indexes() -> [IndexCreateStatement; 5] {
    [
        Index::create()
            .name("notification_delivery_source_key_recipient_id_purpose_key")
            .table(NotificationDelivery::Table)
            .col(NotificationDelivery::SourceKey)
            .col(NotificationDelivery::RecipientId)
            .col(NotificationDelivery::Purpose)
            .unique()
            .to_owned(),
        Index::create()
            .name("notification_delivery_state_lane_next_attempt_at_idx")
            .table(NotificationDelivery::Table)
            .col(NotificationDelivery::State)
            .col(NotificationDelivery::Lane)
            .col(NotificationDelivery::NextAttemptAt)
            .to_owned(),
        Index::create()
            .name("notification_delivery_kept_until_idx")
            .table(NotificationDelivery::Table)
            .col(NotificationDelivery::KeptUntil)
            .to_owned(),
        Index::create()
            .name("notification_delivery_batch_scope_idx")
            .table(NotificationDelivery::Table)
            .col(NotificationDelivery::PersonId)
            .col(NotificationDelivery::TenantId)
            .col(NotificationDelivery::AgentId)
            .col(NotificationDelivery::BatchStartedAt)
            .and_where(Expr::col(NotificationDelivery::BatchStartedAt).is_not_null())
            .to_owned(),
        Index::create()
            .name("notification_delivery_recipient_scope_slot_idx")
            .table(NotificationDelivery::Table)
            .col(NotificationDelivery::RecipientId)
            .col(NotificationDelivery::TenantId)
            .col(NotificationDelivery::Purpose)
            .col(NotificationDelivery::State)
            .col(NotificationDelivery::SlotAt)
            .to_owned(),
    ]
}

fn notification_batch_window_indexes() -> [IndexCreateStatement; 3] {
    [
        Index::create()
            .name("notification_batch_window_scope_key")
            .table(NotificationBatchWindow::Table)
            .col(NotificationBatchWindow::PersonId)
            .col(NotificationBatchWindow::TenantId)
            .col(NotificationBatchWindow::AgentId)
            .col(NotificationBatchWindow::HourStartedAt)
            .and_where(Expr::col(NotificationBatchWindow::EventId).is_null())
            .unique()
            .to_owned(),
        Index::create()
            .name("notification_batch_window_scope_event_id_key")
            .table(NotificationBatchWindow::Table)
            .col(NotificationBatchWindow::PersonId)
            .col(NotificationBatchWindow::TenantId)
            .col(NotificationBatchWindow::AgentId)
            .col(NotificationBatchWindow::EventId)
            .and_where(Expr::col(NotificationBatchWindow::EventId).is_not_null())
            .unique()
            .to_owned(),
        Index::create()
            .name("notification_batch_window_hour_started_at_idx")
            .table(NotificationBatchWindow::Table)
            .col(NotificationBatchWindow::HourStartedAt)
            .to_owned(),
    ]
}

fn notification_relay_item_indexes() -> [IndexCreateStatement; 4] {
    [
        Index::create()
            .name("notification_relay_item_event_id_person_id_key")
            .table(NotificationRelayItem::Table)
            .col(NotificationRelayItem::EventId)
            .col(NotificationRelayItem::PersonId)
            .unique()
            .to_owned(),
        Index::create()
            .name("notification_relay_item_delivery_id_idx")
            .table(NotificationRelayItem::Table)
            .col(NotificationRelayItem::DeliveryId)
            .col(NotificationRelayItem::DecidedAt)
            .col(NotificationRelayItem::EventId)
            .to_owned(),
        Index::create()
            .name("notification_relay_item_unassigned_partition_idx")
            .table(NotificationRelayItem::Table)
            .col(NotificationRelayItem::TenantId)
            .col(NotificationRelayItem::PersonId)
            .col(NotificationRelayItem::AccountId)
            .col(NotificationRelayItem::Held)
            .col(NotificationRelayItem::DecidedAt)
            .and_where(Expr::col(NotificationRelayItem::DeliveryId).is_null())
            .to_owned(),
        Index::create()
            .name("notification_relay_item_kept_until_idx")
            .table(NotificationRelayItem::Table)
            .col(NotificationRelayItem::KeptUntil)
            .to_owned(),
    ]
}

fn digest_setting_indexes() -> [IndexCreateStatement; 2] {
    [
        Index::create()
            .name("digest_setting_next_slot_at_idx")
            .table(DigestSetting::Table)
            .col(DigestSetting::NextSlotAt)
            .col(DigestSetting::AccountId)
            .to_owned(),
        Index::create()
            .name("digest_setting_fanout_idx")
            .table(DigestSetting::Table)
            .col(DigestSetting::AccountId)
            .and_where(Expr::col(DigestSetting::Fanout).is_not_null())
            .to_owned(),
    ]
}

fn scope_indexes() -> [IndexCreateStatement; 8] {
    [
        Index::create()
            .name("notification_tenant_id_idx")
            .table(Notification::Table)
            .col(Notification::TenantId)
            .to_owned(),
        Index::create()
            .name("notification_space_id_idx")
            .table(Notification::Table)
            .col(Notification::SpaceId)
            .to_owned(),
        Index::create()
            .name("notification_record_id_idx")
            .table(Notification::Table)
            .col(Notification::RecordId)
            .to_owned(),
        Index::create()
            .name("notification_outermost_id_idx")
            .table(Notification::Table)
            .col(Notification::OutermostId)
            .to_owned(),
        Index::create()
            .name("notification_delivery_tenant_id_idx")
            .table(NotificationDelivery::Table)
            .col(NotificationDelivery::TenantId)
            .to_owned(),
        Index::create()
            .name("notification_delivery_space_id_idx")
            .table(NotificationDelivery::Table)
            .col(NotificationDelivery::SpaceId)
            .to_owned(),
        Index::create()
            .name("notification_delivery_record_id_idx")
            .table(NotificationDelivery::Table)
            .col(NotificationDelivery::RecordId)
            .to_owned(),
        Index::create()
            .name("notification_delivery_outermost_id_idx")
            .table(NotificationDelivery::Table)
            .col(NotificationDelivery::OutermostId)
            .to_owned(),
    ]
}

fn account_indexes() -> [IndexCreateStatement; 5] {
    [
        Index::create()
            .name("notification_read_account_id_idx")
            .table(NotificationRead::Table)
            .col(NotificationRead::AccountId)
            .to_owned(),
        Index::create()
            .name("notification_relay_item_account_id_idx")
            .table(NotificationRelayItem::Table)
            .col(NotificationRelayItem::AccountId)
            .to_owned(),
        Index::create()
            .name("notification_batch_window_account_id_idx")
            .table(NotificationBatchWindow::Table)
            .col(NotificationBatchWindow::AccountId)
            .to_owned(),
        Index::create()
            .name("notification_batch_window_tenant_id_idx")
            .table(NotificationBatchWindow::Table)
            .col(NotificationBatchWindow::TenantId)
            .to_owned(),
        Index::create()
            .name("notification_relay_item_tenant_id_idx")
            .table(NotificationRelayItem::Table)
            .col(NotificationRelayItem::TenantId)
            .to_owned(),
    ]
}

fn notification_generation_indexes() -> [IndexCreateStatement; 3] {
    let state = Expr::col(NotificationGeneration::State);
    [
        Index::create()
            .name("notification_generation_consumer_key")
            .table(NotificationGeneration::Table)
            .col(NotificationGeneration::Consumer)
            .unique()
            .to_owned(),
        Index::create()
            .name("notification_generation_active_key")
            .table(NotificationGeneration::Table)
            .col(NotificationGeneration::State)
            .and_where(state.clone().eq("active"))
            .unique()
            .to_owned(),
        Index::create()
            .name("notification_generation_building_key")
            .table(NotificationGeneration::Table)
            .col(NotificationGeneration::State)
            .and_where(state.eq("building"))
            .unique()
            .to_owned(),
    ]
}

fn notification_table() -> TableCreateStatement {
    let mut table = Table::create()
        .table(Notification::Table)
        .col(uuid(Notification::Id))
        .col(integer(Notification::Generation))
        .col(text(Notification::Code))
        .col(uuid(Notification::AccountId))
        .col(uuid_null(Notification::TenantId))
        .col(uuid_null(Notification::PersonId))
        .col(uuid(Notification::EventId))
        .col(timestamp_with_time_zone(Notification::OccurredAt))
        .col(text(Notification::TypeKey))
        .col(text_null(Notification::Kind))
        .col(json_binary(Notification::ObjectRefs))
        .col(uuid_null(Notification::SpaceId))
        .col(uuid_null(Notification::RecordId))
        .col(uuid_null(Notification::OutermostId))
        .col(uuid_null(Notification::AgentId))
        .col(json_binary(Notification::Fields))
        .col(timestamp_with_time_zone(Notification::CreatedAt))
        .primary_key(
            Index::create()
                .name("notification_pkey")
                .col(Notification::Id)
                .col(Notification::Generation),
        )
        .to_owned();
    notification_constraints(&mut table);
    table
}

fn notification_constraints(table: &mut TableCreateStatement) {
    let tenant = Expr::col(Notification::TenantId);
    let person = Expr::col(Notification::PersonId);
    let type_key = Expr::col(Notification::TypeKey);
    let kind = Expr::col(Notification::Kind);
    table
        .check((
            "notification_generation_check",
            Expr::col(Notification::Generation).gte(1),
        ))
        .check((
            "notification_code_check",
            code_length_check(Notification::Code),
        ))
        .check((
            "notification_tenant_id_check",
            tenant
                .clone()
                .is_null()
                .and(person.clone().is_null())
                .or(tenant.is_not_null().and(person.is_not_null())),
        ))
        .check((
            "notification_type_key_check",
            key_format_check(type_key.clone()).and(type_key.like("%.%")),
        ))
        .check((
            "notification_kind_check",
            kind.clone().is_null().or(key_format_check(kind)),
        ))
        .foreign_key(
            ForeignKey::create()
                .name("notification_tenant_id_person_id_fkey")
                .from(
                    Notification::Table,
                    (Notification::TenantId, Notification::PersonId),
                )
                .to(SpacePerson::Table, (SpacePerson::TenantId, SpacePerson::Id))
                .on_delete(ForeignKeyAction::NoAction),
        );
}

fn notification_read_table() -> TableCreateStatement {
    // Read state follows the update ID across generations.
    Table::create()
        .table(NotificationRead::Table)
        .col(uuid(NotificationRead::NotificationId))
        .col(uuid(NotificationRead::AccountId))
        .col(timestamp_with_time_zone(NotificationRead::ReadAt))
        .primary_key(
            Index::create()
                .name("notification_read_pkey")
                .col(NotificationRead::NotificationId),
        )
        .to_owned()
}

fn notification_code_table() -> TableCreateStatement {
    // A held code survives deletion of its update.
    Table::create()
        .table(NotificationCode::Table)
        .col(uuid(NotificationCode::AccountId))
        .col(text(NotificationCode::Code))
        .col(uuid(NotificationCode::NotificationId))
        .col(timestamp_with_time_zone(NotificationCode::HeldUntil))
        .col(boolean(NotificationCode::AwaitingDisappearance).default(false))
        .primary_key(
            Index::create()
                .name("notification_code_pkey")
                .col(NotificationCode::AccountId)
                .col(NotificationCode::Code),
        )
        .check((
            "notification_code_code_check",
            code_length_check(NotificationCode::Code),
        ))
        .to_owned()
}

fn notification_code_length_table() -> TableCreateStatement {
    Table::create()
        .table(NotificationCodeLength::Table)
        .col(uuid(NotificationCodeLength::AccountId))
        .col(small_integer(NotificationCodeLength::Length))
        .col(integer(NotificationCodeLength::Held))
        .col(timestamp_with_time_zone(NotificationCodeLength::UpdatedAt))
        .primary_key(
            Index::create()
                .name("notification_code_length_pkey")
                .col(NotificationCodeLength::AccountId),
        )
        .check((
            "notification_code_length_length_check",
            Expr::col(NotificationCodeLength::Length).between(4, 8),
        ))
        .check((
            "notification_code_length_held_check",
            Expr::col(NotificationCodeLength::Held).gte(0),
        ))
        .to_owned()
}

fn notification_preference_table() -> TableCreateStatement {
    Table::create()
        .table(NotificationPreference::Table)
        .col(uuid(NotificationPreference::AccountId))
        .col(text(NotificationPreference::Category))
        .col(text(NotificationPreference::Choice))
        .col(timestamp_with_time_zone(NotificationPreference::UpdatedAt))
        .primary_key(
            Index::create()
                .name("notification_preference_pkey")
                .col(NotificationPreference::AccountId)
                .col(NotificationPreference::Category),
        )
        .check((
            "notification_preference_category_check",
            Expr::col(NotificationPreference::Category).is_in(["digest", "waiting_on_you"]),
        ))
        .check((
            "notification_preference_choice_check",
            Expr::col(NotificationPreference::Choice).is_in(["off", "on"]),
        ))
        .to_owned()
}

fn notification_delivery_table(backend: DbBackend) -> TableCreateStatement {
    let mut table = Table::create()
        .table(NotificationDelivery::Table)
        .col(uuid(NotificationDelivery::Id))
        .col(text(NotificationDelivery::SourceKey))
        .col(uuid_null(NotificationDelivery::EventId))
        .col(text_null(NotificationDelivery::EventKind))
        .col(small_integer_null(NotificationDelivery::EventSchemaVersion))
        .col(timestamp_with_time_zone_null(NotificationDelivery::SlotAt))
        .col(text(NotificationDelivery::Purpose))
        .col(text(NotificationDelivery::RecipientKind))
        .col(uuid(NotificationDelivery::RecipientId))
        .col(uuid_null(NotificationDelivery::TenantId))
        .col(uuid_null(NotificationDelivery::PersonId))
        .col(text_null(NotificationDelivery::Address))
        .col(text(NotificationDelivery::TypeKey))
        .col(json_binary_null(NotificationDelivery::ObjectRefs))
        .col(uuid_null(NotificationDelivery::SpaceId))
        .col(uuid_null(NotificationDelivery::RecordId))
        .col(uuid_null(NotificationDelivery::OutermostId))
        .col(uuid_null(NotificationDelivery::AgentId))
        .col(timestamp_with_time_zone_null(
            NotificationDelivery::BatchStartedAt,
        ))
        .col(timestamp_with_time_zone_null(
            NotificationDelivery::DigestPeriodStartedAt,
        ))
        .col(timestamp_with_time_zone_null(
            NotificationDelivery::DigestWindowStartedAt,
        ))
        .col(json_binary(NotificationDelivery::Fields))
        .col(text(NotificationDelivery::Class))
        .col(small_integer(NotificationDelivery::Lane))
        .col(timestamp_with_time_zone(NotificationDelivery::DueAt))
        .col(timestamp_with_time_zone(NotificationDelivery::ExpiresAt))
        .col(text(NotificationDelivery::State))
        .col(integer(NotificationDelivery::Attempts))
        .col(timestamp_with_time_zone(
            NotificationDelivery::NextAttemptAt,
        ))
        .col(text_null(NotificationDelivery::ProviderMessage))
        .col(text_null(NotificationDelivery::Reason))
        .col(small_integer_null(NotificationDelivery::ProviderStatus))
        .col(timestamp_with_time_zone(NotificationDelivery::KeptUntil))
        .col(timestamp_with_time_zone(NotificationDelivery::CreatedAt))
        .col(timestamp_with_time_zone(NotificationDelivery::UpdatedAt))
        .primary_key(
            Index::create()
                .name("notification_delivery_pkey")
                .col(NotificationDelivery::Id),
        )
        .to_owned();
    notification_delivery_tenant_constraints(&mut table);
    notification_delivery_source_checks(&mut table, backend);
    notification_delivery_outcome_checks(&mut table, backend);
    table
}

fn notification_delivery_tenant_constraints(table: &mut TableCreateStatement) {
    table
        .check((
            "notification_delivery_person_id_tenant_id_check",
            Expr::col(NotificationDelivery::PersonId)
                .is_null()
                .or(Expr::col(NotificationDelivery::TenantId).is_not_null()),
        ))
        .foreign_key(
            ForeignKey::create()
                .name("notification_delivery_tenant_id_fkey")
                .from(NotificationDelivery::Table, NotificationDelivery::TenantId)
                .to(SpaceTenant::Table, SpaceTenant::Id)
                .on_delete(ForeignKeyAction::NoAction),
        )
        .foreign_key(
            ForeignKey::create()
                .name("notification_delivery_tenant_id_person_id_fkey")
                .from(
                    NotificationDelivery::Table,
                    (
                        NotificationDelivery::TenantId,
                        NotificationDelivery::PersonId,
                    ),
                )
                .to(SpacePerson::Table, (SpacePerson::TenantId, SpacePerson::Id))
                .on_delete(ForeignKeyAction::NoAction),
        );
}

fn notification_delivery_source_checks(table: &mut TableCreateStatement, backend: DbBackend) {
    let purpose = Expr::col(NotificationDelivery::Purpose);
    table
        .check((
            "notification_delivery_source_check",
            delivery_source_check(),
        ))
        .check((
            "notification_delivery_event_kind_check",
            dotted_key_check(NotificationDelivery::EventKind),
        ))
        .check((
            "notification_delivery_event_schema_version_check",
            integer_range_check(NotificationDelivery::EventSchemaVersion, 1, i16::MAX.into()),
        ))
        .check((
            "notification_delivery_purpose_check",
            code_key_check(purpose),
        ))
        .check((
            "notification_delivery_recipient_kind_check",
            Expr::col(NotificationDelivery::RecipientKind).is_in(["account", "record"]),
        ))
        .check((
            "notification_delivery_address_check",
            bounded_text_check(NotificationDelivery::Address, 320, backend),
        ))
        .check((
            "notification_delivery_settled_address_check",
            Expr::col(NotificationDelivery::State)
                .eq("pending")
                .or(Expr::col(NotificationDelivery::Address).is_null()),
        ))
        .check((
            "notification_delivery_type_key_check",
            dotted_key_check(NotificationDelivery::TypeKey),
        ))
        .check((
            "notification_delivery_batch_scope_check",
            batch_scope_check(),
        ))
        .check((
            "notification_delivery_digest_window_check",
            digest_window_check(),
        ));
}

fn notification_delivery_outcome_checks(table: &mut TableCreateStatement, backend: DbBackend) {
    table
        .check((
            "notification_delivery_class_check",
            Expr::col(NotificationDelivery::Class).is_in(["activity", "security", "transactional"]),
        ))
        .check((
            "notification_delivery_lane_check",
            Expr::col(NotificationDelivery::Lane).is_in([0, 1]),
        ))
        .check((
            "notification_delivery_state_check",
            Expr::col(NotificationDelivery::State).is_in(["failed", "pending", "sent", "skipped"]),
        ))
        .check((
            "notification_delivery_attempts_check",
            integer_range_check(NotificationDelivery::Attempts, 0, i32::MAX),
        ))
        .check((
            "notification_delivery_provider_message_check",
            bounded_text_check(NotificationDelivery::ProviderMessage, 256, backend),
        ))
        .check((
            "notification_delivery_reason_check",
            code_key_check(Expr::col(NotificationDelivery::Reason)),
        ))
        .check((
            "notification_delivery_provider_status_check",
            integer_range_check(
                NotificationDelivery::ProviderStatus,
                i16::MIN.into(),
                i16::MAX.into(),
            ),
        ));
}

fn delivery_source_check() -> Expr {
    let event = Expr::col(NotificationDelivery::EventId);
    let event_kind = Expr::col(NotificationDelivery::EventKind);
    let schema_version = Expr::col(NotificationDelivery::EventSchemaVersion);
    let slot = Expr::col(NotificationDelivery::SlotAt);
    event
        .clone()
        .is_not_null()
        .and(slot.clone().is_null())
        .and(event_kind.clone().is_not_null())
        .and(schema_version.clone().is_not_null())
        .or(event
            .is_null()
            .and(slot.is_not_null())
            .and(event_kind.is_null())
            .and(schema_version.is_null()))
}

fn batch_scope_check() -> Expr {
    let start = Expr::col(NotificationDelivery::BatchStartedAt);
    let slot = Expr::col(NotificationDelivery::SlotAt);
    let purpose = Expr::col(NotificationDelivery::Purpose);
    start
        .clone()
        .is_null()
        .and(purpose.clone().ne("batched"))
        .or(start
            .clone()
            .is_not_null()
            .and(Expr::col(NotificationDelivery::PersonId).is_not_null())
            .and(Expr::col(NotificationDelivery::TenantId).is_not_null())
            .and(Expr::col(NotificationDelivery::AgentId).is_not_null())
            .and(
                purpose
                    .clone()
                    .eq("request")
                    .and(slot.clone().is_null())
                    .or(purpose
                        .eq("batched")
                        .and(slot.clone().is_not_null())
                        .and(slot.eq(start))),
            ))
}

fn digest_window_check() -> Expr {
    let purpose = Expr::col(NotificationDelivery::Purpose);
    let period = Expr::col(NotificationDelivery::DigestPeriodStartedAt);
    let window = Expr::col(NotificationDelivery::DigestWindowStartedAt);
    let slot = Expr::col(NotificationDelivery::SlotAt);
    purpose
        .clone()
        .ne("digest")
        .and(period.clone().is_null())
        .and(window.clone().is_null())
        .or(purpose
            .eq("digest")
            .and(slot.clone().is_not_null())
            .and(period.clone().is_not_null())
            .and(period.clone().lt(slot.clone()))
            .and(
                window
                    .clone()
                    .is_null()
                    .or(window.clone().gte(period).and(window.lt(slot))),
            ))
}

fn notification_batch_window_table() -> TableCreateStatement {
    let event = Expr::col(NotificationBatchWindow::EventId);
    let count = Expr::col(NotificationBatchWindow::Count);
    Table::create()
        .table(NotificationBatchWindow::Table)
        .col(uuid(NotificationBatchWindow::Id))
        .col(uuid(NotificationBatchWindow::PersonId))
        .col(uuid(NotificationBatchWindow::AccountId))
        .col(uuid(NotificationBatchWindow::TenantId))
        .col(uuid(NotificationBatchWindow::AgentId))
        .col(timestamp_with_time_zone(
            NotificationBatchWindow::HourStartedAt,
        ))
        .col(uuid_null(NotificationBatchWindow::EventId))
        .col(integer_null(NotificationBatchWindow::Count))
        .primary_key(
            Index::create()
                .name("notification_batch_window_pkey")
                .col(NotificationBatchWindow::Id),
        )
        .check((
            "notification_batch_window_row_check",
            event
                .clone()
                .is_null()
                .and(count.clone().is_not_null())
                .or(event.is_not_null().and(count.is_null())),
        ))
        .check((
            "notification_batch_window_count_check",
            integer_range_check(NotificationBatchWindow::Count, 0, i32::MAX),
        ))
        .foreign_key(
            ForeignKey::create()
                .name("notification_batch_window_tenant_id_person_id_fkey")
                .from(
                    NotificationBatchWindow::Table,
                    (
                        NotificationBatchWindow::TenantId,
                        NotificationBatchWindow::PersonId,
                    ),
                )
                .to(SpacePerson::Table, (SpacePerson::TenantId, SpacePerson::Id))
                .on_delete(ForeignKeyAction::NoAction),
        )
        .to_owned()
}

fn notification_relay_item_table() -> TableCreateStatement {
    let delivery = Expr::col(NotificationRelayItem::DeliveryId);
    let kept_until = Expr::col(NotificationRelayItem::KeptUntil);
    Table::create()
        .table(NotificationRelayItem::Table)
        .col(uuid(NotificationRelayItem::Id))
        .col(uuid(NotificationRelayItem::PersonId))
        .col(uuid(NotificationRelayItem::TenantId))
        .col(uuid(NotificationRelayItem::AccountId))
        .col(uuid(NotificationRelayItem::EventId))
        .col(uuid_null(NotificationRelayItem::RecordId))
        .col(timestamp_with_time_zone(NotificationRelayItem::DecidedAt))
        .col(boolean(NotificationRelayItem::Held))
        .col(uuid_null(NotificationRelayItem::DeliveryId))
        .col(timestamp_with_time_zone_null(
            NotificationRelayItem::KeptUntil,
        ))
        .primary_key(
            Index::create()
                .name("notification_relay_item_pkey")
                .col(NotificationRelayItem::Id),
        )
        .check((
            "notification_relay_item_assignment_check",
            delivery
                .clone()
                .is_null()
                .and(kept_until.clone().is_null())
                .or(delivery.is_not_null().and(kept_until.is_not_null())),
        ))
        .foreign_key(
            ForeignKey::create()
                .name("notification_relay_item_tenant_id_person_id_fkey")
                .from(
                    NotificationRelayItem::Table,
                    (
                        NotificationRelayItem::TenantId,
                        NotificationRelayItem::PersonId,
                    ),
                )
                .to(SpacePerson::Table, (SpacePerson::TenantId, SpacePerson::Id))
                .on_delete(ForeignKeyAction::NoAction),
        )
        .to_owned()
}

fn digest_setting_table() -> TableCreateStatement {
    Table::create()
        .table(DigestSetting::Table)
        .col(uuid(DigestSetting::AccountId))
        .col(text(DigestSetting::Frequency))
        .col(small_integer(DigestSetting::Hour))
        .col(boolean(DigestSetting::SkipQuiet))
        .col(timestamp_with_time_zone_null(DigestSetting::NextSlotAt))
        .col(json_binary_null(DigestSetting::Fanout))
        .col(json_binary_null(DigestSetting::Progress))
        .col(timestamp_with_time_zone(DigestSetting::UpdatedAt))
        .primary_key(
            Index::create()
                .name("digest_setting_pkey")
                .col(DigestSetting::AccountId),
        )
        .check((
            "digest_setting_frequency_check",
            Expr::col(DigestSetting::Frequency).is_in(["daily", "off", "weekly"]),
        ))
        .check((
            "digest_setting_hour_check",
            integer_range_check(DigestSetting::Hour, 0, 23),
        ))
        .to_owned()
}

fn notification_generation_table() -> TableCreateStatement {
    Table::create()
        .table(NotificationGeneration::Table)
        .col(integer(NotificationGeneration::Generation))
        .col(text(NotificationGeneration::Consumer))
        .col(text(NotificationGeneration::State))
        .col(timestamp_with_time_zone(NotificationGeneration::CreatedAt))
        .col(timestamp_with_time_zone(NotificationGeneration::UpdatedAt))
        .col(timestamp_with_time_zone_null(
            NotificationGeneration::SwitchedAt,
        ))
        .primary_key(
            Index::create()
                .name("notification_generation_pkey")
                .col(NotificationGeneration::Generation),
        )
        .check((
            "notification_generation_generation_check",
            Expr::col(NotificationGeneration::Generation).gte(1),
        ))
        .check((
            "notification_generation_state_check",
            Expr::col(NotificationGeneration::State).is_in(["active", "building", "retired"]),
        ))
        .to_owned()
}

async fn seed_generation(manager: &SchemaManager<'_>) -> Result<(), DbErr> {
    // `Expr::current_timestamp()` stores SQLite text that the timestamp reads refuse.
    let now = Utc::now().fixed_offset();
    let mut insert = Query::insert();
    insert
        .into_table(NotificationGeneration::Table)
        .columns([
            NotificationGeneration::Generation,
            NotificationGeneration::Consumer,
            NotificationGeneration::State,
            NotificationGeneration::CreatedAt,
            NotificationGeneration::UpdatedAt,
        ])
        .values([
            1.into(),
            "notifications".into(),
            "active".into(),
            now.into(),
            now.into(),
        ])
        .map_err(|error| DbErr::Custom(error.to_string()))?;
    manager.get_connection().execute(&insert).await?;
    Ok(())
}

fn bounded_text_check(column: impl IntoColumnRef, max: i32, backend: DbBackend) -> Expr {
    let value = Expr::col(column);
    let length = Func::char_length(value.clone()).lte(max);
    if backend == DbBackend::Sqlite {
        // SQLite's length() stops at the first NUL in text.
        let nul = Func::cust(Alias::new("char")).arg(0);
        length.and(Func::cust(Alias::new("instr")).arg(value).arg(nul).eq(0))
    } else {
        length
    }
}

fn dotted_key_check(column: impl IntoColumnRef) -> Expr {
    let key = Expr::col(column);
    key_format_check(key.clone()).and(key.like("%.%"))
}

fn integer_range_check(column: impl IntoColumnRef, min: i32, max: i32) -> Expr {
    let value = Expr::col(column);
    // SQLite's integer affinity also accepts fractional values and wider integers.
    value
        .clone()
        .between(min, max)
        .and(value.clone().eq(value.cast_as(Alias::new("integer"))))
}

fn code_key_check(key: Expr) -> Expr {
    Func::char_length(key.clone())
        .lte(64)
        .and(key_format_check(key.clone()))
        .and(key.not_like("%.%"))
}

fn code_length_check(column: impl IntoColumnRef) -> Expr {
    const MIN_CODE_LENGTH: i32 = 7;
    const MAX_CODE_LENGTH: i32 = 11;

    Func::char_length(Expr::col(column)).between(MIN_CODE_LENGTH, MAX_CODE_LENGTH)
}

fn key_format_check(key: Expr) -> Expr {
    const LETTERS: &str = "abcdefghijklmnopqrstuvwxyz";
    const DIGITS_AND_UNDERSCORE: &str = "0123456789_";

    let first = Func::cust(Alias::new("substr"))
        .arg(key.clone())
        .arg(1)
        .arg(1);
    let normalized = replace_characters(key.clone(), DIGITS_AND_UNDERSCORE, "0");
    let remainder = replace_characters(normalized.clone(), LETTERS, "");
    let remainder = replace_characters(remainder, ".0", "");

    Func::char_length(key.clone())
        .between(3, 128)
        .and(first.is_in(LETTERS.chars().map(|letter| letter.to_string())))
        .and(remainder.eq(""))
        .and(key.clone().not_like("%..%"))
        .and(key.not_like("%."))
        .and(normalized.not_like("%.0%"))
}

fn replace_characters(input: Expr, characters: &str, replacement: &str) -> Expr {
    characters.chars().fold(input, |input, character| {
        Func::cust(Alias::new("replace"))
            .arg(input)
            .arg(character.to_string())
            .arg(replacement)
            .into()
    })
}

#[derive(DeriveIden)]
enum DigestSetting {
    AccountId,
    Fanout,
    Frequency,
    Hour,
    NextSlotAt,
    Progress,
    SkipQuiet,
    Table,
    UpdatedAt,
}

#[derive(DeriveIden)]
enum Notification {
    AccountId,
    AgentId,
    Code,
    CreatedAt,
    EventId,
    Fields,
    Generation,
    Id,
    Kind,
    ObjectRefs,
    OccurredAt,
    OutermostId,
    PersonId,
    RecordId,
    SpaceId,
    Table,
    TenantId,
    TypeKey,
}

#[derive(DeriveIden)]
enum NotificationBatchWindow {
    AccountId,
    AgentId,
    Count,
    EventId,
    HourStartedAt,
    Id,
    PersonId,
    Table,
    TenantId,
}

#[derive(DeriveIden)]
enum NotificationCode {
    AccountId,
    AwaitingDisappearance,
    Code,
    HeldUntil,
    NotificationId,
    Table,
}

#[derive(DeriveIden)]
enum NotificationCodeLength {
    AccountId,
    Held,
    Length,
    Table,
    UpdatedAt,
}

#[derive(DeriveIden)]
enum NotificationDelivery {
    Address,
    AgentId,
    Attempts,
    BatchStartedAt,
    Class,
    CreatedAt,
    DigestPeriodStartedAt,
    DigestWindowStartedAt,
    DueAt,
    EventId,
    EventKind,
    EventSchemaVersion,
    ExpiresAt,
    Fields,
    Id,
    KeptUntil,
    Lane,
    NextAttemptAt,
    ObjectRefs,
    OutermostId,
    PersonId,
    ProviderMessage,
    ProviderStatus,
    Purpose,
    Reason,
    RecipientId,
    RecipientKind,
    RecordId,
    SlotAt,
    SourceKey,
    SpaceId,
    State,
    Table,
    TenantId,
    TypeKey,
    UpdatedAt,
}

#[derive(DeriveIden)]
enum NotificationGeneration {
    Consumer,
    CreatedAt,
    Generation,
    State,
    SwitchedAt,
    Table,
    UpdatedAt,
}

#[derive(DeriveIden)]
enum NotificationPreference {
    AccountId,
    Category,
    Choice,
    Table,
    UpdatedAt,
}

#[derive(DeriveIden)]
enum NotificationRead {
    AccountId,
    NotificationId,
    ReadAt,
    Table,
}

#[derive(DeriveIden)]
enum NotificationRelayItem {
    AccountId,
    DecidedAt,
    DeliveryId,
    EventId,
    Held,
    Id,
    KeptUntil,
    PersonId,
    RecordId,
    Table,
    TenantId,
}

#[derive(DeriveIden)]
enum SpacePerson {
    Id,
    Table,
    TenantId,
}

#[derive(DeriveIden)]
enum SpaceTenant {
    Id,
    Table,
}
