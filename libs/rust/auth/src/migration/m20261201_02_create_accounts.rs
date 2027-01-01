use lorebay_types::INDEXED_LINE_CEILING;
use sea_orm_migration::prelude::Table as TableBuilder;
use sea_orm_migration::prelude::*;
use sea_orm_migration::schema::{
    big_integer, boolean, json_binary, text, text_null, text_uniq, timestamp_with_time_zone,
    timestamp_with_time_zone_null, uuid, uuid_null,
};

use crate::fresh_sign_in::MAX_CHALLENGE_BYTES;

use super::identifiers::*;
use super::{index, length};

#[derive(DeriveMigrationName)]
pub(crate) struct Migration;

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager.create_table(account()).await?;
        manager
            .create_index(index("account_email_idx", Account::Table, [Account::Email]))
            .await?;
        manager.create_table(account_password()).await?;
        create_account_link_table(manager).await?;
        create_previous_email_table(manager).await?;
        create_email_change_table(manager).await?;
        manager.create_table(account_change()).await?;
        manager.create_table(account_deletion()).await?;
        manager.create_table(account_identity()).await?;
        manager.create_table(account_person()).await?;
        manager.create_table(person_sign_in()).await?;
        create_personal_token_table(manager).await?;
        manager
            .create_index(index(
                "person_sign_in_tenant_id_idx",
                PersonSignIn::Table,
                [PersonSignIn::TenantId],
            ))
            .await?;
        manager
            .create_index(index(
                "person_sign_in_last_used_at_idx",
                PersonSignIn::Table,
                [PersonSignIn::LastUsedAt],
            ))
            .await?;
        manager
            .create_index(index(
                "person_sign_in_ended_at_idx",
                PersonSignIn::Table,
                [PersonSignIn::EndedAt],
            ))
            .await?;
        manager.create_table(device_sign_in_request()).await?;
        manager.create_table(session()).await?;
        create_session_indexes(manager).await?;
        manager.create_table(device()).await?;
        manager
            .create_index(index(
                "device_last_signed_in_at_idx",
                Device::Table,
                [Device::LastSignedInAt],
            ))
            .await?;
        Ok(())
    }
}

async fn create_session_indexes(manager: &SchemaManager<'_>) -> Result<(), DbErr> {
    manager
        .create_index(
            index(
                "session_account_id_outside_session_key",
                Session::Table,
                [Session::AccountId, Session::OutsideSession],
            )
            .unique()
            .to_owned(),
        )
        .await?;
    manager
        .create_index(index(
            "session_last_used_at_idx",
            Session::Table,
            [Session::LastUsedAt],
        ))
        .await?;
    manager
        .create_index(index(
            "session_ended_at_idx",
            Session::Table,
            [Session::EndedAt],
        ))
        .await?;
    manager
        .create_index(
            index(
                "session_fresh_challenge_hash_key",
                Session::Table,
                [Session::FreshChallengeHash],
            )
            .unique()
            .to_owned(),
        )
        .await
}

fn account_password() -> TableCreateStatement {
    Table::create()
        .table(AccountPassword::Table)
        .col(uuid(AccountPassword::AccountId))
        .primary_key(
            Index::create()
                .name("account_password_pkey")
                .col(AccountPassword::AccountId),
        )
        .col(text(AccountPassword::PasswordHash))
        .col(timestamp_with_time_zone(AccountPassword::SetAt))
        .foreign_key(
            ForeignKey::create()
                .name("account_password_account_id_fkey")
                .from(AccountPassword::Table, AccountPassword::AccountId)
                .to(Account::Table, Account::Id),
        )
        .to_owned()
}

async fn create_previous_email_table(manager: &SchemaManager<'_>) -> Result<(), DbErr> {
    let table = Table::create()
        .table(AccountPreviousEmail::Table)
        .col(uuid(AccountPreviousEmail::EventId))
        .primary_key(
            Index::create()
                .name("account_previous_email_pkey")
                .col(AccountPreviousEmail::EventId),
        )
        .col(uuid(AccountPreviousEmail::AccountId))
        .col(big_integer(AccountPreviousEmail::EventXid))
        .col(big_integer(AccountPreviousEmail::EventSeq))
        .col(text(AccountPreviousEmail::Address))
        .col(timestamp_with_time_zone(AccountPreviousEmail::CreatedAt))
        .check((
            "account_previous_email_address_check",
            length(AccountPreviousEmail::Address).between(1, 254),
        ))
        .foreign_key(
            ForeignKey::create()
                .name("account_previous_email_account_id_fkey")
                .from(AccountPreviousEmail::Table, AccountPreviousEmail::AccountId)
                .to(Account::Table, Account::Id),
        )
        .to_owned();
    manager.create_table(table).await?;
    manager
        .create_index(index(
            "account_previous_email_account_id_idx",
            AccountPreviousEmail::Table,
            [AccountPreviousEmail::AccountId],
        ))
        .await
}

