use sea_orm_migration::prelude::*;
use sea_orm_migration::schema::{big_integer, big_integer_null, text, text_null, text_uniq};

#[derive(DeriveMigrationName)]
pub(crate) struct Migration;

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        for table in [
            account(),
            oauth_client(),
            agent_sign_in(),
            person_sign_in(),
            refresh_token_history(),
            oauth_code(),
            device_sign_in_request(),
            member(),
        ] {
            manager.create_table(table).await?;
        }
        for index in indexes() {
            manager.create_index(index).await?;
        }
        Ok(())
    }

    async fn down(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        for table in [
            Member::Table.into_iden(),
            DeviceSignInRequest::Table.into_iden(),
            OauthCode::Table.into_iden(),
            RefreshTokenHistory::Table.into_iden(),
            PersonSignIn::Table.into_iden(),
            AgentSignIn::Table.into_iden(),
            OauthClient::Table.into_iden(),
            Account::Table.into_iden(),
        ] {
            manager
                .drop_table(Table::drop().table(table).to_owned())
                .await?;
        }
        Ok(())
    }
}

fn account() -> TableCreateStatement {
    Table::create()
        .table(Account::Table)
        .col(text(Account::Id).primary_key())
        .col(text_uniq(Account::Username))
        .col(big_integer_null(Account::DeletedAt))
        .col(big_integer(Account::CreatedAt))
        .to_owned()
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
                .to(Account::Table, Account::Id),
        )
        .foreign_key(
            ForeignKey::create()
                .from(AgentSignIn::Table, AgentSignIn::ClientId)
                .to(OauthClient::Table, OauthClient::ClientId),
        )
        .to_owned()
}

fn person_sign_in() -> TableCreateStatement {
    Table::create()
        .table(PersonSignIn::Table)
        .col(text(PersonSignIn::Id).primary_key())
        .col(text(PersonSignIn::AccountId))
        .col(text_uniq(PersonSignIn::RandomId))
        .col(text_uniq(PersonSignIn::RefreshTokenHash))
        .col(big_integer(PersonSignIn::CreatedAt))
        .col(big_integer(PersonSignIn::ExpiresAt))
        .foreign_key(
            ForeignKey::create()
                .from(PersonSignIn::Table, PersonSignIn::AccountId)
                .to(Account::Table, Account::Id),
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
                .to(Account::Table, Account::Id),
        )
        .foreign_key(
            ForeignKey::create()
                .from(OauthCode::Table, OauthCode::ReplacesSignInId)
                .to(AgentSignIn::Table, AgentSignIn::Id)
                .on_delete(ForeignKeyAction::SetNull),
        )
        .to_owned()
}

