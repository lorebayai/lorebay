use sea_orm_migration::prelude::*;

#[derive(DeriveIden)]
pub(crate) enum Space {
    Id,
    Table,
    TenantId,
}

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
    EndActorId,
    EndReason,
    EndedAt,
    FirstUsedAt,
    Id,
    Kind,
    LastUsedAt,
    OauthClientId,
    PluginOfferPending,
    Posts,
    PostsSource,
    RedirectUri,
    RefreshExpiresAt,
    RefreshTokenHash,
    RenewalTokenGeneration,
    RenewalTokenHash,
    RunCodeExpiresAt,
    RunCodeHash,
    SoftwareVersion,
    SpaceId,
    SponsorPersonId,
    Table,
    TenantId,
    ToolCode,
    ToolName,
    UnusedNotifiedAt,
    VendorCode,
    VendorName,
    VendorStrength,
}

#[derive(DeriveIden)]
pub(super) enum PersonSignIn {
    AccountId,
    CreatedAt,
    DeviceName,
    EndReason,
    EndedAt,
    ExpiresAt,
    FreshChallenge,
    Id,
    LastUsedAt,
    PersonId,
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
    MetadataFetchedAt,
    MetadataRefusal,
    MetadataUrl,
    Table,
}

#[derive(DeriveIden)]
pub(super) enum OauthCode {
    AccountId,
    AgentSignInId,
    CodeChallenge,
    CodeHash,
    CreatedAt,
    ExchangedAt,
    ExpiresAt,
    Id,
    OauthClientId,
    Posts,
    PostsSource,
    RedirectUri,
    Table,
    TenantId,
}

#[derive(DeriveIden)]
#[expect(
    clippy::enum_variant_names,
    reason = "SeaORM identifier matches database column name"
)]
pub(super) enum Device {
    AccountId,
    Browser,
    DeviceHash,
    FirstSignedInAt,
    LastSignedInAt,
    System,
    Table,
}

#[derive(DeriveIden)]
pub(super) enum DeviceSignInRequest {
    AccountId,
    CreatedAt,
    DeviceCodeHash,
    DeviceName,
    ExpiresAt,
    FreshChallenge,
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
    EncryptedSuccessor,
    ExpiresAt,
    Id,
    PersonSignInId,
    RotatedAt,
    SessionId,
    Table,
    TokenHash,
}

#[derive(DeriveIden)]
pub(super) enum Account {
    AddingTenantId,
    CreatedAt,
    DisplayRevision,
    Email,
    EmailKey,
    EmailVerifiedAt,
    HostedChangeClaimExpiresAt,
    HostedChangeClaimId,
    Id,
    Language,
    LanguageDetected,
    Name,
    NamespaceTenantId,
    PhotoObjectId,
    RestartedAt,
    SignedInBefore,
    SignedOutBefore,
    StoppedAt,
    Table,
    TimeZone,
    UpdatedAt,
    UsernameConfirmedAt,
}

#[derive(DeriveIden)]
pub(super) enum AccountEmailChange {
    AccountId,
    Addresses,
    ExpiresAt,
    Id,
    NewAddress,
    StartedAt,
    Table,
}

#[derive(DeriveIden)]
pub(super) enum AccountPreviousEmail {
    AccountId,
    Address,
    CreatedAt,
    EventId,
    EventSeq,
    EventXid,
    Table,
}

#[derive(DeriveIden)]
pub(super) enum AccountChange {
    AccountId,
    CreatedAt,
    FinishedTenantId,
    Id,
    Kind,
    OperatorActId,
    ReleaseSlug,
    Revision,
    Table,
    UpdatedAt,
}

#[derive(DeriveIden)]
pub(super) enum AccountDeletion {
    AccountChangeId,
    CreatedAt,
    Issuer,
    Subject,
    Table,
}

