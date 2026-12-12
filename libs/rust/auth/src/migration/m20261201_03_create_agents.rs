use sea_orm_migration::prelude::*;
use sea_orm_migration::schema::{
    blob, blob_null, boolean, boolean_null, text, text_null, text_uniq, timestamp_with_time_zone,
    timestamp_with_time_zone_null, uuid, uuid_null, uuid_uniq,
};

use super::identifiers::*;
use super::index;

#[derive(DeriveMigrationName)]
pub(crate) struct Migration;

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager.create_table(oauth_client()).await?;
        manager.create_table(agent_sign_in()).await?;
        manager.create_table(oauth_code()).await?;
        manager.create_table(refresh_token_history()).await?;
        manager.create_table(token_signing_key()).await?;
        manager
            .create_index(index(
                "oauth_code_oauth_client_id_idx",
                OauthCode::Table,
                [OauthCode::OauthClientId],
            ))
            .await?;
        manager
            .create_index(index(
                "refresh_token_history_agent",
                RefreshTokenHistory::Table,
                [RefreshTokenHistory::AgentSignInId],
            ))
            .await?;
        manager
            .create_index(index(
                "refresh_token_history_sign_in",
                RefreshTokenHistory::Table,
                [RefreshTokenHistory::PersonSignInId],
            ))
            .await?;
        manager
            .create_index(index(
                "refresh_token_history_session_id_idx",
                RefreshTokenHistory::Table,
                [RefreshTokenHistory::SessionId],
            ))
            .await?;
        manager
            .create_index(index(
                "refresh_token_history_expiry",
                RefreshTokenHistory::Table,
                [RefreshTokenHistory::ExpiresAt],
            ))
            .await?;
        manager
            .create_index(index(
                "refresh_token_history_rotated_at_idx",
                RefreshTokenHistory::Table,
                [RefreshTokenHistory::RotatedAt],
            ))
            .await?;
        Ok(())
    }
}

fn oauth_client() -> TableCreateStatement {
    Table::create()
        .table(OauthClient::Table)
        .col(uuid(OauthClient::Id).primary_key())
        .col(uuid_uniq(OauthClient::ClientId))
        .col(text(OauthClient::ClientName))
        .col(text(OauthClient::Metadata))
        .col(timestamp_with_time_zone(OauthClient::CreatedAt))
        .col(timestamp_with_time_zone_null(
            OauthClient::FirstAuthorizedAt,
        ))
        .to_owned()
}

fn agent_sign_in() -> TableCreateStatement {
    Table::create()
        .table(AgentSignIn::Table)
        .col(uuid(AgentSignIn::Id).primary_key())
        .col(uuid(AgentSignIn::AccountId))
        .col(uuid(AgentSignIn::TenantId))
        .col(uuid(AgentSignIn::OauthClientId))
        .col(text(AgentSignIn::Name))
        .col(text(AgentSignIn::ToolName))
        .col(text_null(AgentSignIn::ToolCode))
        .col(text_null(AgentSignIn::SoftwareVersion))
        .col(text_null(AgentSignIn::VendorCode))
        .col(text(AgentSignIn::VendorName))
        .col(text(AgentSignIn::VendorStrength))
        .check((
            "agent_sign_in_vendor_strength_check",
            Expr::col(AgentSignIn::VendorStrength).is_in([
                "verified",
                "declared",
                "self_described",
            ]),
        ))
        .col(boolean(AgentSignIn::Posts))
        .col(text_null(AgentSignIn::PostsSource))
        .check((
            "agent_sign_in_posts_source_check",
            Expr::col(AgentSignIn::PostsSource).is_in(["person", "tool"]),
        ))
        .col(text_uniq(AgentSignIn::RefreshTokenHash))
        .col(timestamp_with_time_zone(AgentSignIn::RefreshExpiresAt))
        .col(timestamp_with_time_zone(AgentSignIn::CreatedAt))
        .index(
            Index::create()
                .name("agent_sign_in_account_name")
                .unique()
                .col(AgentSignIn::AccountId)
                .col(AgentSignIn::Name),
        )
        .foreign_key(
            ForeignKey::create()
                .from(AgentSignIn::Table, AgentSignIn::AccountId)
                .to(Account::Table, Account::Id),
        )
        .foreign_key(
            ForeignKey::create()
                .name("agent_sign_in_tenant_id_fkey")
                .from(AgentSignIn::Table, AgentSignIn::TenantId)
                .to(SpaceTenant::Table, SpaceTenant::Id),
        )
        .foreign_key(
            ForeignKey::create()
                .name("agent_sign_in_oauth_client_id_fkey")
                .from(AgentSignIn::Table, AgentSignIn::OauthClientId)
                .to(OauthClient::Table, OauthClient::Id),
        )
        .to_owned()
}