async fn create_email_change_table(manager: &SchemaManager<'_>) -> Result<(), DbErr> {
    let table = Table::create()
        .table(AccountEmailChange::Table)
        .col(uuid(AccountEmailChange::Id))
        .primary_key(
            Index::create()
                .name("account_email_change_pkey")
                .col(AccountEmailChange::Id),
        )
        .col(uuid(AccountEmailChange::AccountId))
        .col(text(AccountEmailChange::NewAddress))
        .col(json_binary(AccountEmailChange::Addresses))
        .col(timestamp_with_time_zone(AccountEmailChange::StartedAt))
        .col(timestamp_with_time_zone(AccountEmailChange::ExpiresAt))
        .index(
            Index::create()
                .name("account_email_change_account_id_key")
                .unique()
                .col(AccountEmailChange::AccountId),
        )
        .check((
            "account_email_change_new_address_check",
            length(AccountEmailChange::NewAddress).between(1, 254),
        ))
        .foreign_key(
            ForeignKey::create()
                .name("account_email_change_account_id_fkey")
                .from(AccountEmailChange::Table, AccountEmailChange::AccountId)
                .to(Account::Table, Account::Id),
        )
        .to_owned();
    manager.create_table(table).await?;
    manager
        .create_index(index(
            "account_email_change_expires_at_idx",
            AccountEmailChange::Table,
            [AccountEmailChange::ExpiresAt],
        ))
        .await
}

const PERSON_SIGN_IN_END_REASONS: [&str; 9] = [
    "signed_out",
    "signed_out_elsewhere",
    "recovered",
    "refresh_reused",
    "unused",
    "removed",
    "expired",
    "reset",
    "restored",
];

fn person_sign_in() -> TableCreateStatement {
    Table::create()
        .table(PersonSignIn::Table)
        .col(uuid(PersonSignIn::Id).primary_key())
        .col(uuid(PersonSignIn::AccountId))
        .col(uuid(PersonSignIn::TenantId))
        .col(uuid(PersonSignIn::PersonId))
        .col(text(PersonSignIn::DeviceName))
        .col(text_uniq(PersonSignIn::RefreshTokenHash))
        .col(timestamp_with_time_zone(PersonSignIn::CreatedAt))
        .col(timestamp_with_time_zone(PersonSignIn::LastUsedAt))
        .col(timestamp_with_time_zone(PersonSignIn::ExpiresAt))
        .col(timestamp_with_time_zone_null(PersonSignIn::EndedAt))
        .col(text_null(PersonSignIn::EndReason))
        .col(text_null(PersonSignIn::FreshChallenge))
        .check((
            "person_sign_in_device_name_check",
            length(PersonSignIn::DeviceName).between(1, INDEXED_LINE_CEILING),
        ))
        .check((
            "person_sign_in_fresh_challenge_check",
            length(PersonSignIn::FreshChallenge).between(1, MAX_CHALLENGE_BYTES as u64),
        ))
        .check((
            "person_sign_in_ended_at_end_reason_check",
            Expr::col(PersonSignIn::EndedAt)
                .is_null()
                .eq(Expr::col(PersonSignIn::EndReason).is_null()),
        ))
        .check((
            "person_sign_in_end_reason_check",
            Expr::col(PersonSignIn::EndReason)
                .is_null()
                .or(Expr::col(PersonSignIn::EndReason).is_in(PERSON_SIGN_IN_END_REASONS)),
        ))
        .foreign_key(
            ForeignKey::create()
                .name("person_sign_in_account_id_fkey")
                .from(PersonSignIn::Table, PersonSignIn::AccountId)
                .to(Account::Table, Account::Id),
        )
        .foreign_key(
            ForeignKey::create()
                .name("person_sign_in_tenant_id_person_id_fkey")
                .from(
                    PersonSignIn::Table,
                    (PersonSignIn::TenantId, PersonSignIn::PersonId),
                )
                .to(SpacePerson::Table, (SpacePerson::TenantId, SpacePerson::Id))
                .on_delete(ForeignKeyAction::NoAction),
        )
        .foreign_key(
            ForeignKey::create()
                .name("person_sign_in_person_id_fkey")
                .from(PersonSignIn::Table, PersonSignIn::PersonId)
                .to(AccountPerson::Table, AccountPerson::PersonId),
        )
        .to_owned()
}

