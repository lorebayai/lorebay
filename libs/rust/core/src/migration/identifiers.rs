use sea_orm_migration::prelude::*;

#[derive(DeriveIden)]
pub(super) enum Export {
    CaughtUpAt,
    ExpiresAt,
    Id,
    ProgressDone,
    ProgressTotal,
    ReadyAt,
    RecordErasureSince,
    RetainUntil,
    RevocationSince,
    RevokedAt,
    RevokedByTombstoneId,
    RunningScope,
    Size,
    SpaceDeleted,
    SpaceId,
    StartedAt,
    StartedBy,
    StorageKey,
    Table,
    TenantId,
}

#[derive(DeriveIden)]
pub(super) enum ExportContents {
    ExportId,
    IncludedTombstoneId,
    ScopeId,
    ScopeKind,
    Table,
    TenantId,
}

#[derive(DeriveIden)]
pub(super) enum ExportRevocationPosition {
    CreatedAt,
    Id,
    Table,
    TombstoneCreatedAt,
    TombstoneId,
    UpdatedAt,
}

#[derive(DeriveIden)]
pub(super) enum SpacePerson {
    ContextOwner,
    CreatedAt,
    Id,
    Left,
    Name,
    NameFolded,
    Reach,
    RemovedAt,
    SpaceRoleCap,
    SpaceRoleCapSetBy,
    Table,
    TakesOwnerless,
    TenantId,
    Username,
}

#[derive(DeriveIden)]
pub(super) enum SpaceAgentFile {
    AgentId,
    Capture,
    CheckId,
    CheckName,
    CompletedAt,
    CreatedAt,
    FileName,
    GoalId,
    Id,
    KnowledgeId,
    KnowledgeName,
    KnowledgeReservedName,
    LatestVersion,
    LinkAddress,
    LinkAudience,
    LinkAudiencePeople,
    LinkCaptureAt,
    LinkCaptureVersionId,
    LinkSource,
    LinkSourceKind,
    LinkStatus,
    LinkStatusAt,
    LinkTitle,
    LinkToken,
    LinkVersion,
    Number,
    ProposalId,
    ProposalName,
    RecordedForPersonId,
    Role,
    SpaceId,
    Summary,
    Table,
    TaskId,
    TenantId,
}

#[derive(DeriveIden)]
pub(super) enum SpaceAgentFileReport {
    CreatedAt,
    FileId,
    Id,
    PersonId,
    SpaceId,
    Table,
    TenantId,
}

#[derive(Clone, Copy, DeriveIden)]
pub(super) enum SpaceAgentFileVersion {
    AgentId,
    AttachCall,
    ChosenName,
    CompletedAt,
    ContentHash,
    CreatedAt,
    DeclaredSize,
    DeleteReason,
    DeletedBy,
    EndCode,
    EndValues,
    ErasedAt,
    ExpiresAt,
    FileId,
    GoalId,
    HiddenRuns,
    Id,
    KnowledgeId,
    Multipart,
    PersonId,
    PersonSignInId,
    Received,
    RefusedAt,
    RemovedBy,
    RestoredAgentId,
    RestoredFrom,
    Role,
    Scanned,
    Size,
    SpaceId,
    State,
    StorageKey,
    Summary,
    Table,
    TaskId,
    TenantId,
    Text,
    TextIndexedAt,
    TextLines,
    TextSize,
    TextStorageKey,
    TextVisibilityVerified,
    TombstoneCode,
    VersionNumber,
}

#[derive(DeriveIden)]
pub(super) enum SpacePin {
    CreatedAt,
    Id,
    OuterId,
    PinnedAt,
    PinnedBy,
    Place,
    SpaceId,
    Table,
    TargetId,
    TargetKind,
    TenantId,
    UpdatedAt,
    VersionId,
}

#[derive(DeriveIden)]
pub(super) enum SpacePinLock {
    CreatedAt,
    SpaceId,
    Table,
    TenantId,
}