fn member() -> TableCreateStatement {
    Table::create()
        .table(Member::Table)
        .col(text(Member::Id).primary_key())
        .col(text(Member::SpaceId))
        .col(text(Member::AccountId))
        .col(big_integer(Member::SpaceNumber))
        .col(text(Member::Role))
        .col(big_integer(Member::CreatedAt))
        .col(big_integer(Member::UpdatedAt))
        .index(
            Index::create()
                .name("member_space_account")
                .unique()
                .col(Member::SpaceId)
                .col(Member::AccountId),
        )
        .index(
            Index::create()
                .name("member_account_space_number")
                .unique()
                .col(Member::AccountId)
                .col(Member::SpaceNumber),
        )
        .check(Expr::col(Member::Role).is_in(["owner", "admin", "contributor", "viewer"]))
        .foreign_key(
            ForeignKey::create()
                .from(Member::Table, Member::SpaceId)
                .to(Space::Table, Space::Id),
        )
        .foreign_key(
            ForeignKey::create()
                .from(Member::Table, Member::AccountId)
                .to(Account::Table, Account::Id),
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

fn device_sign_in_request() -> TableCreateStatement {
    Table::create()
        .table(DeviceSignInRequest::Table)
        .col(text(DeviceSignInRequest::Id).primary_key())
        .col(text_uniq(DeviceSignInRequest::DeviceCodeHash))
        .col(text_uniq(DeviceSignInRequest::UserCodeHash))
        .col(text(DeviceSignInRequest::Status))
        .col(text_null(DeviceSignInRequest::AccountId))
        .col(big_integer(DeviceSignInRequest::CreatedAt))
        .col(big_integer(DeviceSignInRequest::ExpiresAt))
        .col(big_integer(DeviceSignInRequest::PollIntervalSeconds))
        .col(big_integer_null(DeviceSignInRequest::LastPolledAt))
        .check(Expr::col(DeviceSignInRequest::Status).is_in(["pending", "approved", "declined"]))
        .foreign_key(
            ForeignKey::create()
                .from(DeviceSignInRequest::Table, DeviceSignInRequest::AccountId)
                .to(Account::Table, Account::Id),
        )
        .to_owned()
}

fn indexes() -> [IndexCreateStatement; 4] {
    [
        index("member_one_owner", Member::Table, [Member::SpaceId])
            .unique()
            .and_where(Expr::col(Member::Role).eq("owner"))
            .to_owned(),
        index(
            "refresh_token_history_agent",
            RefreshTokenHistory::Table,
            [RefreshTokenHistory::AgentSignInId],
        ),
        index(
            "refresh_token_history_sign_in",
            RefreshTokenHistory::Table,
            [RefreshTokenHistory::PersonSignInId],
        ),
        index(
            "refresh_token_history_expiry",
            RefreshTokenHistory::Table,
            [RefreshTokenHistory::ExpiresAt],
        ),
    ]
}

fn index<T: IntoIden>(
    name: &str,
    table: T,
    columns: impl IntoIterator<Item = T>,
) -> IndexCreateStatement {
    let mut index = Index::create();
    index.name(name).table(table.into_iden());
    for column in columns {
        index.col(column.into_iden());
    }
    index
}

#[derive(DeriveIden)]
enum Account {
    CreatedAt,
    DeletedAt,
    Id,
    Table,
    Username,
}

#[derive(DeriveIden)]
enum AgentSignIn {
    AccountId,
    ClientId,
    CreatedAt,
    Id,
    Name,
    RandomId,
    RefreshExpiresAt,
    RefreshTokenHash,
    Table,
}

#[derive(DeriveIden)]
enum PersonSignIn {
    AccountId,
    CreatedAt,
    ExpiresAt,
    Id,
    RandomId,
    RefreshTokenHash,
    Table,
}

#[derive(DeriveIden)]
enum OauthClient {
    ClientId,
    ClientName,
    CreatedAt,
    FirstAuthorizedAt,
    Id,
    Metadata,
    Table,
}

#[derive(DeriveIden)]
enum OauthCode {
    AccountId,
    AgentName,
    AgentSignInId,
    ClientId,
    CodeChallenge,
    CodeHash,
    CreatedAt,
    ExchangedAt,
    ExpiresAt,
    Id,
    PersonSignInId,
    RedirectUri,
    ReplacesSignInId,
    Table,
}

#[derive(DeriveIden)]
enum Member {
    AccountId,
    CreatedAt,
    Id,
    Role,
    SpaceId,
    SpaceNumber,
    Table,
    UpdatedAt,
}

#[derive(DeriveIden)]
enum DeviceSignInRequest {
    AccountId,
    CreatedAt,
    DeviceCodeHash,
    ExpiresAt,
    Id,
    LastPolledAt,
    PollIntervalSeconds,
    Status,
    Table,
    UserCodeHash,
}

#[derive(DeriveIden)]
enum RefreshTokenHistory {
    AgentSignInId,
    ExpiresAt,
    Id,
    PersonSignInId,
    Table,
    TokenHash,
}

#[derive(DeriveIden)]
enum Space {
    Id,
    Table,
}