fn device_sign_in_request() -> TableCreateStatement {
    Table::create()
        .table(DeviceSignInRequest::Table)
        .col(uuid(DeviceSignInRequest::Id).primary_key())
        .col(text_uniq(DeviceSignInRequest::DeviceCodeHash))
        .col(text_uniq(DeviceSignInRequest::UserCodeHash))
        .col(text(DeviceSignInRequest::DeviceName))
        .col(text(DeviceSignInRequest::Status))
        .col(uuid_null(DeviceSignInRequest::AccountId))
        .col(uuid_null(DeviceSignInRequest::TenantId))
        .col(timestamp_with_time_zone(DeviceSignInRequest::CreatedAt))
        .col(timestamp_with_time_zone(DeviceSignInRequest::ExpiresAt))
        .col(big_integer(DeviceSignInRequest::PollIntervalSeconds))
        .col(timestamp_with_time_zone_null(
            DeviceSignInRequest::LastPolledAt,
        ))
        .col(text_null(DeviceSignInRequest::FreshChallenge))
        .check((
            "device_sign_in_request_device_name_check",
            length(DeviceSignInRequest::DeviceName).between(1, INDEXED_LINE_CEILING),
        ))
        .check((
            "device_sign_in_request_fresh_challenge_check",
            length(DeviceSignInRequest::FreshChallenge).between(1, MAX_CHALLENGE_BYTES as u64),
        ))
        .check(
            Expr::col(DeviceSignInRequest::Status)
                .is_in(["pending", "approved", "declined", "used"]),
        )
        .check((
            "device_sign_in_request_account_id_tenant_id_check",
            Expr::col(DeviceSignInRequest::AccountId)
                .is_null()
                .eq(Expr::col(DeviceSignInRequest::TenantId).is_null()),
        ))
        .foreign_key(
            ForeignKey::create()
                .from(DeviceSignInRequest::Table, DeviceSignInRequest::AccountId)
                .to(Account::Table, Account::Id),
        )
        .foreign_key(
            ForeignKey::create()
                .name("device_sign_in_request_tenant_id_fkey")
                .from(DeviceSignInRequest::Table, DeviceSignInRequest::TenantId)
                .to(SpaceTenant::Table, SpaceTenant::Id),
        )
        .to_owned()
}

fn account() -> TableCreateStatement {
    let mut table = Table::create()
        .table(Account::Table)
        .col(uuid(Account::Id))
        .primary_key(Index::create().name("account_pkey").col(Account::Id))
        .col(uuid(Account::NamespaceTenantId))
        .col(uuid_null(Account::AddingTenantId))
        .col(text(Account::Name))
        .col(text_null(Account::Email))
        .col(text_null(Account::EmailKey))
        .col(timestamp_with_time_zone_null(Account::EmailVerifiedAt))
        .col(uuid_null(Account::HostedChangeClaimId))
        .col(timestamp_with_time_zone_null(
            Account::HostedChangeClaimExpiresAt,
        ))
        .col(timestamp_with_time_zone_null(Account::UsernameConfirmedAt))
        .col(text(Account::TimeZone))
        .col(text_null(Account::Language))
        .col(text_null(Account::LanguageDetected))
        .col(uuid_null(Account::PhotoObjectId))
        .col(boolean(Account::SignedInBefore))
        .col(timestamp_with_time_zone_null(Account::SignedOutBefore))
        .col(timestamp_with_time_zone_null(Account::StoppedAt))
        .col(timestamp_with_time_zone_null(Account::RestartedAt))
        .col(big_integer(Account::DisplayRevision).default(0))
        .col(timestamp_with_time_zone(Account::CreatedAt))
        .col(timestamp_with_time_zone(Account::UpdatedAt))
        .index(
            Index::create()
                .name("account_namespace_tenant_id_key")
                .unique()
                .col(Account::NamespaceTenantId),
        )
        .index(
            Index::create()
                .name("account_email_key_key")
                .unique()
                .col(Account::EmailKey),
        )
        .foreign_key(
            ForeignKey::create()
                .name("account_namespace_tenant_id_fkey")
                .from(Account::Table, Account::NamespaceTenantId)
                .to(SpaceTenant::Table, SpaceTenant::Id),
        )
        .to_owned();
    add_account_checks(&mut table);
    table
}