#[derive(DeriveIden)]
pub(super) enum SpaceSearchName {
    Kind,
    Name,
    ObjectId,
    SpaceId,
    Table,
    TenantId,
}

#[derive(DeriveIden)]
pub(super) enum SpaceFileText {
    CreatedAt,
    FileId,
    LimitBytes,
    SearchedBytes,
    SpaceId,
    Table,
    TenantId,
    Text,
    TextFolded,
    UpdatedAt,
    VersionId,
}

#[derive(DeriveIden)]
pub(super) enum SpaceComment {
    AuthorId,
    Body,
    CreatedAt,
    DeletedAt,
    EditedAt,
    Id,
    Mentions,
    Number,
    OuterId,
    RecordId,
    RecordKind,
    RemovedAt,
    RemovedBy,
    SpaceId,
    State,
    Table,
    TenantId,
    ThreadId,
    UpdatedAt,
    VersionId,
    VersionNumber,
}

#[derive(DeriveIden)]
pub(super) enum SpaceCommentTarget {
    CreatedAt,
    NextNumber,
    OuterId,
    RecordId,
    RecordKind,
    SpaceId,
    Table,
    TenantId,
    UpdatedAt,
}

#[derive(DeriveIden)]
pub(super) enum SpaceConnectTool {
    AccountId,
    CreatedAt,
    Id,
    PersonId,
    Table,
    TenantId,
    Tool,
    UpdatedAt,
}

#[derive(DeriveIden)]
pub(super) enum SpacePersonalContext {
    ApprovedByPersonId,
    ContextOwner,
    CreatedAt,
    Id,
    PersonId,
    Revision,
    SpaceId,
    Table,
    TenantId,
    Text,
    UpdatedAt,
    WriterAgentId,
}

#[derive(DeriveIden)]
pub(super) enum SpacePersonalContextProposal {
    ContextOwner,
    CreatedAt,
    Id,
    PersonId,
    Revision,
    SpaceId,
    Table,
    TenantId,
    Text,
    WriterAgentId,
}

#[derive(DeriveIden)]
pub(super) enum SpaceKnowledge {
    CreatedAt,
    DeletedAt,
    DerivedDisplayName,
    DisplayName,
    Id,
    LatestVersion,
    LinkToken,
    NameFolded,
    Number,
    Path,
    PathKey,
    ReviewDate,
    ReviewDateId,
    ReviewDateVersion,
    Rule,
    SpaceId,
    Table,
    TenantId,
    TextFolded,
    UpdatedAt,
}

#[derive(DeriveIden)]
pub(super) enum SpaceKnowledgeVersion {
    AppliedBy,
    Content,
    CreatedAt,
    DisplayName,
    ErasedAt,
    ErasedBy,
    FileIds,
    Id,
    Kind,
    KnowledgeId,
    Path,
    PathKey,
    PersonRequestId,
    RestoredFrom,
    Rule,
    Summary,
    Table,
    TakesBack,
    TenantId,
    Version,
}

#[derive(DeriveIden)]
pub(super) enum SpaceKnowledgeMark {
    ClearedChanged,
    ClearedReviewDate,
    CreatedAt,
    Id,
    KnowledgeId,
    MarkedBy,
    OwnParty,
    ReviewDate,
    ReviewDateId,
    SpaceId,
    Table,
    TenantId,
    Version,
}

#[derive(DeriveIden)]
pub(super) enum SpaceKnowledgeMarkOutcome {
    CreatedAt,
    EntryId,
    Id,
    MarkId,
    Position,
    RefusalCode,
    RunId,
    SpaceId,
    Table,
    TenantId,
}

#[derive(DeriveIden)]
pub(super) enum SpaceKnowledgeRead {
    ByAgent,
    CreatedAt,
    Day,
    KnowledgeId,
    ReaderId,
    SpaceId,
    Table,
    TaskKey,
    TenantId,
}

#[derive(DeriveIden)]
pub(super) enum SpaceCheckpoint {
    AgentId,
    Body,
    Chapter,
    CreatedAt,
    Headline,
    Id,
    StepsDone,
    StepsOf,
    Table,
    TaskId,
    TenantId,
}

