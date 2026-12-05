use sea_orm_migration::prelude::*;
use sea_orm_migration::schema::{
    big_integer, text, text_uniq, timestamp_with_time_zone, timestamp_with_time_zone_null, uuid,
    uuid_null, uuid_uniq,
};

use super::identifiers::*;

#[derive(DeriveMigrationName)]
pub(crate) struct Migration;

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager.create_table(person_sign_in()).await?;
        manager.create_table(device_sign_in_request()).await?;
        Ok(())
    }
}

fn person_sign_in() -> TableCreateStatement {
    Table::create()
        .table(PersonSignIn::Table)
        .col(uuid(PersonSignIn::Id).primary_key())
        .col(uuid(PersonSignIn::AccountId))
        .col(uuid_uniq(PersonSignIn::RandomId))
        .col(text_uniq(PersonSignIn::RefreshTokenHash))
        .col(timestamp_with_time_zone(PersonSignIn::CreatedAt))
        .col(timestamp_with_time_zone(PersonSignIn::ExpiresAt))
        .foreign_key(
            ForeignKey::create()
                .from(PersonSignIn::Table, PersonSignIn::AccountId)
                .to(SpacePerson::Table, SpacePerson::Id),
        )
        .to_owned()
}

fn device_sign_in_request() -> TableCreateStatement {
    Table::create()
        .table(DeviceSignInRequest::Table)
        .col(uuid(DeviceSignInRequest::Id).primary_key())
        .col(text_uniq(DeviceSignInRequest::DeviceCodeHash))
        .col(text_uniq(DeviceSignInRequest::UserCodeHash))
        .col(text(DeviceSignInRequest::Status))
        .col(uuid_null(DeviceSignInRequest::AccountId))
        .col(timestamp_with_time_zone(DeviceSignInRequest::CreatedAt))
        .col(timestamp_with_time_zone(DeviceSignInRequest::ExpiresAt))
        .col(big_integer(DeviceSignInRequest::PollIntervalSeconds))
        .col(timestamp_with_time_zone_null(
            DeviceSignInRequest::LastPolledAt,
        ))
        .check(Expr::col(DeviceSignInRequest::Status).is_in(["pending", "approved", "declined"]))
        .foreign_key(
            ForeignKey::create()
                .from(DeviceSignInRequest::Table, DeviceSignInRequest::AccountId)
                .to(SpacePerson::Table, SpacePerson::Id),
        )
        .to_owned()
}
