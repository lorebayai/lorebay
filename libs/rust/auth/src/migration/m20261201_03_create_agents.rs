use sea_orm_migration::prelude::*;
use sea_orm_migration::schema::{big_integer, big_integer_null, text, text_null, text_uniq};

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
                "refresh_token_history_expiry",
                RefreshTokenHistory::Table,
                [RefreshTokenHistory::ExpiresAt],
            ))
            .await?;
        Ok(())
    }
}

fn oauth_client() -> TableCreateStatement {
    Table::create()
        .table(OauthClient::Table)
        .col(text(OauthClient::Id).primary_key())
        .col(text_uniq(OauthClient::ClientId))
        .col(text(OauthClient::ClientName))
        .col(text(OauthClient::Metadata))
        .col(big_integer(OauthClient::CreatedAt))
        .col(big_integer_null(OauthClient::FirstAuthorizedAt))
        .to_owned()
}

fn agent_sign_in() -> TableCreateStatement {
    Table::create()
        .table(AgentSignIn::Table)
        .col(text(AgentSignIn::Id).primary_key())
        .col(text(AgentSignIn::AccountId))
        .col(text(AgentSignIn::ClientId))
        .col(text(AgentSignIn::Name))
        .col(text_uniq(AgentSignIn::RandomId))
        .col(text_uniq(AgentSignIn::RefreshTokenHash))
        .col(big_integer(AgentSignIn::RefreshExpiresAt))
        .col(big_integer(AgentSignIn::CreatedAt))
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
                .to(SpacePerson::Table, SpacePerson::Id),
        )
        .foreign_key(
            ForeignKey::create()
                .from(AgentSignIn::Table, AgentSignIn::ClientId)
                .to(OauthClient::Table, OauthClient::ClientId),
        )
        .to_owned()
}

fn oauth_code() -> TableCreateStatement {
    Table::create()
        .table(OauthCode::Table)
        .col(text(OauthCode::Id).primary_key())
        .col(text_uniq(OauthCode::CodeHash))
        .col(text(OauthCode::AccountId))
        .col(text(OauthCode::ClientId))
        .col(text(OauthCode::RedirectUri))
        .col(text(OauthCode::CodeChallenge))
        .col(text_null(OauthCode::AgentName))
        .col(text_null(OauthCode::ReplacesSignInId))
        .col(big_integer(OauthCode::CreatedAt))
        .col(big_integer(OauthCode::ExpiresAt))
        .col(big_integer_null(OauthCode::ExchangedAt))
        .col(text_null(OauthCode::AgentSignInId))
        .col(text_null(OauthCode::PersonSignInId))
        .check(
            Expr::col(OauthCode::AgentSignInId)
                .is_null()
                .or(Expr::col(OauthCode::PersonSignInId).is_null()),
        )
        .foreign_key(
            ForeignKey::create()
                .from(OauthCode::Table, OauthCode::AgentSignInId)
                .to(AgentSignIn::Table, AgentSignIn::Id)
                .on_delete(ForeignKeyAction::SetNull),
        )
        .foreign_key(
            ForeignKey::create()
                .from(OauthCode::Table, OauthCode::PersonSignInId)
                .to(PersonSignIn::Table, PersonSignIn::Id)
                .on_delete(ForeignKeyAction::SetNull),
        )
        .foreign_key(
            ForeignKey::create()
                .from(OauthCode::Table, OauthCode::AccountId)
                .to(SpacePerson::Table, SpacePerson::Id),
        )
        .foreign_key(
            ForeignKey::create()
                .from(OauthCode::Table, OauthCode::ReplacesSignInId)
                .to(AgentSignIn::Table, AgentSignIn::Id)
                .on_delete(ForeignKeyAction::SetNull),
        )
        .to_owned()
}

fn refresh_token_history() -> TableCreateStatement {
    let mut table = Table::create();
    table
        .table(RefreshTokenHistory::Table)
        .col(text(RefreshTokenHistory::Id).primary_key())
        .col(text_uniq(RefreshTokenHistory::TokenHash))
        .col(text_null(RefreshTokenHistory::AgentSignInId))
        .col(text_null(RefreshTokenHistory::PersonSignInId))
        .col(big_integer(RefreshTokenHistory::ExpiresAt))
        .check(
            Expr::col(RefreshTokenHistory::AgentSignInId)
                .is_null()
                .ne(Expr::col(RefreshTokenHistory::PersonSignInId).is_null()),
        );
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
    table
}