#[derive(DeriveIden)]
pub(super) enum SpacePersonRequest {
    AcknowledgedDecisionId,
    AcknowledgedFor,
    Arguments,
    Blocking,
    Cause,
    CreatedAt,
    DecidedAt,
    DecidedBy,
    DecidedChannel,
    DecidedDevice,
    DecidedTool,
    DecisionId,
    Details,
    FromTaskDeleted,
    FromTaskId,
    Gate,
    GoalId,
    HostKind,
    HostTarget,
    HostTargetKind,
    HostWords,
    Id,
    IfNoAnswerAt,
    IfNoAnswerText,
    Kind,
    LinkToken,
    Meanwhile,
    Number,
    OpenTaskId,
    OpenedAt,
    OpenedBy,
    OpenedForJoin,
    OpeningId,
    Operation,
    Options,
    PickedUpAt,
    Prompt,
    Reason,
    ReasonCode,
    ReasonValues,
    RemindedAt,
    RequestedBy,
    RequesterAgentId,
    ResolutionDecision,
    ResolutionOptionId,
    ResolutionText,
    ReversesDecision,
    SpaceId,
    Status,
    Table,
    TakeEndedAt,
    TakeOptionId,
    TargetVersion,
    TenantId,
    TextFolded,
    Values,
    WaitsOn,
    Why,
    WordsRemoved,
    WordsRemovedNoticePending,
}

#[derive(DeriveIden)]
pub(super) enum SpaceRequestAssignment {
    ByPersonId,
    Cause,
    CreatedAt,
    FromPersonId,
    Id,
    Reason,
    RequestId,
    Table,
    TenantId,
    ToPersonId,
}

#[derive(DeriveIden)]
pub(super) enum SpaceRequestOpener {
    Edit,
    PersonId,
    RequestId,
    SentAt,
    Table,
    TenantId,
    ToolName,
}

#[derive(DeriveIden)]
pub(super) enum SpaceRequestRotation {
    CreatedAt,
    LastJoinedAt,
    LastPersonId,
    SpaceId,
    Table,
    TenantId,
    UpdatedAt,
}

#[derive(DeriveIden)]
pub(super) enum SpaceKnowledgeProposal {
    Action,
    AttachedFileIds,
    BaseDisplayName,
    BasePath,
    BaseVersion,
    ClearDisplayName,
    CreatedAt,
    DecidedAt,
    DecidedBy,
    DecidedChannel,
    DecidedDevice,
    DecidedTool,
    DecisionId,
    DeclineDuplicateOf,
    DeclineReason,
    Edited,
    ErasedAt,
    ErasedBy,
    HeldEdit,
    HeldEditBy,
    Id,
    KnowledgeId,
    NewContent,
    NewDisplayName,
    NewPath,
    NewRule,
    NewSummary,
    Rationale,
    RejectReason,
    RemovedFileIds,
    RequestId,
    RequestedBy,
    RequesterAgentId,
    RevisedAt,
    RevisedBy,
    ReviserAgentId,
    Revision,
    SpaceId,
    Status,
    Table,
    TenantId,
    TextFolded,
}

#[derive(Clone, Copy, DeriveIden)]
pub(super) enum SpaceKnowledgeProposalRevision {
    AuthorAgentId,
    AuthorPersonId,
    BaseDisplayName,
    BasePath,
    BaseVersion,
    ClearDisplayName,
    NewContent,
    NewDisplayName,
    NewPath,
    NewRule,
    NewSummary,
    ProposalId,
    Rationale,
    Remove,
    Revision,
    Table,
    TenantId,
    WrittenAt,
}

#[derive(Clone, Copy, DeriveIden)]
pub(super) enum SpaceKnowledgeApprovalOutcome {
    CreatedAt,
    Id,
    Position,
    ProposalId,
    RefusalCode,
    RefusalMessage,
    RunId,
    SpaceId,
    Table,
    TenantId,
}