fn account_change() -> TableCreateStatement {
    Table::create()
        .table(AccountChange::Table)
        .col(uuid(AccountChange::Id))
        .primary_key(
            Index::create()
                .name("account_change_pkey")
                .col(AccountChange::Id),
        )
        .col(uuid(AccountChange::AccountId))
        .col(text(AccountChange::Kind))
        .col(big_integer(AccountChange::Revision))
        .col(uuid_null(AccountChange::FinishedTenantId))
        .col(uuid_null(AccountChange::OperatorActId))
        .col(text_null(AccountChange::ReleaseSlug))
        .check((
            "account_change_release_slug_check",
            Expr::col(AccountChange::ReleaseSlug)
                .is_null()
                .or(length(AccountChange::ReleaseSlug).between(1, 63)),
        ))
        .col(timestamp_with_time_zone(AccountChange::CreatedAt))
        .col(timestamp_with_time_zone(AccountChange::UpdatedAt))
        .index(
            Index::create()
                .name("account_change_account_id_kind_key")
                .unique()
                .col(AccountChange::AccountId)
                .col(AccountChange::Kind),
        )
        .check((
            "account_change_kind_check",
            Expr::col(AccountChange::Kind).is_in(["deletion", "profile"]),
        ))
        .foreign_key(
            ForeignKey::create()
                .name("account_change_finished_tenant_id_fkey")
                .from(AccountChange::Table, AccountChange::FinishedTenantId)
                .to(SpaceTenant::Table, SpaceTenant::Id),
        )
        .to_owned()
}

fn account_deletion() -> TableCreateStatement {
    Table::create()
        .table(AccountDeletion::Table)
        .col(uuid(AccountDeletion::AccountChangeId))
        .col(text(AccountDeletion::Issuer))
        .col(text(AccountDeletion::Subject))
        .col(timestamp_with_time_zone(AccountDeletion::CreatedAt))
        .primary_key(
            Index::create()
                .name("account_deletion_pkey")
                .col(AccountDeletion::AccountChangeId)
                .col(AccountDeletion::Issuer)
                .col(AccountDeletion::Subject),
        )
        .foreign_key(
            ForeignKey::create()
                .name("account_deletion_account_change_id_fkey")
                .from(AccountDeletion::Table, AccountDeletion::AccountChangeId)
                .to(AccountChange::Table, AccountChange::Id),
        )
        .to_owned()
}

fn account_identity() -> TableCreateStatement {
    Table::create()
        .table(AccountIdentity::Table)
        .col(uuid(AccountIdentity::AccountId))
        .col(text(AccountIdentity::Issuer))
        .col(text(AccountIdentity::Subject))
        .col(timestamp_with_time_zone(AccountIdentity::LinkedAt))
        .col(uuid(AccountIdentity::Id))
        .col(text_null(AccountIdentity::Provider))
        .col(text_null(AccountIdentity::Address))
        .primary_key(
            Index::create()
                .name("account_identity_pkey")
                .col(AccountIdentity::Issuer)
                .col(AccountIdentity::Subject),
        )
        .index(
            Index::create()
                .name("account_identity_id_key")
                .unique()
                .col(AccountIdentity::Id),
        )
        .check((
            "account_identity_provider_address_check",
            Expr::col(AccountIdentity::Provider)
                .is_null()
                .eq(Expr::col(AccountIdentity::Address).is_null()),
        ))
        .check((
            "account_identity_address_check",
            Expr::col(AccountIdentity::Address)
                .is_null()
                .or(length(AccountIdentity::Address).between(1, 254)),
        ))
        .check((
            "account_identity_provider_check",
            Expr::col(AccountIdentity::Provider)
                .is_null()
                .or(length(AccountIdentity::Provider).between(1, 64)),
        ))
        .foreign_key(
            ForeignKey::create()
                .name("account_identity_account_id_fkey")
                .from(AccountIdentity::Table, AccountIdentity::AccountId)
                .to(Account::Table, Account::Id),
        )
        .to_owned()
}

