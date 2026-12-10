use sea_orm_migration::prelude::*;

#[derive(DeriveIden)]
pub(super) enum SpacePerson {
    CreatedAt,
    Id,
    Left,
    Name,
    RemovedAt,
    Table,
    TenantId,
    Username,
}

#[derive(DeriveIden)]
pub(super) enum SpaceCleanup {
    Cursor,
    CutoffAt,
    Id,
    Name,
    Table,
}

#[derive(DeriveIden)]
pub(super) enum SpaceCleanupFile {
    CleanupId,
    Id,
    StorageKey,
    Table,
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
    Scanned,
    Size,
    SpaceId,
    StorageKey,
    Summary,
    Table,
    TaskId,
}

#[derive(DeriveIden)]
pub(super) enum SpaceKnowledge {
    CreatedAt,
    DeletedAt,
    Id,
    LatestVersion,
    Name,
    NameKey,
    Number,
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
    Action,
    BaseName,
    BaseVersion,
    CreatedAt,
    DecidedAt,
    DecidedBy,
    FromTaskId,
    Id,
    KnowledgeId,
    NewContent,
    NewName,
    NewSummary,
    Number,
    RejectReason,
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