#[derive(DeriveIden)]
pub(super) enum AccountIdentity {
    AccountId,
    Address,
    Id,
    Issuer,
    LinkedAt,
    Provider,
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
pub(super) enum AccountPassword {
    AccountId,
    PasswordHash,
    SetAt,
    Table,
}

#[derive(DeriveIden)]
pub(super) enum Appearance {
    AccountId,
    CreatedAt,
    Motion,
    SingleKeyShortcuts,
    Table,
    Text,
    Theme,
    TimeZoneOffered,
    UnderlineLinks,
    UpdatedAt,
}

#[derive(DeriveIden)]
#[expect(
    clippy::enum_variant_names,
    reason = "SeaORM identifier matches database column name"
)]
pub(super) enum Session {
    AccountId,
    DeviceHash,
    EndReason,
    EndedAt,
    FreshChallenge,
    FreshChallengeHash,
    Id,
    LastUsedAt,
    Method,
    NewDevice,
    OutsideSession,
    ProvedAt,
    ProvedMethod,
    QualifyingMethod,
    QualifyingSignedInAt,
    RecoveryExpiresAt,
    RecoveryHash,
    RecoveryKey,
    RefreshTokenHash,
    RequestLink,
    SecondStepPassedAt,
    SignedInAt,
    Table,
}

#[derive(DeriveIden)]
pub(super) enum SpaceTenant {
    Id,
    Table,
}

#[derive(DeriveIden)]
pub(super) enum TokenSigningKey {
    CreatedAt,
    ExpiresAt,
    Id,
    MasterKeyId,
    Singleton,
    Table,
    WrappedKey,
}

#[derive(DeriveIden)]
pub(super) enum SignInAttemptReceipt {
    Key,
    ReceivedAt,
    Table,
}

#[derive(DeriveIden)]
pub(super) enum SignUpAllowlist {
    AddressKey,
    CreatedAt,
    Table,
}

#[derive(DeriveIden)]
pub(super) enum SetupLink {
    AccountId,
    CodeHash,
    CreatedAt,
    Email,
    EmailKey,
    ExpiresAt,
    Id,
    IssuedBy,
    Revision,
    Role,
    SignedUpAccountId,
    Spaces,
    Table,
    TenantId,
    UpdatedAt,
    UsedAt,
}

#[derive(DeriveIden)]
pub(super) enum SetupLinkConfirm {
    AccountId,
    CodeHash,
    CreatedAt,
    ExpiresAt,
    Id,
    SetupLinkId,
    Table,
    TenantId,
    UpdatedAt,
    UsedAt,
}

#[derive(DeriveIden)]
pub(super) enum Agent {
    AccountId,
    CreatedAt,
    DisconnectCause,
    DisconnectedAt,
    DisconnectedBy,
    Id,
    Name,
    NameKey,
    RefusalCode,
    RefusalValues,
    SponsorPersonId,
    Table,
    TenantId,
    UpdatedAt,
    VendorCode,
    VendorName,
}

#[derive(DeriveIden)]
pub(super) enum AgentSignInAgent {
    AgentId,
    AgentSignInId,
    ConfirmedAt,
    CreatedAt,
    EndedAt,
    EndedBy,
    Id,
    Table,
    TenantId,
    UpdatedAt,
}

#[derive(DeriveIden)]
pub(super) enum AgentSession {
    AgentId,
    AgentSignInId,
    CreatedAt,
    Id,
    SessionKey,
    Table,
    TenantId,
    UpdatedAt,
}

#[derive(DeriveIden)]
pub(super) enum SpaceAgentDelivery {
    AgentAdmission,
    AgentId,
    AgentSignInId,
    CreatedAt,
    Id,
    SessionKey,
    SpaceId,
    Table,
    TenantId,
    UpdatedAt,
}

#[derive(DeriveIden)]
pub(super) enum HandOff {
    AccountId,
    AgentId,
    AgentSignInId,
    Answer,
    CreatedAt,
    Decision,
    ExpiresAt,
    Id,
    JoinCode,
    Kind,
    Name,
    SpaceId,
    Table,
    TakenAt,
    TenantId,
    Token,
    UpdatedAt,
}

#[derive(DeriveIden)]
pub(crate) enum AccountLink {
    AccountId,
    CodeHash,
    CreatedAt,
    ExpiresAt,
    NewAddress,
    Purpose,
    SignUpHash,
    Table,
    UpdatedAt,
}

#[derive(DeriveIden)]
pub(super) enum PersonalToken {
    AccountId,
    Can,
    CreatedAt,
    EndState,
    EndedAt,
    ExpiresAt,
    Id,
    LastUsedAt,
    Name,
    PersonId,
    ReasonCode,
    ReasonName,
    RequestId,
    SecretHash,
    SpaceId,
    Table,
    TenantId,
    UpdatedAt,
}