fn account_person() -> TableCreateStatement {
    Table::create()
        .table(AccountPerson::Table)
        .col(uuid(AccountPerson::AccountId))
        .col(uuid(AccountPerson::TenantId))
        .col(uuid(AccountPerson::PersonId))
        .col(text_null(AccountPerson::Role))
        .primary_key(
            Index::create()
                .name("account_person_pkey")
                .col(AccountPerson::AccountId)
                .col(AccountPerson::TenantId),
        )
        .index(
            Index::create()
                .name("account_person_person_id_key")
                .unique()
                .col(AccountPerson::PersonId),
        )
        .check((
            "account_person_role_check",
            Expr::col(AccountPerson::Role).is_in(["admin", "member"]),
        ))
        // No key to `space_person`: the link outlives a deleted org's person.
        .foreign_key(
            ForeignKey::create()
                .name("account_person_account_id_fkey")
                .from(AccountPerson::Table, AccountPerson::AccountId)
                .to(Account::Table, Account::Id),
        )
        .to_owned()
}

fn session() -> TableCreateStatement {
    let mut table = Table::create();
    table
        .table(Session::Table)
        .col(uuid(Session::Id))
        .primary_key(Index::create().name("session_pkey").col(Session::Id))
        .col(uuid(Session::AccountId))
        .col(text(Session::Method))
        .col(text(Session::DeviceHash))
        .col(boolean(Session::NewDevice))
        .col(timestamp_with_time_zone(Session::SignedInAt))
        .col(timestamp_with_time_zone(Session::LastUsedAt))
        .col(timestamp_with_time_zone_null(Session::EndedAt))
        .col(text_null(Session::EndReason))
        .col(timestamp_with_time_zone_null(Session::SecondStepPassedAt))
        .col(text_null(Session::OutsideSession))
        .col(timestamp_with_time_zone_null(Session::QualifyingSignedInAt))
        .col(text_null(Session::QualifyingMethod))
        .col(timestamp_with_time_zone_null(Session::ProvedAt))
        .col(text_null(Session::ProvedMethod))
        .col(text_null(Session::FreshChallenge))
        .col(text_null(Session::FreshChallengeHash))
        .col(text_null(Session::RefreshTokenHash))
        .col(text_null(Session::RecoveryHash))
        .col(timestamp_with_time_zone_null(Session::RecoveryExpiresAt))
        .col(uuid_null(Session::RecoveryKey))
        .col(text_null(Session::RequestLink))
        .index(
            Index::create()
                .name("session_refresh_token_hash_key")
                .unique()
                .col(Session::RefreshTokenHash),
        )
        .foreign_key(
            ForeignKey::create()
                .name("session_account_id_fkey")
                .from(Session::Table, Session::AccountId)
                .to(Account::Table, Account::Id),
        );
    add_session_checks(&mut table);
    add_recovery_checks(&mut table);
    table
}

fn add_account_checks(table: &mut TableCreateStatement) {
    table
        .check((
            "account_email_check",
            Expr::col(Account::Email)
                .is_null()
                .or(length(Account::Email).between(1, 254)),
        ))
        .check((
            "account_hosted_change_claim_check",
            Expr::col(Account::HostedChangeClaimId)
                .is_null()
                .eq(Expr::col(Account::HostedChangeClaimExpiresAt).is_null()),
        ))
        .check((
            "account_name_check",
            length(Account::Name).between(1, INDEXED_LINE_CEILING),
        ));
}

fn add_recovery_checks(table: &mut TableCreateStatement) {
    table
        .check((
            "session_recovery_hash_check",
            Expr::col(Session::RecoveryHash)
                .is_null()
                .or(Expr::col(Session::RecoveryExpiresAt).is_not_null()),
        ))
        .check((
            "session_recovery_key_check",
            Expr::col(Session::RecoveryKey)
                .is_null()
                .or(Expr::col(Session::RecoveryHash).is_not_null()),
        ));
}

