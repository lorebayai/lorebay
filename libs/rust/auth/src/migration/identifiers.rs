use sea_orm_migration::prelude::*;

#[derive(DeriveIden)]
pub(super) enum SpacePerson {
    Id,
    Table,
    TenantId,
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
    TenantId,
}

#[derive(DeriveIden)]
pub(super) enum PersonSignIn {
    AccountId,
    CreatedAt,
    DeviceName,
    ExpiresAt,
    Id,
    LastUsedAt,
    PersonId,
    RandomId,
    RefreshTokenHash,
    Table,
    TenantId,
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
    TenantId,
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
    TenantId,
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

#[derive(DeriveIden)]
pub(super) enum Account {
    CreatedAt,
    Email,
    EmailKey,
    EmailVerifiedAt,
    Id,
    Name,
    NamespaceTenantId,
    PhotoObjectId,
    SignedOutBefore,
    Table,
    TimeZone,
    UsernameConfirmedAt,
}

#[derive(DeriveIden)]
pub(super) enum AccountIdentity {
    AccountId,
    Issuer,
    LinkedAt,
    Subject,
    Table,
}

#[derive(DeriveIden)]
pub(super) enum AccountPerson {
    AccountId,
    PersonId,
    Role,
    Table,
    TenantId,
}

#[derive(DeriveIden)]
pub(super) enum SpaceTenant {
    Id,
    Table,
}