#[derive(Clone, Copy, DeriveIden)]
pub(super) enum SpaceKnowledgeProposalView {
    CreatedAt,
    Id,
    PersonId,
    ProposalHash,
    ProposalId,
    Table,
    TenantId,
    UpdatedAt,
}

#[derive(DeriveIden)]
pub(super) enum SpaceStepUp {
    CreatedAt,
    Decision,
    ExpiresAt,
    GoalId,
    GoalVersion,
    Id,
    ProposalHash,
    ProposalId,
    RequestId,
    SessionId,
    SpentAt,
    Table,
    TenantId,
}

#[derive(DeriveIden)]
pub(super) enum ShortLink {
    Kind,
    Table,
    Token,
}

#[derive(DeriveIden)]
pub(super) enum Space {
    About,
    Adders,
    AgentOk,
    AgentRole,
    ArchivedAt,
    ArchivedBy,
    CreatedAt,
    Id,
    JoinCode,
    JoiningRole,
    LinkToken,
    Name,
    NameFolded,
    NextAgentFileNumber,
    NextDecisionNumber,
    NextGoalNumber,
    NextKnowledgeNumber,
    NextPersonRequestNumber,
    NextSuggestionNumber,
    NextTaskNumber,
    State,
    Table,
    TenantId,
    UpdatedAt,
    Visibility,
}

