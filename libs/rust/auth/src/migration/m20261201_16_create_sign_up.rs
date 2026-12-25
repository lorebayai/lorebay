use sea_orm_migration::prelude::*;
use sea_orm_migration::schema::{
    integer, json_binary, text, text_null, timestamp_with_time_zone, timestamp_with_time_zone_null,
    uuid, uuid_null,
};

use super::identifiers::{
    Account, SetupLink, SetupLinkConfirm, SignInAttemptReceipt, SignUpAllowlist, SpacePerson,
    SpaceTenant,
};
use super::{index, length};

#[derive(DeriveMigrationName)]
pub(crate) struct Migration;

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager.create_table(sign_up_allowlist()).await?;
        manager.create_table(sign_in_attempt_receipt()).await?;
        manager
            .create_index(index(
                "sign_in_attempt_receipt_received_at_idx",
                SignInAttemptReceipt::Table,
                [SignInAttemptReceipt::ReceivedAt],
            ))
            .await?;
        manager.create_table(setup_link()).await?;
        manager
            .create_index(index(
                "setup_link_account_id_idx",
                SetupLink::Table,
                [SetupLink::AccountId],
            ))
            .await?;
        manager
            .create_index(index(
                "setup_link_email_key_idx",
                SetupLink::Table,
                [SetupLink::EmailKey],
            ))
            .await?;
        manager
            .create_index(index(
                "setup_link_expires_at_idx",
                SetupLink::Table,
                [SetupLink::ExpiresAt],
            ))
            .await?;
        manager.create_table(setup_link_confirm()).await?;
        for (name, column) in [
            (
                "setup_link_confirm_setup_link_id_idx",
                SetupLinkConfirm::SetupLinkId,
            ),
            (
                "setup_link_confirm_account_id_idx",
                SetupLinkConfirm::AccountId,
            ),
            (
                "setup_link_confirm_expires_at_idx",
                SetupLinkConfirm::ExpiresAt,
            ),
            (
                "setup_link_confirm_tenant_id_idx",
                SetupLinkConfirm::TenantId,
            ),
        ] {
            manager
                .create_index(index(name, SetupLinkConfirm::Table, [column]))
                .await?;
        }
        Ok(())
    }
}

fn sign_up_allowlist() -> TableCreateStatement {
    Table::create()
        .table(SignUpAllowlist::Table)
        .col(text(SignUpAllowlist::AddressKey))
        .col(timestamp_with_time_zone(SignUpAllowlist::CreatedAt))
        .primary_key(
            Index::create()
                .name("sign_up_allowlist_pkey")
                .col(SignUpAllowlist::AddressKey),
        )
        .check((
            "sign_up_allowlist_address_key_check",
            length(SignUpAllowlist::AddressKey).eq(64),
        ))
        .to_owned()
}

fn sign_in_attempt_receipt() -> TableCreateStatement {
    Table::create()
        .table(SignInAttemptReceipt::Table)
        .col(uuid(SignInAttemptReceipt::Key))
        .col(timestamp_with_time_zone(SignInAttemptReceipt::ReceivedAt))
        .primary_key(
            Index::create()
                .name("sign_in_attempt_receipt_pkey")
                .col(SignInAttemptReceipt::Key),
        )
        .to_owned()
}

fn setup_link() -> TableCreateStatement {
    let mut table = Table::create();
    table
        .table(SetupLink::Table)
        .col(uuid(SetupLink::Id))
        .primary_key(Index::create().name("setup_link_pkey").col(SetupLink::Id))
        .col(uuid(SetupLink::TenantId))
        .col(text(SetupLink::Role))
        .col(text_null(SetupLink::Email))
        .col(text_null(SetupLink::EmailKey))
        .col(uuid_null(SetupLink::IssuedBy))
        .col(json_binary(SetupLink::Spaces).default("[]"))
        .col(text(SetupLink::CodeHash))
        .col(integer(SetupLink::Revision))
        .col(timestamp_with_time_zone(SetupLink::ExpiresAt))
        .col(timestamp_with_time_zone_null(SetupLink::UsedAt))
        .col(uuid_null(SetupLink::SignedUpAccountId))
        .col(uuid_null(SetupLink::AccountId))
        .col(timestamp_with_time_zone(SetupLink::CreatedAt))
        .col(timestamp_with_time_zone(SetupLink::UpdatedAt))
        .check((
            "setup_link_role_check",
            Expr::col(SetupLink::Role).is_in(["admin", "member"]),
        ))
        .check((
            "setup_link_code_hash_check",
            length(SetupLink::CodeHash).eq(64),
        ))
        .check((
            "setup_link_revision_check",
            Expr::col(SetupLink::Revision).gte(1),
        ))
        .check((
            "setup_link_email_email_key_check",
            Expr::col(SetupLink::Email)
                .is_null()
                .eq(Expr::col(SetupLink::EmailKey).is_null()),
        ))
        .check((
            "setup_link_email_key_check",
            Expr::col(SetupLink::EmailKey)
                .is_null()
                .or(length(SetupLink::EmailKey).eq(64)),
        ))
        .check((
            "setup_link_account_id_email_signed_up_account_id_check",
            Expr::col(SetupLink::AccountId)
                .is_null()
                .or(Expr::col(SetupLink::Email)
                    .is_null()
                    .and(Expr::col(SetupLink::SignedUpAccountId).is_null())),
        ));
    add_setup_link_keys(&mut table);
    table
}

