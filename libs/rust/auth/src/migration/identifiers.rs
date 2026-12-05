use sea_orm_migration::prelude::*;

#[derive(DeriveIden)]
pub(super) enum SpacePerson {
    Id,
    Table,
}

#[derive(DeriveIden)]
pub(super) enum AgentSignIn {
    AccountId,
    CreatedAt,
    Id,
    Name,
    OauthClientId,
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
    CodeChallenge,
    CodeHash,
    CreatedAt,
    ExchangedAt,
    ExpiresAt,
    Id,
    OauthClientId,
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