fn add_session_checks(table: &mut TableCreateStatement) {
    table
        .check((
            "session_method_check",
            length(Session::Method).between(1, 64),
        ))
        .check((
            "session_qualifying_method_check",
            length(Session::QualifyingMethod).between(1, 64),
        ))
        .check((
            "session_proved_method_check",
            length(Session::ProvedMethod).between(1, 64),
        ))
        .check((
            "session_proved_pair_check",
            Expr::col(Session::ProvedAt)
                .is_null()
                .eq(Expr::col(Session::ProvedMethod).is_null()),
        ))
        .check((
            "session_request_link_check",
            Expr::col(Session::RequestLink)
                .is_null()
                .or(length(Session::RequestLink).eq(8)),
        ))
        .check((
            "session_qualifying_pair_check",
            Expr::col(Session::QualifyingSignedInAt)
                .is_null()
                .eq(Expr::col(Session::QualifyingMethod).is_null()),
        ))
        .check((
            "session_ended_at_end_reason_check",
            Expr::col(Session::EndedAt)
                .is_null()
                .eq(Expr::col(Session::EndReason).is_null()),
        ))
        .check((
            "session_end_reason_check",
            Expr::col(Session::EndReason)
                .is_null()
                .or(Expr::col(Session::EndReason).is_in([
                    "signed_out",
                    "signed_out_elsewhere",
                    "refresh_reused",
                    "account_deleted",
                    "unused",
                    "password_changed",
                    "recovered",
                    "reset",
                    "restored",
                    "identity_unlinked",
                    "passkey_removed",
                    "second_step",
                    "account_stopped",
                ])),
        ));
    add_session_challenge_checks(table);
}

fn add_session_challenge_checks(table: &mut TableCreateStatement) {
    table
        .check((
            "session_fresh_challenge_check",
            length(Session::FreshChallenge).between(1, MAX_CHALLENGE_BYTES as u64),
        ))
        .check((
            "session_fresh_challenge_hash_check",
            length(Session::FreshChallengeHash).eq(64),
        ))
        .check((
            "session_fresh_challenge_pair_check",
            Expr::col(Session::FreshChallenge)
                .is_null()
                .eq(Expr::col(Session::FreshChallengeHash).is_null()),
        ));
}

fn device() -> TableCreateStatement {
    Table::create()
        .table(Device::Table)
        .col(uuid(Device::AccountId))
        .col(text(Device::DeviceHash))
        .col(text_null(Device::Browser))
        .col(text_null(Device::System))
        .col(timestamp_with_time_zone(Device::FirstSignedInAt))
        .col(timestamp_with_time_zone(Device::LastSignedInAt))
        .primary_key(
            Index::create()
                .name("device_pkey")
                .col(Device::AccountId)
                .col(Device::DeviceHash),
        )
        .check((
            "device_browser_check",
            Expr::col(Device::Browser)
                .is_null()
                .or(Expr::col(Device::Browser)
                    .is_in(["chrome", "edge", "firefox", "safari", "opera"])),
        ))
        .check((
            "device_system_check",
            Expr::col(Device::System)
                .is_null()
                .or(Expr::col(Device::System)
                    .is_in(["windows", "macos", "linux", "ios", "android", "chromeos"])),
        ))
        .foreign_key(
            ForeignKey::create()
                .name("device_account_id_fkey")
                .from(Device::Table, Device::AccountId)
                .to(Account::Table, Account::Id),
        )
        .to_owned()
}

async fn create_account_link_table(manager: &SchemaManager<'_>) -> Result<(), DbErr> {
    let mut table = Table::create();
    table
        .table(AccountLink::Table)
        .col(uuid(AccountLink::AccountId))
        .col(text(AccountLink::Purpose))
        .col(text_null(AccountLink::CodeHash))
        .col(text_null(AccountLink::SignUpHash))
        .col(text_null(AccountLink::NewAddress))
        .col(timestamp_with_time_zone(AccountLink::ExpiresAt))
        .col(timestamp_with_time_zone(AccountLink::CreatedAt))
        .col(timestamp_with_time_zone(AccountLink::UpdatedAt))
        .primary_key(
            Index::create()
                .name("account_link_pkey")
                .col(AccountLink::AccountId)
                .col(AccountLink::Purpose),
        )
        .index(
            Index::create()
                .name("account_link_code_hash_key")
                .col(AccountLink::CodeHash)
                .unique(),
        )
        .index(
            Index::create()
                .name("account_link_sign_up_hash_key")
                .col(AccountLink::SignUpHash)
                .unique(),
        )
        .foreign_key(
            ForeignKey::create()
                .name("account_link_account_id_fkey")
                .from(AccountLink::Table, AccountLink::AccountId)
                .to(Account::Table, Account::Id),
        );
    add_account_link_checks(&mut table);
    manager.create_table(table).await?;
    manager
        .create_index(index(
            "account_link_expires_at_idx",
            AccountLink::Table,
            [AccountLink::ExpiresAt],
        ))
        .await
}