fn oauth_code() -> TableCreateStatement {
    Table::create()
        .table(OauthCode::Table)
        .col(uuid(OauthCode::Id).primary_key())
        .col(text_uniq(OauthCode::CodeHash))
        .col(uuid(OauthCode::AccountId))
        .col(uuid(OauthCode::TenantId))
        .col(uuid(OauthCode::OauthClientId))
        .col(text(OauthCode::RedirectUri))
        .col(text(OauthCode::CodeChallenge))
        .col(text(OauthCode::AgentName))
        .col(boolean_null(OauthCode::Posts))
        .col(text_null(OauthCode::PostsSource))
        .check((
            "oauth_code_posts_source_check",
            Expr::col(OauthCode::PostsSource).is_in(["person", "tool"]),
        ))
        .col(timestamp_with_time_zone(OauthCode::CreatedAt))
        .col(timestamp_with_time_zone(OauthCode::ExpiresAt))
        .col(timestamp_with_time_zone_null(OauthCode::ExchangedAt))
        .col(uuid_null(OauthCode::AgentSignInId))
        .foreign_key(
            ForeignKey::create()
                .from(OauthCode::Table, OauthCode::AgentSignInId)
                .to(AgentSignIn::Table, AgentSignIn::Id)
                .on_delete(ForeignKeyAction::SetNull),
        )
        .foreign_key(
            ForeignKey::create()
                .from(OauthCode::Table, OauthCode::AccountId)
                .to(Account::Table, Account::Id),
        )
        .foreign_key(
            ForeignKey::create()
                .name("oauth_code_tenant_id_fkey")
                .from(OauthCode::Table, OauthCode::TenantId)
                .to(SpaceTenant::Table, SpaceTenant::Id),
        )
        .foreign_key(
            ForeignKey::create()
                .name("oauth_code_oauth_client_id_fkey")
                .from(OauthCode::Table, OauthCode::OauthClientId)
                .to(OauthClient::Table, OauthClient::Id),
        )
        .to_owned()
}

fn refresh_token_history() -> TableCreateStatement {
    let mut table = Table::create();
    table
        .table(RefreshTokenHistory::Table)
        .col(uuid(RefreshTokenHistory::Id).primary_key())
        .col(text_uniq(RefreshTokenHistory::TokenHash))
        .col(uuid_null(RefreshTokenHistory::AgentSignInId))
        .col(uuid_null(RefreshTokenHistory::PersonSignInId))
        .col(uuid_null(RefreshTokenHistory::SessionId))
        .col(timestamp_with_time_zone(RefreshTokenHistory::ExpiresAt))
        .col(timestamp_with_time_zone(RefreshTokenHistory::RotatedAt))
        .col(blob_null(RefreshTokenHistory::EncryptedSuccessor))
        .check((
            "refresh_token_history_owner_check",
            only_one_owner(
                RefreshTokenHistory::AgentSignInId,
                RefreshTokenHistory::PersonSignInId,
                RefreshTokenHistory::SessionId,
            )
            .or(only_one_owner(
                RefreshTokenHistory::PersonSignInId,
                RefreshTokenHistory::AgentSignInId,
                RefreshTokenHistory::SessionId,
            ))
            .or(only_one_owner(
                RefreshTokenHistory::SessionId,
                RefreshTokenHistory::AgentSignInId,
                RefreshTokenHistory::PersonSignInId,
            )),
        ));
    for (owner, target) in [
        (
            RefreshTokenHistory::AgentSignInId,
            AgentSignIn::Table.into_iden(),
        ),
        (
            RefreshTokenHistory::PersonSignInId,
            PersonSignIn::Table.into_iden(),
        ),
    ] {
        table.foreign_key(
            ForeignKey::create()
                .from(RefreshTokenHistory::Table, owner)
                .to(target, Alias::new("id"))
                .on_delete(ForeignKeyAction::Cascade),
        );
    }
    table.foreign_key(
        ForeignKey::create()
            .name("refresh_token_history_session_id_fkey")
            .from(RefreshTokenHistory::Table, RefreshTokenHistory::SessionId)
            .to(Session::Table, Session::Id)
            .on_delete(ForeignKeyAction::NoAction),
    );
    table
}

fn only_one_owner(
    present: RefreshTokenHistory,
    first_absent: RefreshTokenHistory,
    second_absent: RefreshTokenHistory,
) -> Expr {
    Expr::col(present)
        .is_not_null()
        .and(Expr::col(first_absent).is_null())
        .and(Expr::col(second_absent).is_null())
}

fn token_signing_key() -> TableCreateStatement {
    Table::create()
        .table(TokenSigningKey::Table)
        .col(uuid(TokenSigningKey::Id))
        .col(boolean(TokenSigningKey::Singleton))
        .col(uuid(TokenSigningKey::MasterKeyId))
        .col(blob(TokenSigningKey::WrappedKey))
        .col(timestamp_with_time_zone(TokenSigningKey::CreatedAt))
        .primary_key(
            Index::create()
                .name("token_signing_key_pkey")
                .col(TokenSigningKey::Id),
        )
        .index(
            Index::create()
                .name("token_signing_key_singleton_key")
                .col(TokenSigningKey::Singleton)
                .unique(),
        )
        .check((
            "token_signing_key_singleton_check",
            Expr::col(TokenSigningKey::Singleton).eq(true),
        ))
        .to_owned()
}