fn add_setup_link_keys(table: &mut TableCreateStatement) {
    table
        .index(
            Index::create()
                .name("setup_link_code_hash_key")
                .unique()
                .col(SetupLink::CodeHash),
        )
        .index(
            Index::create()
                .name("setup_link_tenant_id_id_key")
                .unique()
                .col(SetupLink::TenantId)
                .col(SetupLink::Id),
        )
        .index(
            Index::create()
                .name("setup_link_tenant_id_email_key_key")
                .unique()
                .col(SetupLink::TenantId)
                .col(SetupLink::EmailKey),
        )
        .foreign_key(
            ForeignKey::create()
                .name("setup_link_account_id_fkey")
                .from(SetupLink::Table, SetupLink::AccountId)
                .to(Account::Table, Account::Id),
        )
        .foreign_key(
            ForeignKey::create()
                .name("setup_link_tenant_id_fkey")
                .from(SetupLink::Table, SetupLink::TenantId)
                .to(SpaceTenant::Table, SpaceTenant::Id),
        )
        .foreign_key(
            ForeignKey::create()
                .name("setup_link_tenant_id_issued_by_fkey")
                .from(SetupLink::Table, (SetupLink::TenantId, SetupLink::IssuedBy))
                .to(SpacePerson::Table, (SpacePerson::TenantId, SpacePerson::Id))
                .on_delete(ForeignKeyAction::NoAction),
        );
}

fn setup_link_confirm() -> TableCreateStatement {
    Table::create()
        .table(SetupLinkConfirm::Table)
        .col(uuid(SetupLinkConfirm::Id))
        .primary_key(
            Index::create()
                .name("setup_link_confirm_pkey")
                .col(SetupLinkConfirm::Id),
        )
        .col(uuid(SetupLinkConfirm::TenantId))
        .col(uuid(SetupLinkConfirm::SetupLinkId))
        .col(uuid(SetupLinkConfirm::AccountId))
        .col(text(SetupLinkConfirm::CodeHash))
        .col(timestamp_with_time_zone(SetupLinkConfirm::ExpiresAt))
        .col(timestamp_with_time_zone_null(SetupLinkConfirm::UsedAt))
        .col(timestamp_with_time_zone(SetupLinkConfirm::CreatedAt))
        .col(timestamp_with_time_zone(SetupLinkConfirm::UpdatedAt))
        .index(
            Index::create()
                .name("setup_link_confirm_code_hash_key")
                .unique()
                .col(SetupLinkConfirm::CodeHash),
        )
        .check((
            "setup_link_confirm_code_hash_check",
            length(SetupLinkConfirm::CodeHash).eq(64),
        ))
        .foreign_key(
            ForeignKey::create()
                .name("setup_link_confirm_tenant_id_fkey")
                .from(SetupLinkConfirm::Table, SetupLinkConfirm::TenantId)
                .to(SpaceTenant::Table, SpaceTenant::Id),
        )
        .foreign_key(
            ForeignKey::create()
                .name("setup_link_confirm_tenant_id_setup_link_id_fkey")
                .from(
                    SetupLinkConfirm::Table,
                    (SetupLinkConfirm::TenantId, SetupLinkConfirm::SetupLinkId),
                )
                .to(SetupLink::Table, (SetupLink::TenantId, SetupLink::Id)),
        )
        .foreign_key(
            ForeignKey::create()
                .name("setup_link_confirm_account_id_fkey")
                .from(SetupLinkConfirm::Table, SetupLinkConfirm::AccountId)
                .to(Account::Table, Account::Id),
        )
        .to_owned()
}
