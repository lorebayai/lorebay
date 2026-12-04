use sea_orm_migration::prelude::*;

#[derive(DeriveIden)]
pub(super) enum SpacePerson {
    Id,
    Table,
}

#[derive(DeriveIden)]
pub(super) enum AgentSignIn {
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
pub(super) enum PersonSignIn {
    AccountId,
    CreatedAt,
    ExpiresAt,
    Id,
    RandomId,
    RefreshTokenHash,
    Table,
}

#[derive(DeriveIden)]
pub(super) enum OauthClient {
    ClientId,
    ClientName,
    CreatedAt,
    FirstAuthorizedAt,
    Id,
    Metadata,
    Table,
}

#[derive(DeriveIden)]
pub(super) enum OauthCode {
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
pub(super) enum DeviceSignInRequest {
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
pub(super) enum RefreshTokenHistory {
    AgentSignInId,
    ExpiresAt,
    Id,
    PersonSignInId,
    Table,
    TokenHash,
}