fn add_account_link_checks(table: &mut TableCreateStatement) {
    table
        .check((
            "account_link_purpose_check",
            Expr::col(AccountLink::Purpose).is_in(["email_change", "recovery", "sign_up"]),
        ))
        .check((
            "account_link_new_address_check",
            Expr::col(AccountLink::Purpose)
                .eq("email_change")
                .eq(Expr::col(AccountLink::NewAddress).is_not_null())
                .and(
                    Expr::col(AccountLink::NewAddress)
                        .is_null()
                        .or(length(AccountLink::NewAddress).between(1, 254)),
                ),
        ))
        .check((
            "account_link_sign_up_hash_check",
            Expr::col(AccountLink::SignUpHash)
                .is_null()
                .or(Expr::col(AccountLink::Purpose).eq("sign_up")),
        ))
        .check((
            "account_link_code_or_receipt_check",
            Expr::col(AccountLink::CodeHash)
                .is_not_null()
                .or(Expr::col(AccountLink::Purpose)
                    .eq("sign_up")
                    .and(Expr::col(AccountLink::SignUpHash).is_not_null())),
        ));
}

async fn create_personal_token_table(manager: &SchemaManager<'_>) -> Result<(), DbErr> {
    manager.create_table(personal_token()).await?;
    manager
        .create_index(index(
            "personal_token_tenant_id_request_id_idx",
            PersonalToken::Table,
            [PersonalToken::TenantId, PersonalToken::RequestId],
        ))
        .await?;
    manager
        .create_index(index(
            "personal_token_expires_at_idx",
            PersonalToken::Table,
            [PersonalToken::ExpiresAt],
        ))
        .await?;
    Ok(())
}

fn personal_token() -> TableCreateStatement {
    use PersonalToken::*;
    let mut table = TableBuilder::create()
        .table(PersonalToken::Table)
        .col(uuid(Id).primary_key())
        .col(uuid(AccountId))
        .col(uuid(TenantId))
        .col(uuid(PersonId))
        .col(text(Name))
        .col(uuid_null(SpaceId))
        .col(text(Can))
        .col(text_uniq(SecretHash))
        .col(timestamp_with_time_zone(ExpiresAt))
        .col(timestamp_with_time_zone(LastUsedAt))
        .col(timestamp_with_time_zone_null(EndedAt))
        .col(text_null(EndState))
        .col(text_null(ReasonCode))
        .col(text_null(ReasonName))
        .col(uuid_null(RequestId))
        .col(timestamp_with_time_zone(CreatedAt))
        .col(timestamp_with_time_zone(UpdatedAt))
        .index(
            Index::create()
                .name("personal_token_account_id_tenant_id_name_key")
                .unique()
                .col(AccountId)
                .col(TenantId)
                .col(Name),
        )
        .check(("personal_token_name_check", length(Name).between(1, 64)))
        .check((
            "personal_token_can_check",
            Expr::col(Can).is_in(["read", "read-write"]),
        ))
        .check((
            "personal_token_end_state_check",
            Expr::col(EndState)
                .is_null()
                .or(Expr::col(EndState).is_in(["revoked", "stopped"])),
        ))
        .check((
            "personal_token_ended_at_check",
            Expr::col(EndedAt)
                .is_null()
                .eq(Expr::col(EndState).is_null()),
        ))
        .to_owned();
    personal_token_foreign_keys(&mut table);
    table
}

fn personal_token_foreign_keys(table: &mut TableCreateStatement) {
    use PersonalToken::*;
    table
        .foreign_key(
            ForeignKey::create()
                .name("personal_token_account_id_fkey")
                .from(PersonalToken::Table, AccountId)
                .to(Account::Table, Account::Id)
                .on_delete(ForeignKeyAction::NoAction),
        )
        .foreign_key(
            ForeignKey::create()
                .name("personal_token_tenant_id_person_id_fkey")
                .from(PersonalToken::Table, (TenantId, PersonId))
                .to(SpacePerson::Table, (SpacePerson::TenantId, SpacePerson::Id))
                .on_delete(ForeignKeyAction::NoAction),
        )
        .foreign_key(
            ForeignKey::create()
                .name("personal_token_person_id_fkey")
                .from(PersonalToken::Table, PersonId)
                .to(AccountPerson::Table, AccountPerson::PersonId)
                .on_delete(ForeignKeyAction::NoAction),
        );
}