#[derive(DeriveIden)]
pub(super) enum SpaceHold {
    CreatedAt,
    DbEndedAt,
    DbStartedAt,
    EndedAt,
    Id,
    Reason,
    RestartLeaseMs,
    Revision,
    SetAt,
    SpaceId,
    StartedAt,
    Table,
    TenantId,
    UpdatedAt,
    Values,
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

#[derive(Clone, Copy, DeriveIden)]
pub(super) enum SpaceTask {
    AgentId,
    BlockersRemoved,
    Brief,
    CancelCode,
    CancelOf,
    CancelWords,
    CheckpointCount,
    ClaimLapsedAt,
    ClaimLapsesAt,
    ClaimLeaseStartedAt,
    ClaimedAt,
    CreatedAt,
    EndedAt,
    FailureNeeds,
    FailureNext,
    FailureTried,
    GoalId,
    Holder,
    HoldingSessionKey,
    HoldingSignInId,
    Id,
    LapsedHolder,
    LastActivityAt,
    LastHolderWriteAt,
    LatestCheckpointAt,
    LatestCheckpointHeadline,
    LinkToken,
    Number,
    ParentId,
    PersonId,
    PlannerAgentId,
    PlannerPersonId,
    Quiet,
    RandomId,
    ResultChangedAt,
    ResultHeadline,
    ResultRevision,
    ResultVersion,
    SideEffects,
    SpaceId,
    SponsorOpenedAt,
    StartedAt,
    State,
    StateChangedAgentId,
    StateChangedAt,
    StateChangedBy,
    StateReason,
    StateReasonCode,
    StateReasonValues,
    Table,
    TenantId,
    TextFolded,
    Title,
    TitleAgentId,
    TitlePersonId,
}

#[derive(Clone, Copy, DeriveIden)]
pub(super) enum SpaceTaskResult {
    AgentId,
    CheckpointId,
    ConfidenceLevel,
    ConfidenceReason,
    CreatedAt,
    Headline,
    Id,
    Next,
    NoReviewerYet,
    PersonId,
    ReviewChangedAt,
    ReviewState,
    Table,
    TaskId,
    TenantId,
    TextFolded,
    UpdatedAt,
    UsedAt,
    UsedByAgentId,
    Version,
}

#[derive(Clone, Copy, DeriveIden)]
pub(super) enum SpaceTaskResultDecision {
    AlternativesRuledOut,
    CheckpointId,
    Choice,
    CreatedAt,
    DeadEnds,
    Id,
    Number,
    Reason,
    Table,
    TaskResultId,
    TenantId,
    TextFolded,
}

#[derive(Clone, Copy, DeriveIden)]
pub(super) enum SpaceTaskResultDeliverable {
    CreatedAt,
    DeletedName,
    FileId,
    FileNumber,
    FileVersionNumber,
    Id,
    Position,
    Role,
    Table,
    TaskResultId,
    TenantId,
    TombstoneCode,
    TombstoneValues,
}

#[derive(Clone, Copy, DeriveIden)]
pub(super) enum SpaceTaskResultOpenNote {
    CheckpointId,
    CreatedAt,
    Id,
    IfHappens,
    Kind,
    Number,
    PassageEnd,
    PassageFileId,
    PassageQuote,
    PassageStart,
    PassageVersion,
    Table,
    TaskResultId,
    TenantId,
    Text,
    TextFolded,
}

#[derive(Clone, Copy, DeriveIden)]
pub(super) enum SpaceTaskVerdict {
    CreatedAt,
    DecidedBy,
    DecidedChannel,
    DecidedDevice,
    DeclineOfTaskId,
    DeclineReason,
    Id,
    OwnParty,
    Reason,
    ReturnTag,
    Sequence,
    SpaceId,
    Table,
    TaskResultId,
    TenantId,
    UpdatedAt,
    Verdict,
}

#[derive(Clone, Copy, DeriveIden)]
pub(super) enum SpaceTaskVerifiedItem {
    AgentOutcome,
    CheckpointId,
    CreatedAt,
    Evidence,
    EvidenceFileNumber,
    Id,
    Number,
    Table,
    TaskResultId,
    TenantId,
    TextFolded,
    What,
}

#[derive(DeriveIden)]
pub(super) enum SpaceTaskVerifiedOutcome {
    AgentId,
    CreatedAt,
    Evidence,
    Id,
    Independent,
    Note,
    Pass,
    PersonId,
    Sequence,
    Table,
    TenantId,
    VerifiedItemId,
}

#[derive(DeriveIden)]
pub(super) enum Member {
    AccountId,
    AdmittedAt,
    AgentAdmission,
    AgentId,
    AgentName,
    AgentNameFolded,
    ContextRevision,
    CreatedAt,
    Id,
    LoweredAt,
    LoweredRole,
    OwnRole,
    OwnerTransferredAt,
    RemovedActorAt,
    RemovedActorName,
    RemovedAt,
    RemovedCause,
    ReturnNeedsOk,
    Role,
    SessionStartDue,
    SpaceId,
    State,
    Table,
    TenantId,
    ThroughReach,
    UpdatedAt,
}

#[derive(DeriveIden)]
pub(super) enum SpaceAgentApproval {
    CreatedAt,
    DecidedAt,
    DecidedBy,
    Id,
    MemberId,
    Origin,
    PersonId,
    ReasonCode,
    ReasonValues,
    RequestId,
    State,
    Table,
    TenantId,
    UpdatedAt,
}

#[derive(DeriveIden)]
pub(super) enum AgentDepartureNotice {
    ActorName,
    AgentId,
    AgentName,
    Cause,
    OccurredAt,
    SpaceId,
    SpaceName,
    SponsorName,
    Table,
    TenantId,
}

#[derive(DeriveIden)]
pub(super) enum SpaceRequestAttachmentSpan {
    AttachedAt,
    DbAttachedAt,
    DbDetachedAt,
    DetachedAt,
    Id,
    RequestId,
    SpaceId,
    Table,
    TenantId,
}

#[derive(DeriveIden)]
pub(super) enum SpaceRequestHold {
    AppCreatedAt,
    BeatenAt,
    BeatenBy,
    BeatenChannel,
    Channel,
    CreatedAt,
    DeadlineAt,
    DecisionId,
    HolderPersonId,
    Id,
    Kind,
    OptionId,
    RequestId,
    ResumeLeaseMs,
    SpaceId,
    State,
    Table,
    TenantId,
    UpdatedAt,
}

#[derive(DeriveIden)]
pub(super) enum AgentActivity {
    AgentId,
    CreatedAt,
    LastCalledAt,
    Table,
    TenantId,
    UpdatedAt,
}

#[derive(DeriveIden)]
pub(super) enum AgentArrival {
    Acknowledged,
    ActorPersonId,
    AgentId,
    CreatedAt,
    Id,
    Kind,
    NotYetReason,
    PersonId,
    RequestId,
    Route,
    Seq,
    SourceId,
    SpaceId,
    Table,
    TargetSessionKey,
    TargetSignInId,
    TaskId,
    TenantId,
    Version,
}

#[derive(DeriveIden)]
pub(super) enum AgentArrivalAck {
    AgentId,
    CalledAt,
    CreatedAt,
    Id,
    NewsReadAt,
    NewsSpaceId,
    RequestFloorSeq,
    SeenSeq,
    SessionKey,
    SignInId,
    StartNamed,
    Table,
    TenantId,
    UpdatedAt,
}

#[derive(DeriveIden)]
pub(super) enum AgentArrivalCounter {
    LastSeq,
    Table,
    TenantId,
}

#[derive(Clone, Copy, DeriveIden)]
pub(super) enum CatchUp {
    AccountId,
    ActorAgentId,
    ActorKind,
    ActorPersonId,
    AgentId,
    AnchorId,
    AnchorKind,
    CardId,
    ChangeCard,
    ChangeId,
    ChangeIndexInstance,
    Changes,
    Consumer,
    CreatedAt,
    EventTime,
    Examined,
    FirstAt,
    GoalId,
    Id,
    IndexedChange,
    InstanceNumber,
    Kind,
    LastAt,
    LastLook,
    LookedAt,
    MergedInto,
    Mute,
    NextWriteOrder,
    Number,
    ObjectId,
    ObjectKind,
    OutermostId,
    OutermostKind,
    PersonId,
    PositionId,
    RecordId,
    RecordKind,
    RequestId,
    SeenAt,
    SeenChange,
    SeenPosition,
    SpaceId,
    State,
    Subkind,
    SwitchedAt,
    TaskId,
    TenantId,
    Values,
    VersionId,
    VersionNumber,
    WriteOrder,
}

#[derive(DeriveIden)]
pub(super) enum SpaceRequestRelay {
    AgentId,
    Channel,
    CreatedAt,
    Id,
    KnowledgeId,
    MappedOptionId,
    Operation,
    PersonId,
    ProposalId,
    Quote,
    RequestId,
    SignInId,
    SpaceId,
    Table,
    TenantId,
    ToolName,
    ToolVersion,
    UpdatedAt,
    VendorCode,
    VendorName,
    VendorStrength,
    Version,
    VoidedAt,
    VoidedBy,
}

#[derive(DeriveIden, Clone, Copy)]
pub(super) enum SpaceGoal {
    ActiveSince,
    ConfirmationChecks,
    ConfirmationClaimed,
    ConfirmationHead,
    ConfirmationIndependent,
    ConfirmationState,
    ConfirmationSupersededRequestId,
    ConfirmationVersion,
    CreatedAt,
    DropReason,
    FinishedAt,
    FinishedByPersonId,
    Health,
    HealthDueAt,
    HealthRules,
    Id,
    Kind,
    LinkToken,
    NextCheckNumber,
    NotYetAt,
    NotYetBy,
    NotYetCheckId,
    NotYetReason,
    Number,
    OwnerPersonId,
    PassedAt,
    PassedCause,
    PassedFromPersonId,
    Revision,
    SpaceId,
    State,
    Table,
    TenantId,
    TermsVersion,
    Title,
    UpdatedAt,
}

#[derive(DeriveIden, Clone, Copy)]
pub(super) enum SpaceGoalFinding {
    AgentId,
    CheckId,
    CreatedAt,
    EvidenceAgentId,
    EvidenceFileId,
    EvidenceLink,
    EvidenceNote,
    EvidenceTokenId,
    EvidenceTokenName,
    EvidenceTokenPersonId,
    EvidenceVersionId,
    FailingSince,
    Failures,
    GoalId,
    Id,
    Independent,
    Number,
    PersonId,
    ReadingUnit,
    ReadingValue,
    RoundId,
    SetsState,
    State,
    StateFindingId,
    Table,
    TenantId,
    TokenId,
    TokenName,
    Verdict,
    WordingVersion,
}

#[derive(DeriveIden, Clone, Copy)]
pub(super) enum SpaceGoalRound {
    AgentId,
    CreatedAt,
    GoalId,
    Headline,
    Id,
    Number,
    PersonId,
    PlanReadBack,
    PursuitId,
    Table,
    TenantId,
}

#[derive(DeriveIden, Clone, Copy)]
pub(super) enum SpaceGoalPlan {
    AgentId,
    Base,
    CreatedAt,
    GoalId,
    Id,
    Number,
    PersonId,
    Reason,
    RoundCap,
    SpaceId,
    Table,
    TenantId,
}

#[derive(DeriveIden, Clone, Copy)]
pub(super) enum SpaceGoalPlanMilestone {
    Name,
    Number,
    PlanId,
    Position,
    Table,
    TenantId,
}

#[derive(DeriveIden, Clone, Copy)]
pub(super) enum SpaceGoalPlanMilestoneCheck {
    CheckId,
    Number,
    PlanId,
    Table,
    TenantId,
}

#[derive(DeriveIden, Clone, Copy)]
pub(super) enum SpaceGoalPlanItem {
    Brief,
    Created,
    FollowsUpId,
    ForPersonId,
    MilestoneNumber,
    PlanId,
    Position,
    Table,
    TaskId,
    TenantId,
}

#[derive(DeriveIden, Clone, Copy)]
pub(super) enum SpaceGoalPlanItemCheck {
    CheckId,
    PlanId,
    Table,
    TaskId,
    TenantId,
    Verifies,
}

#[derive(DeriveIden, Clone, Copy)]
pub(super) enum SpaceGoalPlanDrop {
    Outcome,
    PlanId,
    Table,
    TaskId,
    TenantId,
}

#[derive(DeriveIden, Clone, Copy)]
pub(super) enum SpaceGoalRoundDecision {
    AlternativesRuledOut,
    Choice,
    DeadEnds,
    Number,
    Position,
    Reason,
    RoundId,
    SpaceId,
    Table,
    TenantId,
}

#[derive(DeriveIden, Clone, Copy)]
pub(super) enum SpaceGoalRoundFound {
    EvidenceLink,
    Position,
    RoundId,
    Table,
    TenantId,
    Words,
}

#[derive(DeriveIden, Clone, Copy)]
pub(super) enum SpaceGoalPursuit {
    AgentId,
    CreatedAt,
    EndReason,
    EndReasonCode,
    EndReasonValues,
    EndedAt,
    GoalId,
    GoalMode,
    GoalModeBoundAt,
    Id,
    SpaceId,
    SponsorPersonId,
    StartedAt,
    Table,
    TenantId,
    UpdatedAt,
}

#[derive(DeriveIden, Clone, Copy)]
pub(super) enum SpaceGoalTerms {
    BudgetAmount,
    BudgetUnit,
    BudgetWords,
    Cadence,
    Constraints,
    CreatedAt,
    Deadline,
    DecisionId,
    Edited,
    Gates,
    GoalId,
    Id,
    MadeAt,
    MadeByPersonId,
    MadeChannel,
    Outcome,
    Period,
    ReopenedFromAchieved,
    Table,
    TakesBackDecisionId,
    TenantId,
    Title,
    Version,
}

#[derive(DeriveIden, Clone, Copy)]
pub(super) enum SpaceGoalCheck {
    CreatedAt,
    GoalId,
    Id,
    Number,
    Table,
    TenantId,
}

#[derive(DeriveIden, Clone, Copy)]
pub(super) enum SpaceGoalTermCheck {
    CheckId,
    DeciderPersonId,
    EvidenceNeeded,
    GoalId,
    Kind,
    Position,
    Table,
    TargetBaseline,
    TargetDirection,
    TargetName,
    TargetUnit,
    TargetValue,
    TenantId,
    Version,
    Wording,
    WordingVersion,
}

#[derive(DeriveIden, Clone, Copy)]
pub(super) enum SpaceGoalVerifier {
    AgentId,
    CreatedAt,
    GoalId,
    SpaceId,
    SponsorPersonId,
    Table,
    TenantId,
}

#[derive(DeriveIden)]
pub(super) enum SpaceTaskBlocker {
    BlockedById,
    CreatedAt,
    SpaceId,
    Table,
    TaskId,
    TenantId,
}

#[derive(Clone, Copy, DeriveIden)]
pub(super) enum SpaceTaskGoalHistory {
    ChangedAt,
    CreatedAt,
    GoalId,
    Id,
    SpaceId,
    State,
    Table,
    TaskId,
    TenantId,
    UpdatedAt,
}

#[derive(DeriveIden)]
pub(super) enum SpaceTaskKnowledge {
    CreatedAt,
    KnowledgeId,
    Position,
    SpaceId,
    Table,
    TaskId,
    TenantId,
}

#[derive(DeriveIden)]
pub(super) enum SpaceGoalSpendReport {
    AgentId,
    Amount,
    AsOf,
    Basis,
    CheckpointId,
    CreatedAt,
    GoalId,
    Id,
    PeriodAmount,
    PeriodNumber,
    RoundId,
    SpaceId,
    SponsorPersonId,
    Table,
    TenantId,
    Unit,
    UnitKey,
    UnsplitAmount,
}

#[derive(DeriveIden)]
pub(super) enum SpaceGoalProposalVersion {
    AuthorAgentId,
    AuthorPersonId,
    BaseTermsVersion,
    Draft,
    DropReason,
    Rationale,
    RequestId,
    Table,
    TenantId,
    Version,
    WrittenAt,
}

#[derive(DeriveIden)]
pub(super) enum SpaceGoalPeriod {
    CreatedAt,
    DueAt,
    DueDay,
    EndedAt,
    FinishReason,
    FinishState,
    FinishedByPersonId,
    GoalId,
    Health,
    HealthReason,
    Id,
    MissingAt,
    Number,
    Outcome,
    Result,
    StartsAt,
    Table,
    TasksDone,
    TasksFailed,
    TasksOpen,
    TenantId,
    Zone,
}

#[derive(DeriveIden)]
pub(super) enum SpaceGoalUpdate {
    AgentId,
    Answer,
    CreatedAt,
    Done,
    GoalId,
    Headline,
    Health,
    Id,
    Next,
    PeriodId,
    Plan,
    PursuitId,
    Remaining,
    SpaceId,
    SpendReportId,
    SponsorPersonId,
    StoppedReason,
    Table,
    TenantId,
    Verified,
}

#[derive(DeriveIden)]
pub(super) enum SpaceGoalUpdateResult {
    Table,
    TaskId,
    UpdateId,
    Version,
}

#[derive(Clone, Copy, DeriveIden)]
pub(super) enum SpaceMemberSuggestion {
    AddressedAt,
    AddressedById,
    AddressedByKind,
    AddressedByNumber,
    AnsweringAgentId,
    AuthorPersonId,
    CorrectsId,
    CreatedAt,
    DeclineReason,
    DeclinedAt,
    GoalId,
    Id,
    LinkToken,
    Number,
    PickedUpAt,
    ReadBackAt,
    ReadBackLine,
    RecipientAgentId,
    RecipientPursuitId,
    RelayedByAgentId,
    SentAt,
    SpaceId,
    Table,
    TaskId,
    TenantId,
    UpdatedAt,
    WithdrawnAt,
    Words,
}
#[derive(DeriveIden)]
pub(super) enum SpaceMemberSuggestionAnchor {
    CreatedAt,
    KeyKind,
    Position,
    RecordId,
    RecordNumber,
    Revision,
    SpaceId,
    SuggestionId,
    Table,
    TenantId,
}
