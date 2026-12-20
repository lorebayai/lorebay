use sea_orm_migration::prelude::*;
use sea_orm_migration::schema::{
    integer, text, text_null, timestamp_with_time_zone, timestamp_with_time_zone_null, uuid,
    uuid_null,
};

use super::identifiers::{SetupLink, SignUpAllowlist, SpacePerson, SpaceTenant};
use super::{index, length};

#[derive(DeriveMigrationName)]
pub(crate) struct Migration;

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager.create_table(sign_up_allowlist()).await?;
        manager.create_table(setup_link()).await?;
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
            .await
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
        .col(text(SetupLink::CodeHash))
        .col(integer(SetupLink::Revision))
        .col(timestamp_with_time_zone(SetupLink::ExpiresAt))
        .col(timestamp_with_time_zone_null(SetupLink::UsedAt))
        .col(uuid_null(SetupLink::SignedUpAccountId))
        .col(timestamp_with_time_zone(SetupLink::CreatedAt))
        .col(timestamp_with_time_zone(SetupLink::UpdatedAt))
        .index(
            Index::create()
                .name("setup_link_code_hash_key")
                .unique()
                .col(SetupLink::CodeHash),
        )
        .index(
            Index::create()
                .name("setup_link_tenant_id_email_key_key")
                .unique()
                .col(SetupLink::TenantId)
                .col(SetupLink::EmailKey),
        )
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
        ));
    add_setup_link_foreign_keys(&mut table);
    table
}

fn add_setup_link_foreign_keys(table: &mut TableCreateStatement) {
    table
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
