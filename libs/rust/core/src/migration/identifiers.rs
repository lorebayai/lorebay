use sea_orm_migration::prelude::*;

#[derive(DeriveIden)]
pub(super) enum SpacePerson {
    CreatedAt,
    Id,
    Left,
    Name,
    RemovedAt,
    Table,
    TakesOwnerless,
    TenantId,
    Username,
}

#[derive(DeriveIden)]
pub(super) enum SpaceAgentFile {
    AgentName,
    CompletedAt,
    CreatedAt,
    DeclaredSize,
    EndCode,
    ExpiresAt,
    FileName,
    Id,
    Multipart,
    Number,
    Received,
    RefusedAt,
    Role,
    Scanned,
    Size,
    SpaceId,
    StorageKey,
    Summary,
    Table,
    TaskId,
    Text,
}

#[derive(DeriveIden)]
pub(super) enum SpaceKnowledge {
    CreatedAt,

    DeletedAt,

    DisplayName,

    Id,

    LatestVersion,

    Number,

    Path,

    PathKey,

    SpaceId,

    Table,

    UpdatedAt,
}

#[derive(DeriveIden)]
pub(super) enum SpaceKnowledgeVersion {
    AppliedBy,
    Content,
    CreatedAt,
    Id,
    Kind,
    KnowledgeId,
    PersonRequestId,
    Summary,
    Table,
    Version,
}

#[derive(DeriveIden)]
pub(super) enum SpaceCheckpoint {
    AgentName,
    Content,
    CreatedAt,
    Id,
    Table,
    TaskId,
}

#[derive(DeriveIden)]
pub(super) enum SpacePersonRequest {
    CreatedAt,
    DecidedAt,
    DecidedBy,
    FromTaskId,
    Id,
    Number,
    OpenTaskId,
    RequestedBy,
    RequesterAgentName,
    SpaceId,
    Status,
    Table,
    WaitsOn,
}

#[derive(DeriveIden)]
pub(super) enum SpaceRequestAssignment {
    Cause,
    CreatedAt,
    FromPersonId,
    Id,
    RequestId,
    Table,
    ToPersonId,
}

#[derive(DeriveIden)]
pub(super) enum SpaceRequestRotation {
    CreatedAt,
    LastJoinedAt,
    LastPersonId,
    SpaceId,
    Table,
    UpdatedAt,
}

#[derive(DeriveIden)]
pub(super) enum SpaceKnowledgeProposal {
    Action,
    BaseDisplayName,
    BasePath,
    BaseVersion,
    ClearDisplayName,
    CreatedAt,
    DecidedAt,
    DecidedBy,
    Id,
    KnowledgeId,
    NewContent,
    NewDisplayName,
    NewPath,
    NewSummary,
    RejectReason,
    RequestId,
    RequestedBy,
    RequesterAgentName,
    RevisedAt,
    RevisedBy,
    ReviserAgentName,
    Revision,
    SpaceId,
    Status,
    Table,
}

#[derive(DeriveIden)]
pub(super) enum Space {
    CreatedAt,
    Id,
    Name,
    NextAgentFileNumber,
    NextKnowledgeNumber,
    NextPersonRequestNumber,
    NextTaskNumber,
    Summary,
    Table,
    TenantId,
    UpdatedAt,
}

#[derive(DeriveIden)]
pub(super) enum SpaceTenant {
    CreatedAt,
    CreatorPersonId,
    DeletedAt,
    Id,
    Name,
    Slug,
    Table,
}

#[derive(DeriveIden)]
pub(super) enum SpaceSlug {
    CreatedAt,
    RetainedAt,
    Slug,
    SpaceId,
    Table,
    TenantId,
    UpdatedAt,
}

#[derive(DeriveIden)]
pub(super) enum SpaceTenantSlug {
    RetainedAt,
    Slug,
    Table,
    TenantId,
}

#[derive(DeriveIden)]
pub(super) enum SpaceTask {
    AgentName,
    CreatedAt,
    EndedAt,
    Holder,
    Id,
    LastActivityAt,
    Number,
    PersonId,
    PlannerAgentName,
    PlannerPersonId,
    RandomId,
    Result,
    ResultVersion,
    SpaceId,
    StartedAt,
    State,
    StateChangedAgentName,
    StateChangedAt,
    StateChangedBy,
    StateReason,
    Table,
    Title,
    WaitingRequestId,
    WorkRecorded,
}

#[derive(DeriveIden)]
pub(super) enum SpaceTaskResult {
    AgentName,
    CreatedAt,
    Id,
    PersonId,
    Result,
    Table,
    TaskId,
    Version,
}

#[derive(DeriveIden)]
pub(super) enum Member {
    AccountId,
    CreatedAt,
    Id,
    Role,
    SpaceId,
    Table,
    UpdatedAt,
}
