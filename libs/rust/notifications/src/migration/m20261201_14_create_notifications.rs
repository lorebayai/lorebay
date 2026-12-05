use sea_orm_migration::prelude::*;
use sea_orm_migration::schema::{
    boolean, integer, json_binary, small_integer, text, text_null, timestamp_with_time_zone, uuid,
    uuid_null,
};

#[derive(DeriveMigrationName)]
pub(crate) struct Migration;

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager.create_table(notification_table()).await?;
        manager.create_table(notification_read_table()).await?;
        manager.create_table(notification_code_table()).await?;
        manager
            .create_table(notification_code_length_table())
            .await?;
        manager
            .create_table(notification_preference_table())
            .await?;
        for index in [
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
        ] {
            manager.create_index(index).await?;
        }
        Ok(())
    }
}

fn notification_table() -> TableCreateStatement {
    let tenant = Expr::col(Notification::TenantId);
    let person = Expr::col(Notification::PersonId);
    let type_key = Expr::col(Notification::TypeKey);
    let kind = Expr::col(Notification::Kind);
    Table::create()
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
        .col(uuid_null(Notification::AgentId))
        .col(json_binary(Notification::Fields))
        .col(timestamp_with_time_zone(Notification::CreatedAt))
        .primary_key(
            Index::create()
                .name("notification_pkey")
                .col(Notification::Id)
                .col(Notification::Generation),
        )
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
        .to_owned()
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
    PersonId,
    SpaceId,
    Table,
    TenantId,
    TypeKey,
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
