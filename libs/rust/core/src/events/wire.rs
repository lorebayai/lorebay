use std::collections::{BTreeMap, BTreeSet};

use anyhow::{Context, Result};
use chrono::Utc;
use lorebay_storage::{Scope, ScopeKind};
use sea_orm::{
    ColumnTrait, DatabaseTransaction, EntityTrait, PrimaryKeyTrait, QueryFilter, QuerySelect,
};
use serde_json::Value;
use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::{
    Actor, ActorChannel, ActorKind, Event, FactName, OWNER_AUTHORIZED, REQUEST_ASKER,
    REQUEST_ASKER_AGENT, REQUEST_WAITS_ON_AFTER, TARGET_PUBLIC_ID, keep_moment_facts,
    keep_moment_facts_batch, target_scope_kind,
};
use crate::domain::display_name_or_derived;
use crate::domain::id::encode_task_id;
use crate::domain::role_in_space;
use crate::domain::stored::require_stored_id;
use crate::entity::{
    member, space, space_agent_file, space_knowledge, space_person, space_task, space_tenant,
};
use crate::repository::MemberRepository;
use crate::{
    Caller, LibraryState, OperationWriteRecord, SpaceRole, TASK_ACCEPTED, TASK_DECLINED,
    TASK_FINISHED, TASK_FLAGS_CHANGED, TASK_ITEM_VERIFIED, TASK_RETURNED, TASK_REVIEW_ASKED,
    WriteOperation, WriteScope, read_role,
};

/// Records goal.terms_changed.
pub const GOAL_TERMS_CHANGED: EventKind = EventKind {
    name: "goal.terms_changed",
    version: 1,
};
/// Records goal.dropped.
pub const GOAL_DROPPED: EventKind = EventKind {
    name: "goal.dropped",
    version: 1,
};
/// Records goal.achieved.
pub const GOAL_ACHIEVED: EventKind = EventKind {
    name: "goal.achieved",
    version: 1,
};
/// Records goal.not_yet.
pub const GOAL_NOT_YET: EventKind = EventKind {
    name: "goal.not_yet",
    version: 1,
};
/// Records goal.reopened.
pub const GOAL_REOPENED: EventKind = EventKind {
    name: "goal.reopened",
    version: 1,
};
/// Records goal.health_changed.
pub const GOAL_HEALTH_CHANGED: EventKind = EventKind {
    name: "goal.health_changed",
    version: 1,
};
/// Records finding.added.
pub const FINDING_ADDED: EventKind = EventKind {
    name: "finding.added",
    version: 1,
};
/// Records round.added.
pub const ROUND_ADDED: EventKind = EventKind {
    name: "round.added",
    version: 1,
};
/// Records goal.verifier_joined.
pub const GOAL_VERIFIER_JOINED: EventKind = EventKind {
    name: "goal.verifier_joined",
    version: 1,
};
/// Records goal.pursuit_started.
pub const GOAL_PURSUIT_STARTED: EventKind = EventKind {
    name: "goal.pursuit_started",
    version: 1,
};
/// Records goal.pursuit_released.
pub const GOAL_PURSUIT_RELEASED: EventKind = EventKind {
    name: "goal.pursuit_released",
    version: 1,
};
/// A person set a finite goal.
pub const GOAL_SET: EventKind = EventKind {
    name: "goal.set",
    version: 1,
};
/// A goal passed to its next eligible owner.
pub const GOAL_OWNER_CHANGED: EventKind = EventKind {
    name: "goal.owner_changed",
    version: 1,
};

/// A person started an export.
pub const EXPORT_CREATED: EventKind = EventKind {
    name: "export.created",
    version: 1,
};

/// An export became ready. Its recipients are whom to tell: the starter, unless the CLI started it.
pub const EXPORT_READY: EventKind = EventKind {
    name: "export.ready",
    version: 1,
};

/// A lead's decline of a pending agent join.
pub const AGENT_DECLINED: EventKind = EventKind {
    name: "agent.declined",
    version: 1,
};
/// One required OK for an agent join.
pub const AGENT_OK_GIVEN: EventKind = EventKind {
    name: "agent.ok_given",
    version: 1,
};
/// A stable agent identity renamed.
pub const AGENT_RENAMED: EventKind = EventKind {
    name: "agent.renamed",
    version: 1,
};
/// A person membership newly active, or an agent membership newly active or pending.
pub const MEMBER_JOINED: EventKind = EventKind {
    name: "member.joined",
    version: 1,
};
/// A space membership ended directly, at disconnect or archive, or when its sponsor departs.
pub const AGENT_REMOVED: EventKind = EventKind {
    name: "agent.removed_from_space",
    version: 1,
};
pub const SPACE_ARCHIVED: EventKind = EventKind {
    name: "space.archived",
    version: 1,
};
pub const SPACE_HOLD_CHANGED: EventKind = EventKind {
    name: "space.hold_changed",
    version: 1,
};
pub const SPACE_DELETED: EventKind = EventKind {
    name: "space.deleted",
    version: 1,
};
pub const SPACE_RESTORED: EventKind = EventKind {
    name: "space.restored",
    version: 1,
};
/// `RotateJoinCode`.
pub const SPACE_JOIN_CODE_ROTATED: EventKind = EventKind {
    name: "space.join_code_rotated",
    version: 1,
};
pub const PIN_ADDED: EventKind = EventKind {
    name: "pin.added",
    version: 1,
};
pub const PIN_MOVED: EventKind = EventKind {
    name: "pin.moved",
    version: 1,
};
pub const PIN_REMOVED: EventKind = EventKind {
    name: "pin.removed",
    version: 1,
};
pub const COMMENT_ADDED: EventKind = EventKind {
    name: "comment.added",
    version: 1,
};
pub const COMMENT_DELETED: EventKind = EventKind {
    name: "comment.deleted",
    version: 1,
};
pub const COMMENT_EDITED: EventKind = EventKind {
    name: "comment.edited",
    version: 1,
};
pub const COMMENT_REMOVED: EventKind = EventKind {
    name: "comment.removed",
    version: 1,
};
/// `LinkFile`: an external link recorded on a task.
pub const FILE_LINKED: EventKind = EventKind {
    name: "file.linked",
    version: 1,
};
/// `AddRenditions`: a rendition was recorded or gave up, with its `rendition` and `state`.
pub const FILE_VERSION_PREVIEW_CHANGED: EventKind = EventKind {
    name: "file_version.preview_changed",
    version: 1,
};
/// A storage job or caller write ended a store with nothing committed.
pub const FILE_STORE_ENDED: EventKind = EventKind {
    name: "file.store_ended",
    version: 1,
};
/// A storage job released a committed object's bytes.
pub const FILE_BYTES_FREED: EventKind = EventKind {
    name: "file.bytes_freed",
    version: 1,
};
/// `CompleteAgentFile`: a file committed.
pub const FILE_UPLOADED: EventKind = EventKind {
    name: "file.uploaded",
    version: 1,
};
/// `DeleteAgentFile`, with [`OWNER_AUTHORIZED`] in its metadata.
pub const FILE_VERSION_DELETED: EventKind = EventKind {
    name: "file.version_deleted",
    version: 1,
};
/// Each applied approval of a Knowledge proposal.
pub const KNOWLEDGE_APPROVED: EventKind = EventKind {
    name: "knowledge.approved",
    version: 1,
};
/// `RejectPersonRequest`: each declined proposal, save the proposer's own that closes its request.
pub const KNOWLEDGE_DECLINED: EventKind = EventKind {
    name: "knowledge.declined",
    version: 1,
};
/// `ChangeKnowledgeEntry`.
pub const KNOWLEDGE_EDITED: EventKind = EventKind {
    name: "knowledge.edited",
    version: 1,
};
/// A new version left an open proposal that no longer applies.
pub const KNOWLEDGE_OUT_OF_DATE: EventKind = EventKind {
    name: "knowledge.out_of_date",
    version: 1,
};
/// `SubmitPersonRequest`: proposals opened on a new parent or appended to an already open parent.
pub const KNOWLEDGE_PROPOSED: EventKind = EventKind {
    name: "knowledge.proposed",
    version: 1,
};
/// A direct or approved Knowledge deletion that writes a deletion version.
pub const KNOWLEDGE_REMOVED: EventKind = EventKind {
    name: "knowledge.removed",
    version: 1,
};
/// `RollBackKnowledgeEntry`: an earlier version restored, a removed entry included.
pub const KNOWLEDGE_RESTORED: EventKind = EventKind {
    name: "knowledge.restored",
    version: 1,
};
/// An entry marked or unmarked as a Rule.
pub const KNOWLEDGE_RULE_CHANGED: EventKind = EventKind {
    name: "knowledge.rule_changed",
    version: 1,
};
/// `CreateKnowledgeEntry`.
pub const KNOWLEDGE_WRITTEN: EventKind = EventKind {
    name: "knowledge.written",
    version: 1,
};
/// `AddMember`: a moment for the person added.
pub const MEMBER_ADDED: EventKind = EventKind {
    name: "member.added",
    version: 1,
};
/// `ChangeMember`: a moment for a person made an Owner or a Viewer.
pub const MEMBER_CHANGED: EventKind = EventKind {
    name: "member.changed",
    version: 1,
};
/// `RemoveMember`: a moment for the person removed.
pub const MEMBER_REMOVED: EventKind = EventKind {
    name: "member.removed",
    version: 1,
};
/// A voluntary tenant departure ends this person's membership in the named space.
pub const MEMBER_LEFT: EventKind = EventKind {
    name: "member.left",
    version: 1,
};
/// `AddPerson`: a moment for the person.
pub const PERSON_ADDED: EventKind = EventKind {
    name: "person.added",
    version: 1,
};
/// `ChangePerson`, with `metadata.before.role` and `metadata.after.role` only for a role change.
pub const PERSON_CHANGED: EventKind = EventKind {
    name: "person.changed",
    version: 1,
};
/// `RemovePerson`, with `metadata.left` true for a leaving: a moment for the person.
pub const PERSON_REMOVED: EventKind = EventKind {
    name: "person.removed",
    version: 1,
};
/// `ChangePersonGrants`: the operation's stored before and after grants.
pub const PERSON_GRANTS_CHANGED: EventKind = EventKind {
    name: "person.grants_changed",
    version: 1,
};
/// `ChangeSpaceRoleCap`: metadata `before` and `after` each hold `space_role_cap`, with its role and setter or null.
pub const PERSON_SPACE_ROLE_CAP_CHANGED: EventKind = EventKind {
    name: "person.space_role_cap_changed",
    version: 1,
};
/// Automatic membership or person departure passes an open request on, with its actual before and after assignees.
pub const REQUEST_PASSED_ON: EventKind = EventKind {
    name: "request.passed_on",
    version: 1,
};
/// A decision recorded in a person's name was taken back.
pub const REQUEST_DECISION_VOIDED: EventKind = EventKind {
    name: "request.decision_voided",
    version: 1,
};
/// The holder's Not me started counting down; it reaches no one else.
pub const REQUEST_HELD: EventKind = EventKind {
    name: "request.held",
    version: 1,
};
/// The holder undid a counting Not me; it reaches no one else.
pub const REQUEST_HOLD_TAKEN_BACK: EventKind = EventKind {
    name: "request.hold_taken_back",
    version: 1,
};
/// `SubmitPersonRequest`: a moment for its waiter, with immutable request routing facts.
pub const REQUEST_CREATED: EventKind = EventKind {
    name: "request.created",
    version: 1,
};
/// `MarkRequestOpened`: the first opening by the person a request waits on.
pub const REQUEST_OPENED: EventKind = EventKind {
    name: "request.opened",
    version: 1,
};
/// `AddRequestReminders`: a moment for the person an open request waits on once due.
pub const REQUEST_REMINDER_DUE: EventKind = EventKind {
    name: "request.reminder_due",
    version: 1,
};
/// A request's resolution: a moment for its personal asker, naming the recorded decision when present.
pub const REQUEST_RESOLVED: EventKind = EventKind {
    name: "request.resolved",
    version: 1,
};
/// A task gained a newer result than an open request targets.
pub const REQUEST_STALE: EventKind = EventKind {
    name: "request.stale",
    version: 1,
};
/// `RevisePersonRequest` and `WithdrawRequest`.
pub const REQUEST_REVISED: EventKind = EventKind {
    name: "request.revised",
    version: 1,
};
/// An explicit withdrawal, or a request withdrawn by departure cleanup.
pub const REQUEST_WITHDRAWN: EventKind = EventKind {
    name: "request.withdrawn",
    version: 1,
};
/// `ChangeSpace`, with before and after values for the settings that changed.
pub const SPACE_CHANGED: EventKind = EventKind {
    name: "space.changed",
    version: 1,
};
/// `CreateSpace`.
pub const SPACE_CREATED: EventKind = EventKind {
    name: "space.created",
    version: 1,
};
/// A task canceled directly, by departure or by a parent cancellation cascade.
pub const TASK_CANCELED: EventKind = EventKind {
    name: "task.canceled",
    version: 1,
};
/// A departure returns a held plan to its planner.
pub const TASK_UNCLAIMED: EventKind = EventKind {
    name: "task.unclaimed",
    version: 1,
};
/// `ChangeTask`.
pub const TASK_CHANGED: EventKind = EventKind {
    name: "task.changed",
    version: 1,
};
/// `AddCheckpoint`.
pub const TASK_CHECKPOINT_ADDED: EventKind = EventKind {
    name: "task.checkpoint_added",
    version: 1,
};
/// `ClaimTask`.
pub const TASK_CLAIMED: EventKind = EventKind {
    name: "task.claimed",
    version: 1,
};
/// `CreateTask`: a planned task.
pub const TASK_PLANNED: EventKind = EventKind {
    name: "task.planned",
    version: 1,
};
/// `StartTask`.
pub const TASK_STARTED: EventKind = EventKind {
    name: "task.started",
    version: 1,
};
/// `ChangeTenant`.
pub const TENANT_CHANGED: EventKind = EventKind {
    name: "tenant.changed",
    version: 1,
};
/// `CreateTenant`.
pub const TENANT_CREATED: EventKind = EventKind {
    name: "tenant.created",
    version: 1,
};
/// `DeleteTenant`: a moment for each of its people.
pub const TENANT_DELETED: EventKind = EventKind {
    name: "tenant.deleted",
    version: 1,
};

pub const ACCOUNT_CREATED: EventKind = EventKind {
    name: "account.created",
    version: 1,
};
pub const ACCOUNT_DELETION_STARTED: EventKind = EventKind {
    name: "account.deletion_started",
    version: 1,
};
pub const ACCOUNT_DELETED: EventKind = EventKind {
    name: "account.deleted",
    version: 1,
};
pub const ACCOUNT_STOP_CHANGED: EventKind = EventKind {
    name: "account.stop_changed",
    version: 1,
};

/// A kind and its schema version, defined beside the write operations that record it.
#[derive(Clone, Copy, Debug, Eq, PartialEq, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct EventKind {
    /// `<object>.<what happened>`.
    pub name: &'static str,
    /// At least 1. It rises when a field's meaning changes or a field goes.
    pub version: i16,
}

/// Every kind Core records, with its schema versions, for consumers that name the kinds they take.
pub fn event_kinds() -> BTreeMap<String, Vec<i16>> {
    CORE_KINDS
        .iter()
        .map(|kind| (kind.name.to_owned(), vec![kind.version]))
        .collect()
}

pub const KNOWLEDGE_DISMISSED: EventKind = EventKind {
    name: "knowledge.dismissed",
    version: 1,
};
pub const KNOWLEDGE_TAKEN_BACK: EventKind = EventKind {
    name: "knowledge.taken_back",
    version: 1,
};

const CORE_KINDS: &[EventKind] = &[
    GOAL_TERMS_CHANGED,
    GOAL_DROPPED,
    GOAL_ACHIEVED,
    GOAL_NOT_YET,
    GOAL_REOPENED,
    GOAL_HEALTH_CHANGED,
    GOAL_PURSUIT_STARTED,
    GOAL_PURSUIT_RELEASED,
    FINDING_ADDED,
    ROUND_ADDED,
    GOAL_VERIFIER_JOINED,
    GOAL_SET,
    GOAL_OWNER_CHANGED,
    KNOWLEDGE_DISMISSED,
    KNOWLEDGE_TAKEN_BACK,
    AGENT_DECLINED,
    AGENT_OK_GIVEN,
    AGENT_RENAMED,
    MEMBER_JOINED,
    AGENT_REMOVED,
    SPACE_JOIN_CODE_ROTATED,
    PIN_ADDED,
    PIN_MOVED,
    PIN_REMOVED,
    COMMENT_ADDED,
    COMMENT_DELETED,
    COMMENT_EDITED,
    COMMENT_REMOVED,
    FILE_BYTES_FREED,
    FILE_LINKED,
    FILE_STORE_ENDED,
    FILE_VERSION_PREVIEW_CHANGED,
    FILE_UPLOADED,
    FILE_VERSION_DELETED,
    KNOWLEDGE_APPROVED,
    KNOWLEDGE_DECLINED,
    KNOWLEDGE_EDITED,
    KNOWLEDGE_OUT_OF_DATE,
    KNOWLEDGE_PROPOSED,
    KNOWLEDGE_REMOVED,
    KNOWLEDGE_RESTORED,
    KNOWLEDGE_RULE_CHANGED,
    KNOWLEDGE_WRITTEN,
    MEMBER_ADDED,
    MEMBER_CHANGED,
    MEMBER_LEFT,
    MEMBER_REMOVED,
    PERSON_ADDED,
    PERSON_CHANGED,
    PERSON_GRANTS_CHANGED,
    PERSON_SPACE_ROLE_CAP_CHANGED,
    PERSON_REMOVED,
    REQUEST_CREATED,
    REQUEST_DECISION_VOIDED,
    REQUEST_HELD,
    REQUEST_HOLD_TAKEN_BACK,
    REQUEST_OPENED,
    REQUEST_PASSED_ON,
    REQUEST_REMINDER_DUE,
    REQUEST_RESOLVED,
    REQUEST_REVISED,
    REQUEST_STALE,
    REQUEST_WITHDRAWN,
    SPACE_ARCHIVED,
    SPACE_DELETED,
    SPACE_HOLD_CHANGED,
    SPACE_CHANGED,
    SPACE_CREATED,
    SPACE_RESTORED,
    TASK_ACCEPTED,
    TASK_CANCELED,
    TASK_UNCLAIMED,
    TASK_CHANGED,
    TASK_CHECKPOINT_ADDED,
    TASK_DECLINED,
    TASK_FINISHED,
    TASK_FLAGS_CHANGED,
    TASK_ITEM_VERIFIED,
    TASK_CLAIMED,
    TASK_PLANNED,
    TASK_RETURNED,
    TASK_REVIEW_ASKED,
    TASK_STARTED,
    TENANT_CHANGED,
    TENANT_CREATED,
    TENANT_DELETED,
    ACCOUNT_CREATED,
    ACCOUNT_DELETION_STARTED,
    ACCOUNT_DELETED,
    ACCOUNT_STOP_CHANGED,
];
const LEFT: &str = "left";
const PERSON: &str = "person";
const ROLE: &str = "role";
/// On a role change of a person who read as a Viewer before it, so they aren't told again.
pub(crate) const ALREADY_VIEWER: &str = "already_viewer";

/// The operation's name on its events and the kind it records; `None` where no contract names a kind.
const fn wire(operation: WriteOperation) -> (&'static str, Option<EventKind>) {
    (operation_name(operation), event_kind(operation))
}

#[expect(
    clippy::too_many_lines,
    reason = "exhaustive write-operation registry keeps every operation explicit"
)]
const fn operation_name(operation: WriteOperation) -> &'static str {
    match operation {
        WriteOperation::AnswerRequest => "AnswerRequest",
        WriteOperation::ApproveRequest => "ApproveRequest",
        WriteOperation::AskApproval => "AskApproval",
        WriteOperation::AskQuestion => "AskQuestion",
        WriteOperation::DeclineRequest => "DeclineRequest",
        WriteOperation::RecordRequestPickup => "RecordRequestPickup",
        WriteOperation::MarkRequestOpened => "MarkRequestOpened",
        WriteOperation::RecordSpaceContextDelivery => "RecordSpaceContextDelivery",
        WriteOperation::RecordStepUpOpener => "RecordStepUpOpener",
        WriteOperation::AcceptTask => "AcceptTask",
        WriteOperation::AddCheckpoint => "AddCheckpoint",
        WriteOperation::AddPin => "AddPin",
        WriteOperation::ChangeGoal => "ChangeGoal",
        WriteOperation::ChangeGoalGates => "ChangeGoalGates",
        WriteOperation::ChangeGoalHealth => "ChangeGoalHealth",
        WriteOperation::DropGoal => "DropGoal",
        WriteOperation::ConfirmGoal => "ConfirmGoal",
        WriteOperation::NotYetGoal => "NotYetGoal",
        WriteOperation::AddFinding => "AddFinding",
        WriteOperation::AddRound => "AddRound",
        WriteOperation::JoinGoal => "JoinGoal",
        WriteOperation::PursueGoal => "PursueGoal",
        WriteOperation::ReleaseGoal => "ReleaseGoal",
        WriteOperation::ReopenGoal => "ReopenGoal",
        WriteOperation::SetGoal => "SetGoal",
        WriteOperation::MovePin => "MovePin",
        WriteOperation::RemovePin => "RemovePin",
        WriteOperation::AddComment => "AddComment",
        WriteOperation::AddExportContents => "AddExportContents",
        WriteOperation::AddMember => "AddMember",
        WriteOperation::AddPerson => "AddPerson",
        WriteOperation::AddRenditions => "AddRenditions",
        WriteOperation::AddRequestReminders => "AddRequestReminders",
        WriteOperation::ApprovePersonRequest => "ApprovePersonRequest",
        WriteOperation::ApprovePersonalContextProposal => "ApprovePersonalContextProposal",
        WriteOperation::BindAgentSession => "BindAgentSession",
        WriteOperation::CancelTask => "CancelTask",
        WriteOperation::ChangeAccountStop => "ChangeAccountStop",
        WriteOperation::ChangeLapsedClaims => "ChangeLapsedClaims",
        WriteOperation::ChangeQuietFlags => "ChangeQuietFlags",
        WriteOperation::ChangeKnowledgeEntry => "ChangeKnowledgeEntry",
        WriteOperation::ChangeMember => "ChangeMember",
        WriteOperation::ChangePerson => "ChangePerson",
        WriteOperation::ChangePersonGrants => "ChangePersonGrants",
        WriteOperation::ChangePassword => "ChangePassword",
        WriteOperation::ChangeProfile => "ChangeProfile",
        WriteOperation::ChangeNotificationSettings => "ChangeNotificationSettings",
        WriteOperation::ChangeSpace => "ChangeSpace",
        WriteOperation::ChangeSpaceRoleCap => "ChangeSpaceRoleCap",
        WriteOperation::ChangeSpaceLayout => "ChangeSpaceLayout",
        WriteOperation::ChangeSpaceTemplate => "ChangeSpaceTemplate",
        WriteOperation::RestoreSpaceLayout => "RestoreSpaceLayout",
        WriteOperation::HideSetupCard => "HideSetupCard",
        WriteOperation::DismissSetupCard => "DismissSetupCard",
        WriteOperation::ChangeTask => "ChangeTask",
        WriteOperation::ChangeTenant => "ChangeTenant",
        WriteOperation::ClaimTask => "ClaimTask",
        WriteOperation::CompleteAgentFile => "CompleteAgentFile",
        WriteOperation::CreateAccount => "CreateAccount",
        WriteOperation::AddRun => "AddRun",
        WriteOperation::CreateAgentSignIn => "CreateAgentSignIn",
        WriteOperation::CreateCliSignIn => "CreateCliSignIn",
        WriteOperation::DeleteCliSignIn => "DeleteCliSignIn",
        WriteOperation::CreateExport => "CreateExport",
        WriteOperation::CreateKnowledgeEntry => "CreateKnowledgeEntry",
        WriteOperation::CreateSession => "CreateSession",
        WriteOperation::CreateSetupLink => "CreateSetupLink",
        WriteOperation::CreateConfirmLink => "CreateConfirmLink",
        WriteOperation::CreateSpace => "CreateSpace",
        WriteOperation::CreateStepUp => "CreateStepUp",
        WriteOperation::CreateTask => "CreateTask",
        WriteOperation::CreateTenant => "CreateTenant",
        WriteOperation::DeclineAgent => "DeclineAgent",
        WriteOperation::DeclinePersonalContextProposal => "DeclinePersonalContextProposal",
        WriteOperation::DeclineTask => "DeclineTask",
        WriteOperation::DeleteAccount => "DeleteAccount",
        WriteOperation::DeleteAgentFile => "DeleteAgentFile",
        WriteOperation::DeleteComment => "DeleteComment",
        WriteOperation::DeleteExpiredAuthorizationCodes => "DeleteExpiredAuthorizationCodes",
        WriteOperation::DeleteExpiredConsentHandOffs => "DeleteExpiredConsentHandOffs",
        WriteOperation::DeleteExpiredDeviceSignInRequests => "DeleteExpiredDeviceSignInRequests",
        WriteOperation::DeleteExpiredSignIns => "DeleteExpiredSignIns",
        WriteOperation::DeleteKnowledgeEntry => "DeleteKnowledgeEntry",
        WriteOperation::DeletePersonalContext => "DeletePersonalContext",
        WriteOperation::DeleteReadyExports => "DeleteReadyExports",
        WriteOperation::AddAccountEvent => "AddAccountEvent",
        WriteOperation::ChangeSession => "ChangeSession",
        WriteOperation::DeleteSession => "DeleteSession",
        WriteOperation::DeleteSpace => "DeleteSpace",
        WriteOperation::DeleteReplacedRefreshTokens => "DeleteReplacedRefreshTokens",
        WriteOperation::DeleteTask => "DeleteTask",
        WriteOperation::DeleteTenant => "DeleteTenant",
        WriteOperation::DeleteUnusedClients => "DeleteUnusedClients",
        WriteOperation::DisconnectAgent => "DisconnectAgent",
        WriteOperation::DisconnectSignIn => "DisconnectSignIn",
        WriteOperation::EditComment => "EditComment",
        WriteOperation::RemoveComment => "RemoveComment",
        WriteOperation::EndAbandonedStores => "EndAbandonedStores",
        WriteOperation::FinishTask => "FinishTask",
        WriteOperation::JoinSpace => "JoinSpace",
        WriteOperation::JoinSpaceAsOwner => "JoinSpaceAsOwner",
        WriteOperation::LinkFile => "LinkFile",
        WriteOperation::MarkInboxRead => "MarkInboxRead",
        WriteOperation::MarkSeen => "MarkSeen",
        WriteOperation::AddHomeOpen => "AddHomeOpen",
        WriteOperation::ChangeHomeLayout => "ChangeHomeLayout",
        WriteOperation::ChangeHomePins => "ChangeHomePins",
        WriteOperation::ChangeHomeTemplate => "ChangeHomeTemplate",
        WriteOperation::CreateHomeLayout => "CreateHomeLayout",
        WriteOperation::HideHomeSuggestion => "HideHomeSuggestion",
        WriteOperation::RestoreHomeLayout => "RestoreHomeLayout",
        WriteOperation::MarkUnusedAgentSignIn => "MarkUnusedAgentSignIn",
        WriteOperation::OkAgent => "OkAgent",
        WriteOperation::WithdrawPersonRequest => "WithdrawPersonRequest",
        WriteOperation::WithdrawRequest => "WithdrawRequest",
        WriteOperation::PassPersonRequest => "PassPersonRequest",
        WriteOperation::ProposePersonalContext => "ProposePersonalContext",
        WriteOperation::RefuseAgentFile => "RefuseAgentFile",
        WriteOperation::RegisterAgentFile => "RegisterAgentFile",
        WriteOperation::RejectPersonRequest => "RejectPersonRequest",
        WriteOperation::DismissKnowledge => "DismissKnowledge",
        WriteOperation::NotMeKnowledge => "NotMeKnowledge",
        WriteOperation::NotMeRequest => "NotMeRequest",
        WriteOperation::RemoveAgent => "RemoveAgent",
        WriteOperation::RemoveMember => "RemoveMember",
        WriteOperation::RemovePerson => "RemovePerson",
        WriteOperation::ReturnTask => "ReturnTask",
        WriteOperation::ReviewTask => "ReviewTask",
        WriteOperation::RevisePersonRequest => "RevisePersonRequest",
        WriteOperation::RevokeExports => "RevokeExports",
        WriteOperation::RollBackKnowledgeEntry => "RollBackKnowledgeEntry",
        WriteOperation::ArchiveSpace => "ArchiveSpace",
        WriteOperation::ChangeSpaceHold => "ChangeSpaceHold",
        WriteOperation::RestoreSpace => "RestoreSpace",
        WriteOperation::RotateJoinCode => "RotateJoinCode",
        WriteOperation::RuleKnowledge => "RuleKnowledge",
        WriteOperation::SetPersonalContext => "SetPersonalContext",
        WriteOperation::StartTask => "StartTask",
        WriteOperation::SubmitPersonRequest => "SubmitPersonRequest",
        WriteOperation::VerifyTask => "VerifyTask",
    }
}

#[expect(
    clippy::too_many_lines,
    reason = "exhaustive write-operation registry keeps every operation explicit"
)]
const fn event_kind(operation: WriteOperation) -> Option<EventKind> {
    match operation {
        WriteOperation::AcceptTask => Some(TASK_ACCEPTED),
        WriteOperation::AskQuestion | WriteOperation::AskApproval => Some(REQUEST_CREATED),
        WriteOperation::AnswerRequest
        | WriteOperation::ApproveRequest
        | WriteOperation::DeclineRequest => Some(REQUEST_RESOLVED),
        WriteOperation::RecordRequestPickup => None,
        WriteOperation::MarkRequestOpened => Some(REQUEST_OPENED),
        WriteOperation::RecordSpaceContextDelivery => None,
        WriteOperation::RecordStepUpOpener => None,
        WriteOperation::AddCheckpoint => Some(TASK_CHECKPOINT_ADDED),
        WriteOperation::AddPin => Some(PIN_ADDED),
        WriteOperation::ChangeGoal | WriteOperation::ChangeGoalGates => Some(GOAL_TERMS_CHANGED),
        WriteOperation::DropGoal => Some(GOAL_DROPPED),
        WriteOperation::ConfirmGoal => Some(GOAL_ACHIEVED),
        WriteOperation::NotYetGoal => Some(GOAL_NOT_YET),
        WriteOperation::AddFinding => Some(FINDING_ADDED),
        WriteOperation::AddRound => Some(ROUND_ADDED),
        WriteOperation::JoinGoal => Some(GOAL_VERIFIER_JOINED),
        WriteOperation::PursueGoal => Some(GOAL_PURSUIT_STARTED),
        WriteOperation::ReleaseGoal => Some(GOAL_PURSUIT_RELEASED),
        WriteOperation::ReopenGoal => Some(GOAL_REOPENED),
        WriteOperation::ChangeGoalHealth => Some(GOAL_HEALTH_CHANGED),
        WriteOperation::SetGoal => Some(GOAL_SET),
        WriteOperation::MovePin => Some(PIN_MOVED),
        WriteOperation::RemovePin => Some(PIN_REMOVED),
        WriteOperation::AddComment => Some(COMMENT_ADDED),
        WriteOperation::AddMember => Some(MEMBER_ADDED),
        WriteOperation::AddPerson => Some(PERSON_ADDED),
        WriteOperation::AddRenditions => Some(FILE_VERSION_PREVIEW_CHANGED),
        WriteOperation::AddRequestReminders => Some(REQUEST_REMINDER_DUE),
        WriteOperation::ApprovePersonRequest => Some(REQUEST_RESOLVED),
        WriteOperation::ApprovePersonalContextProposal => None,
        WriteOperation::BindAgentSession => None,
        WriteOperation::CancelTask => Some(crate::TASK_CANCELED),
        WriteOperation::ChangeAccountStop => Some(ACCOUNT_STOP_CHANGED),
        WriteOperation::ChangeLapsedClaims | WriteOperation::ChangeQuietFlags => None,
        WriteOperation::ChangeKnowledgeEntry => Some(KNOWLEDGE_EDITED),
        WriteOperation::ChangeMember => Some(MEMBER_CHANGED),
        WriteOperation::ChangePerson => Some(PERSON_CHANGED),
        WriteOperation::ChangePersonGrants => Some(PERSON_GRANTS_CHANGED),
        WriteOperation::ChangePassword => None,
        WriteOperation::ChangeProfile => None,
        WriteOperation::ChangeNotificationSettings => None,
        WriteOperation::ChangeSpace => Some(SPACE_CHANGED),
        WriteOperation::ChangeSpaceRoleCap => Some(PERSON_SPACE_ROLE_CAP_CHANGED),
        WriteOperation::ChangeTask => Some(TASK_CHANGED),
        WriteOperation::ChangeTenant => Some(TENANT_CHANGED),
        WriteOperation::ClaimTask => Some(TASK_CLAIMED),
        WriteOperation::CompleteAgentFile => Some(FILE_UPLOADED),
        WriteOperation::CreateAccount => Some(ACCOUNT_CREATED),
        WriteOperation::AddRun => None,
        WriteOperation::CreateAgentSignIn => None,
        WriteOperation::CreateCliSignIn => None,
        WriteOperation::DeleteCliSignIn => None,
        WriteOperation::CreateKnowledgeEntry => Some(KNOWLEDGE_WRITTEN),
        WriteOperation::CreateSession
        | WriteOperation::CreateSetupLink
        | WriteOperation::CreateConfirmLink
        | WriteOperation::CreateStepUp => None,
        WriteOperation::CreateSpace => Some(SPACE_CREATED),
        WriteOperation::CreateTask => Some(TASK_PLANNED),
        WriteOperation::CreateTenant => Some(TENANT_CREATED),
        WriteOperation::DeclineAgent => Some(AGENT_DECLINED),
        WriteOperation::DeclinePersonalContextProposal => None,
        WriteOperation::DeclineTask => Some(TASK_DECLINED),
        WriteOperation::DeleteAccount => None,
        WriteOperation::DeleteAgentFile => Some(FILE_VERSION_DELETED),
        WriteOperation::DeleteComment => Some(COMMENT_DELETED),
        WriteOperation::DeleteExpiredAuthorizationCodes => None,
        WriteOperation::DeleteExpiredConsentHandOffs => None,
        WriteOperation::DeleteExpiredDeviceSignInRequests => None,
        WriteOperation::DeleteExpiredSignIns => None,
        WriteOperation::DeleteKnowledgeEntry => Some(KNOWLEDGE_REMOVED),
        WriteOperation::DeletePersonalContext => None,
        WriteOperation::AddAccountEvent => None,
        WriteOperation::ChangeSession => None,
        WriteOperation::DeleteSession => None,
        WriteOperation::DeleteReplacedRefreshTokens => None,
        WriteOperation::DeleteTask => None,
        WriteOperation::DeleteTenant => Some(TENANT_DELETED),
        WriteOperation::DeleteUnusedClients => None,
        WriteOperation::DisconnectAgent => None,
        WriteOperation::DisconnectSignIn => None,
        WriteOperation::EditComment => Some(COMMENT_EDITED),
        WriteOperation::RemoveComment => Some(COMMENT_REMOVED),
        WriteOperation::EndAbandonedStores => Some(FILE_STORE_ENDED),
        WriteOperation::FinishTask => Some(TASK_FINISHED),
        WriteOperation::JoinSpace => None,
        WriteOperation::JoinSpaceAsOwner => None,
        WriteOperation::LinkFile => Some(FILE_LINKED),
        WriteOperation::MarkInboxRead | WriteOperation::MarkSeen => None,
        WriteOperation::AddHomeOpen
        | WriteOperation::ChangeHomeLayout
        | WriteOperation::ChangeHomePins
        | WriteOperation::ChangeHomeTemplate
        | WriteOperation::CreateHomeLayout
        | WriteOperation::HideHomeSuggestion
        | WriteOperation::RestoreHomeLayout
        | WriteOperation::ChangeSpaceLayout
        | WriteOperation::ChangeSpaceTemplate
        | WriteOperation::RestoreSpaceLayout
        | WriteOperation::HideSetupCard
        | WriteOperation::DismissSetupCard => None,
        WriteOperation::MarkUnusedAgentSignIn => None,
        WriteOperation::OkAgent => Some(AGENT_OK_GIVEN),
        WriteOperation::WithdrawPersonRequest | WriteOperation::WithdrawRequest => {
            Some(REQUEST_WITHDRAWN)
        }
        WriteOperation::PassPersonRequest => Some(REQUEST_PASSED_ON),
        WriteOperation::ProposePersonalContext => None,
        WriteOperation::RefuseAgentFile => Some(FILE_STORE_ENDED),
        WriteOperation::RegisterAgentFile => None,
        WriteOperation::RejectPersonRequest => Some(REQUEST_RESOLVED),
        WriteOperation::DismissKnowledge => Some(KNOWLEDGE_DISMISSED),
        WriteOperation::NotMeKnowledge => Some(KNOWLEDGE_TAKEN_BACK),
        WriteOperation::NotMeRequest => Some(REQUEST_DECISION_VOIDED),
        WriteOperation::RemoveAgent => Some(AGENT_REMOVED),
        WriteOperation::RemoveMember => Some(MEMBER_REMOVED),
        WriteOperation::RemovePerson => Some(PERSON_REMOVED),
        WriteOperation::ReturnTask => Some(TASK_RETURNED),
        WriteOperation::ReviewTask => Some(TASK_REVIEW_ASKED),
        WriteOperation::RevisePersonRequest => Some(REQUEST_REVISED),
        WriteOperation::RollBackKnowledgeEntry => Some(KNOWLEDGE_RESTORED),
        WriteOperation::ArchiveSpace => Some(SPACE_ARCHIVED),
        WriteOperation::DeleteSpace => Some(SPACE_DELETED),
        WriteOperation::ChangeSpaceHold => Some(SPACE_HOLD_CHANGED),
        WriteOperation::RestoreSpace => Some(SPACE_RESTORED),
        WriteOperation::RotateJoinCode => Some(SPACE_JOIN_CODE_ROTATED),
        WriteOperation::RuleKnowledge => Some(KNOWLEDGE_RULE_CHANGED),
        WriteOperation::AddExportContents => None,
        WriteOperation::CreateExport => Some(EXPORT_CREATED),
        WriteOperation::DeleteReadyExports => None,
        WriteOperation::RevokeExports => None,
        WriteOperation::SetPersonalContext => None,
        WriteOperation::StartTask => Some(TASK_STARTED),
        WriteOperation::SubmitPersonRequest => Some(REQUEST_CREATED),
        WriteOperation::VerifyTask => Some(TASK_ITEM_VERIFIED),
    }
}

/// Appends each recorded operation's event in the write's transaction, keeping each moment's facts first.
pub(crate) async fn append_write_events(
    state: &LibraryState,
    transaction: &DatabaseTransaction,
    records: &[OperationWriteRecord],
) -> Result<()> {
    let mut events = Vec::with_capacity(records.len());
    let mut transition_facts = Vec::new();
    for record in records {
        let (operation, default_kind) = wire(record.operation);
        for transition in &record.work_transitions {
            let Some(mut event) = write_event(record, operation, transition.kind)? else {
                continue;
            };
            event.refs = transition.refs.clone();
            event.states = Some(transition.states.clone());
            event.metadata.extend(transition.metadata.clone());
            event
                .metadata
                .insert("cause".into(), Value::String(transition.cause.clone()));
            if transition.kind == TASK_CANCELED {
                event.recipients = cancellation_recipients(&event, &transition.recipients);
            }
            request_moment(transition.kind, &mut event)?;
            transition_facts.push((event.clone(), transition.fact_names.clone()));
            events.push(event);
        }
        let Some(kind) = record.event_kind.or(default_kind) else {
            continue;
        };
        let Some(mut event) = write_event(record, operation, kind)? else {
            continue;
        };
        event.metadata.extend(record.metadata.clone());
        complete(transaction, record, kind, &mut event).await?;
        if event.tenant_id.is_some() {
            keep_names(transaction, &event, &record.fact_names).await?;
        }
        events.push(event.clone());
        if let Some(kind) = membership_transition(record) {
            event.id = Uuid::now_v7();
            event.kind = kind.name.into();
            event.schema_version = kind.version;
            event.recipients.clear();
            event.metadata = serde_json::from_value(serde_json::json!({
                "before":{"state":"pending"}, "after":{"state":record.metadata["member_state"]}
            }))?;
            keep_names(transaction, &event, &record.fact_names).await?;
            events.push(event);
        }
    }
    keep_transition_names(transaction, &transition_facts).await?;
    state.events().append(transaction, &events).await?;
    Ok(())
}

#[expect(
    clippy::too_many_lines,
    reason = "exhaustive write-operation registry keeps every operation explicit"
)]
fn membership_transition(record: &OperationWriteRecord) -> Option<EventKind> {
    if record.metadata.get("membership_changed") != Some(&Value::Bool(true)) {
        return None;
    }
    match record.operation {
        WriteOperation::OkAgent => Some(MEMBER_CHANGED),
        WriteOperation::DeclineAgent => Some(MEMBER_REMOVED),
        WriteOperation::AcceptTask
        | WriteOperation::AddCheckpoint
        | WriteOperation::AddPin
        | WriteOperation::ChangeGoal
        | WriteOperation::ChangeGoalGates
        | WriteOperation::ChangeGoalHealth
        | WriteOperation::DropGoal
        | WriteOperation::ConfirmGoal
        | WriteOperation::NotYetGoal
        | WriteOperation::AddFinding
        | WriteOperation::AddRound
        | WriteOperation::JoinGoal
        | WriteOperation::PursueGoal
        | WriteOperation::ReleaseGoal
        | WriteOperation::ReopenGoal
        | WriteOperation::SetGoal
        | WriteOperation::MovePin
        | WriteOperation::RemovePin
        | WriteOperation::ChangeSpaceLayout
        | WriteOperation::ChangeSpaceTemplate
        | WriteOperation::RestoreSpaceLayout
        | WriteOperation::HideSetupCard
        | WriteOperation::DismissSetupCard
        | WriteOperation::AddComment
        | WriteOperation::AddMember
        | WriteOperation::AddPerson
        | WriteOperation::AddRenditions
        | WriteOperation::AddRequestReminders
        | WriteOperation::AnswerRequest
        | WriteOperation::ApprovePersonRequest
        | WriteOperation::ApprovePersonalContextProposal
        | WriteOperation::ApproveRequest
        | WriteOperation::AskApproval
        | WriteOperation::AskQuestion
        | WriteOperation::BindAgentSession
        | WriteOperation::CancelTask
        | WriteOperation::ChangeAccountStop
        | WriteOperation::ChangeKnowledgeEntry
        | WriteOperation::ChangeLapsedClaims
        | WriteOperation::ChangeMember
        | WriteOperation::ChangeNotificationSettings
        | WriteOperation::ChangePerson
        | WriteOperation::ChangePersonGrants
        | WriteOperation::ChangePassword
        | WriteOperation::ChangeProfile
        | WriteOperation::ChangeQuietFlags
        | WriteOperation::ChangeSpace
        | WriteOperation::ChangeSpaceRoleCap
        | WriteOperation::ChangeTask
        | WriteOperation::ChangeTenant
        | WriteOperation::ClaimTask
        | WriteOperation::CompleteAgentFile
        | WriteOperation::CreateAccount
        | WriteOperation::AddRun
        | WriteOperation::CreateAgentSignIn
        | WriteOperation::CreateCliSignIn
        | WriteOperation::DeleteCliSignIn
        | WriteOperation::CreateKnowledgeEntry
        | WriteOperation::CreateSession
        | WriteOperation::CreateSetupLink
        | WriteOperation::CreateConfirmLink
        | WriteOperation::CreateSpace
        | WriteOperation::CreateStepUp
        | WriteOperation::CreateTask
        | WriteOperation::CreateTenant
        | WriteOperation::DeclinePersonalContextProposal
        | WriteOperation::DeclineRequest
        | WriteOperation::DeclineTask
        | WriteOperation::DeleteAccount
        | WriteOperation::DeleteAgentFile
        | WriteOperation::DeleteComment
        | WriteOperation::DeleteExpiredAuthorizationCodes
        | WriteOperation::DeleteExpiredConsentHandOffs
        | WriteOperation::DeleteExpiredDeviceSignInRequests
        | WriteOperation::DeleteExpiredSignIns
        | WriteOperation::DeleteKnowledgeEntry
        | WriteOperation::DeletePersonalContext
        | WriteOperation::DeleteReplacedRefreshTokens
        | WriteOperation::AddAccountEvent
        | WriteOperation::ChangeSession
        | WriteOperation::DeleteSession
        | WriteOperation::DeleteSpace
        | WriteOperation::DeleteTask
        | WriteOperation::DeleteTenant
        | WriteOperation::DeleteUnusedClients
        | WriteOperation::DisconnectAgent
        | WriteOperation::DisconnectSignIn
        | WriteOperation::EditComment
        | WriteOperation::RemoveComment
        | WriteOperation::EndAbandonedStores
        | WriteOperation::AddExportContents
        | WriteOperation::CreateExport
        | WriteOperation::DeleteReadyExports
        | WriteOperation::RevokeExports
        | WriteOperation::FinishTask
        | WriteOperation::JoinSpace
        | WriteOperation::JoinSpaceAsOwner
        | WriteOperation::LinkFile
        | WriteOperation::MarkInboxRead
        | WriteOperation::MarkSeen
        | WriteOperation::AddHomeOpen
        | WriteOperation::ChangeHomeLayout
        | WriteOperation::ChangeHomePins
        | WriteOperation::ChangeHomeTemplate
        | WriteOperation::CreateHomeLayout
        | WriteOperation::HideHomeSuggestion
        | WriteOperation::RestoreHomeLayout
        | WriteOperation::MarkUnusedAgentSignIn
        | WriteOperation::PassPersonRequest
        | WriteOperation::ProposePersonalContext
        | WriteOperation::RecordRequestPickup
        | WriteOperation::MarkRequestOpened
        | WriteOperation::RecordSpaceContextDelivery
        | WriteOperation::RecordStepUpOpener
        | WriteOperation::RefuseAgentFile
        | WriteOperation::RegisterAgentFile
        | WriteOperation::RejectPersonRequest
        | WriteOperation::DismissKnowledge
        | WriteOperation::NotMeKnowledge
        | WriteOperation::NotMeRequest
        | WriteOperation::RemoveAgent
        | WriteOperation::RemoveMember
        | WriteOperation::RemovePerson
        | WriteOperation::ReturnTask
        | WriteOperation::ReviewTask
        | WriteOperation::RevisePersonRequest
        | WriteOperation::RollBackKnowledgeEntry
        | WriteOperation::ArchiveSpace
        | WriteOperation::ChangeSpaceHold
        | WriteOperation::RestoreSpace
        | WriteOperation::RotateJoinCode
        | WriteOperation::RuleKnowledge
        | WriteOperation::SetPersonalContext
        | WriteOperation::StartTask
        | WriteOperation::SubmitPersonRequest
        | WriteOperation::VerifyTask
        | WriteOperation::WithdrawPersonRequest
        | WriteOperation::WithdrawRequest => None,
    }
}

fn write_event(
    record: &OperationWriteRecord,
    operation: &'static str,
    kind: EventKind,
) -> Result<Option<Event>> {
    let (tenant_id, account_id) = match &record.scope {
        WriteScope::Account(id) => (None, Some(require_stored_id(id)?)),
        WriteScope::Server => return Ok(None),
        WriteScope::Tenant(id) => (Some(require_stored_id(id)?), None),
    };
    let actor = record.caller.as_ref().map(actor).transpose()?;
    Ok(Some(
        Event::builder()
            .id(Uuid::now_v7())
            .kind(kind.name)
            .schema_version(kind.version)
            .operation(operation)
            .occurred_at(record.occurred_at.unwrap_or_else(Utc::now))
            .tenant_id(tenant_id)
            .account_id(account_id)
            .actor(actor)
            .deleted_space(record.deleted_space.clone())
            .refs(record.refs.first().cloned().unwrap_or_default())
            .build(),
    ))
}

fn actor(caller: &Caller) -> Result<Actor> {
    let (kind, default_channel) = if caller.is_agent() {
        (ActorKind::Agent, ActorChannel::Mcp)
    } else {
        (ActorKind::Person, ActorChannel::WebApi)
    };
    let channel = caller.channel.unwrap_or(default_channel);
    Ok(Actor::builder()
        .kind(kind)
        .person_id(require_stored_id(caller.person_id())?)
        .channel(channel)
        .agent_id(caller.agent_id())
        .sign_in_id(
            caller
                .agent_sign_in_id
                .as_deref()
                .map(require_stored_id)
                .transpose()?,
        )
        .build())
}

async fn complete(
    transaction: &DatabaseTransaction,
    record: &OperationWriteRecord,
    kind: EventKind,
    event: &mut Event,
) -> Result<()> {
    complete_task_event(transaction, record.operation, event).await?;
    request_moment(kind, event)?;
    match kind {
        COMMENT_ADDED
        | COMMENT_EDITED
        | EXPORT_READY
        | KNOWLEDGE_APPROVED
        | KNOWLEDGE_DECLINED
        | KNOWLEDGE_OUT_OF_DATE => take_recipients(event),
        FILE_VERSION_DELETED => mark_owner_authorized(transaction, record, event).await,
        SPACE_ARCHIVED => space_archive_moment(transaction, event).await,
        AGENT_DECLINED | AGENT_OK_GIVEN | AGENT_REMOVED => {
            agent_removal_moment(transaction, record.operation, kind, event).await
        }
        MEMBER_ADDED | MEMBER_REMOVED => {
            member_moment(event, record.operation);
            Ok(())
        }
        MEMBER_JOINED | MEMBER_CHANGED
            if event.metadata.get("reach") == Some(&Value::Bool(true)) =>
        {
            reach_join_moment(transaction, event).await
        }
        MEMBER_CHANGED => role_moment(transaction, event, record.operation).await,
        REQUEST_PASSED_ON => {
            if let Some(person) = event
                .metadata
                .get("after")
                .and_then(|after| after.get("waits_on"))
                .and_then(Value::as_str)
            {
                event.recipients = vec![Uuid::parse_str(person)?];
            }
            Ok(())
        }
        // A role change passes on goals nobody chose to hand over, so their new owner hears.
        GOAL_OWNER_CHANGED
            if event.metadata.get("cause").and_then(Value::as_str) == Some("role_changed") =>
        {
            take_owner(event)
        }
        PERSON_ADDED => {
            person_moment(transaction, event).await?;
            Ok(())
        }
        PERSON_REMOVED => {
            let left = person_moment(transaction, event).await?;
            event.metadata.insert(LEFT.to_owned(), Value::Bool(left));
            Ok(())
        }
        TENANT_DELETED => tenant_moment(transaction, event).await,
        _ => Ok(()),
    }
}

async fn agent_removal_moment(
    transaction: &DatabaseTransaction,
    operation: WriteOperation,
    kind: EventKind,
    event: &mut Event,
) -> Result<()> {
    let declined = kind == AGENT_DECLINED;
    let ok_admitted = kind == AGENT_OK_GIVEN
        && event.metadata.get("member_state").and_then(Value::as_str) == Some("active");
    let direct = operation == WriteOperation::RemoveAgent
        && event.metadata.get("cause").and_then(Value::as_str) == Some("agent_removed");
    if (declined || ok_admitted || direct)
        && let (Some(space), Some(agent)) = (event.refs.space_id, agent_subject(event))
        && let Some(member) = MemberRepository::builder()
            .connection(transaction)
            .build()
            .by_agent(space, agent)
            .await?
        && event.actor.as_ref().map(|actor| actor.person_id) != Some(member.account_id)
    {
        event.recipients = vec![member.account_id];
    }
    Ok(())
}

async fn reach_join_moment(transaction: &DatabaseTransaction, event: &mut Event) -> Result<()> {
    let space_id = event
        .refs
        .space_id
        .context("a reach join names its space")?;
    let tenant_id = event.tenant_id.context("a reach join names its tenant")?;
    let actor = event.actor.as_ref().map(|actor| actor.person_id);
    event.recipients = MemberRepository::builder()
        .connection(transaction)
        .build()
        .active_in_space(&tenant_id.to_string(), &space_id.to_string())
        .await?
        .into_iter()
        .filter(|member| matches!(member.role.as_str(), "owner" | "admin"))
        .filter(|member| Some(member.account_id) != actor)
        .map(|member| member.account_id)
        .collect();
    Ok(())
}

async fn space_archive_moment(transaction: &DatabaseTransaction, event: &mut Event) -> Result<()> {
    if let (Some(tenant), Some(space)) = (event.tenant_id, event.refs.space_id) {
        event.recipients = MemberRepository::builder()
            .connection(transaction)
            .build()
            .active_in_space(&tenant.to_string(), &space.to_string())
            .await?
            .into_iter()
            .filter(|row| row.agent_id.is_none())
            .map(|row| row.account_id)
            .collect();
        event.recipients.sort_unstable();
        event.recipients.dedup();
    }
    Ok(())
}

// Carries the task's Base32 public ID on the event so it survives physical task deletion.
async fn complete_task_event(
    transaction: &DatabaseTransaction,
    operation: WriteOperation,
    event: &mut Event,
) -> Result<()> {
    let Some(record) = event
        .refs
        .record
        .as_ref()
        .filter(|record| record.kind == "task")
    else {
        return Ok(());
    };
    if let Some((random_id, agent, planner, person)) = space_task::Entity::find_by_id(record.id)
        .select_only()
        .column(space_task::Column::RandomId)
        .column(space_task::Column::AgentId)
        .column(space_task::Column::PlannerAgentId)
        .column(space_task::Column::PersonId)
        .into_tuple::<(Uuid, Option<Uuid>, Option<Uuid>, Uuid)>()
        .one(transaction)
        .await?
    {
        event.metadata.insert(
            TARGET_PUBLIC_ID.to_owned(),
            Value::String(encode_task_id(random_id)),
        );
        if event.kind == TASK_CANCELED.name {
            event
                .metadata
                .insert("agent".into(), serde_json::json!(agent.or(planner)));
            if operation == WriteOperation::CancelTask
                && event.actor.as_ref().is_some_and(|actor| {
                    actor.kind == ActorKind::Person && actor.person_id != person
                })
            {
                event.recipients = vec![person];
            }
        }
    }
    Ok(())
}

// The audit log keeps a deleted version's entry only when Core authorized the actor as the space's Owner.
async fn mark_owner_authorized(
    transaction: &DatabaseTransaction,
    record: &OperationWriteRecord,
    event: &mut Event,
) -> Result<()> {
    let mut authorized = false;
    if let (Some(caller), Some(space_id)) = (&record.caller, event.refs.space_id) {
        let role = role_in_space(transaction, caller, &space_id.to_string()).await?;
        authorized = role == Some(SpaceRole::Owner);
    }
    event
        .metadata
        .insert(OWNER_AUTHORIZED.to_owned(), Value::Bool(authorized));
    Ok(())
}

// A changed member's row still exists, so its role is read after the change.
async fn role_moment(
    transaction: &DatabaseTransaction,
    event: &mut Event,
    operation: WriteOperation,
) -> Result<()> {
    let (Some(space_id), Some(record)) = (event.refs.space_id, &event.refs.record) else {
        return Ok(());
    };
    if record.kind != PERSON {
        return Ok(());
    }
    // Read only to pick the recipient, and no part of the event.
    let already_viewer = event.metadata.remove(ALREADY_VIEWER).is_some();
    match read_role(transaction, &record.id.to_string(), &space_id.to_string()).await? {
        Some(SpaceRole::Owner) => member_moment(event, operation),
        Some(SpaceRole::Viewer) if !already_viewer => {
            event.metadata.insert(ROLE.into(), Value::from("viewer"));
            member_moment(event, operation);
        }
        _ => {}
    }
    Ok(())
}

/// Makes a person member the moment's recipient; an agent member has none.
fn member_moment(event: &mut Event, operation: WriteOperation) {
    // An organization departure already has its own recipient moment.
    if operation == WriteOperation::RemovePerson {
        return;
    }
    event.recipients = event
        .refs
        .record
        .iter()
        .filter(|record| record.kind == PERSON)
        .map(|record| record.id)
        .collect();
}

/// Makes the person the moment's recipient. Answers whether the person left.
async fn person_moment(transaction: &DatabaseTransaction, event: &mut Event) -> Result<bool> {
    let person_id = event
        .refs
        .record
        .as_ref()
        .map(|record| record.id)
        .context("a person event names its person")?;
    let person = space_person::Entity::find_by_id(person_id)
        .one(transaction)
        .await?
        .context("an added or removed person's row exists")?;
    event.recipients = vec![person_id];
    Ok(person.left)
}

async fn tenant_moment(transaction: &DatabaseTransaction, event: &mut Event) -> Result<()> {
    let tenant_id = event.tenant_id.context("a tenant event names its tenant")?;
    event.recipients = space_person::Entity::find()
        .select_only()
        .column(space_person::Column::Id)
        .filter(space_person::Column::TenantId.eq(tenant_id))
        .filter(space_person::Column::RemovedAt.is_null())
        .into_tuple()
        .all(transaction)
        .await?;
    Ok(())
}

/// Keeps the tenant's, space's, actor's, and non-erased target names so the moment still renders.
async fn keep_names(
    transaction: &DatabaseTransaction,
    event: &Event,
    fact_names: &BTreeMap<Uuid, FactName>,
) -> Result<()> {
    let mut names = BTreeMap::new();
    keep_scope_names(transaction, event, &mut names).await?;
    if let Some(outermost) = &event.refs.outermost {
        keep_reference_name(
            transaction,
            outermost,
            reference_scopes(event, outermost, None),
            &mut names,
        )
        .await?;
    }
    // A proposal notice names its entry only as Core does at the read, so no title is kept for one.
    let notice = [KNOWLEDGE_APPROVED.name, KNOWLEDGE_OUT_OF_DATE.name];
    if let Some(record) = &event.refs.record
        && !notice.contains(&event.kind.as_str())
    {
        keep_reference_name(
            transaction,
            record,
            reference_scopes(event, record, event.refs.outermost.as_ref()),
            &mut names,
        )
        .await?;
    }
    for (id, name) in fact_names {
        let kept = names.entry(*id).or_insert_with(|| name.clone());
        kept.scopes.extend(name.scopes.iter().copied());
        kept.scopes
            .sort_unstable_by_key(|scope| (scope.kind.as_str(), scope.id));
        kept.scopes.dedup();
    }
    keep_moment_facts(transaction, event, &names).await?;
    Ok(())
}

async fn keep_scope_names(
    transaction: &DatabaseTransaction,
    event: &Event,
    names: &mut BTreeMap<Uuid, FactName>,
) -> Result<()> {
    if let Some(tenant_id) = event.tenant_id
        && let Some(name) = space_tenant::Entity::find_by_id(tenant_id)
            .select_only()
            .column(space_tenant::Column::Name)
            .into_tuple::<String>()
            .one(transaction)
            .await?
    {
        names.insert(
            tenant_id,
            FactName {
                name,
                scopes: Vec::new(),
            },
        );
    }
    if let Some(space_id) = event.refs.space_id
        && let Some(name) = space::Entity::find_by_id(space_id)
            .select_only()
            .column(space::Column::Name)
            .into_tuple::<String>()
            .one(transaction)
            .await?
    {
        names.insert(
            space_id,
            FactName {
                name,
                scopes: vec![Scope {
                    kind: ScopeKind::Space,
                    id: space_id,
                }],
            },
        );
    }
    keep_actor_names(transaction, event, names).await
}

async fn keep_actor_names(
    transaction: &DatabaseTransaction,
    event: &Event,
    names: &mut BTreeMap<Uuid, FactName>,
) -> Result<()> {
    if let Some(actor) = &event.actor
        && let Some(name) = space_person::Entity::find_by_id(actor.person_id)
            .select_only()
            .column(space_person::Column::Name)
            .into_tuple::<String>()
            .one(transaction)
            .await?
    {
        names.insert(
            actor.person_id,
            FactName {
                name,
                scopes: vec![Scope {
                    kind: ScopeKind::Record,
                    id: actor.person_id,
                }],
            },
        );
    }
    if let (Some(space), Some(agent)) = (event.refs.space_id, agent_subject(event))
        && let Some(member) = MemberRepository::builder()
            .connection(transaction)
            .build()
            .by_agent(space, agent)
            .await?
        && let Some(name) = member.agent_name
    {
        names.insert(
            agent,
            FactName {
                name,
                scopes: vec![
                    Scope {
                        kind: ScopeKind::Space,
                        id: space,
                    },
                    Scope {
                        kind: ScopeKind::Record,
                        id: agent,
                    },
                ],
            },
        );
    }
    Ok(())
}

fn reference_scopes(
    event: &Event,
    reference: &super::RecordRef,
    outermost: Option<&super::RecordRef>,
) -> Vec<Scope> {
    match reference.kind.as_str() {
        "tenant" => Vec::new(),
        "person" => vec![Scope {
            kind: ScopeKind::Record,
            id: reference.id,
        }],
        "space" => vec![Scope {
            kind: ScopeKind::Space,
            id: reference.id,
        }],
        _ => event
            .refs
            .space_id
            .map(|id| Scope {
                kind: ScopeKind::Space,
                id,
            })
            .into_iter()
            .chain(outermost.map(|r| Scope {
                kind: target_scope_kind(&r.kind),
                id: r.id,
            }))
            .chain([Scope {
                kind: target_scope_kind(&reference.kind),
                id: reference.id,
            }])
            .collect(),
    }
}

async fn keep_reference_name(
    transaction: &DatabaseTransaction,
    reference: &super::RecordRef,
    scopes: Vec<Scope>,
    names: &mut BTreeMap<Uuid, FactName>,
) -> Result<()> {
    let resolved = match reference.kind.as_str() {
        "task" => {
            find_column::<space_task::Entity>(transaction, reference.id, space_task::Column::Title)
                .await?
        }
        "file" => file_name(transaction, reference.id).await?,
        "knowledge" => knowledge_name(transaction, reference.id).await?,
        "person" => {
            find_column::<space_person::Entity>(
                transaction,
                reference.id,
                space_person::Column::Name,
            )
            .await?
        }
        "space" => {
            find_column::<space::Entity>(transaction, reference.id, space::Column::Name).await?
        }
        "tenant" => {
            find_column::<space_tenant::Entity>(
                transaction,
                reference.id,
                space_tenant::Column::Name,
            )
            .await?
        }
        _ => None,
    };
    if let Some(name) = resolved {
        names.insert(reference.id, FactName { name, scopes });
    }
    Ok(())
}

async fn find_column<E: EntityTrait>(
    transaction: &DatabaseTransaction,
    id: Uuid,
    column: E::Column,
) -> Result<Option<String>>
where
    <E::PrimaryKey as PrimaryKeyTrait>::ValueType: From<Uuid>,
{
    Ok(E::find_by_id(id)
        .select_only()
        .column(column)
        .into_tuple::<String>()
        .one(transaction)
        .await?)
}

async fn file_name(transaction: &DatabaseTransaction, id: Uuid) -> Result<Option<String>> {
    let row = space_agent_file::Entity::find_by_id(id)
        .select_only()
        .columns([
            space_agent_file::Column::FileName,
            space_agent_file::Column::LinkTitle,
            space_agent_file::Column::LinkAddress,
        ])
        .into_tuple::<(Option<String>, Option<String>, Option<String>)>()
        .one(transaction)
        .await?;
    Ok(row.and_then(|(file_name, link_title, link_address)| {
        file_name.or(link_title).or(link_address)
    }))
}

async fn knowledge_name(transaction: &DatabaseTransaction, id: Uuid) -> Result<Option<String>> {
    let row = space_knowledge::Entity::find_by_id(id)
        .select_only()
        .columns([
            space_knowledge::Column::Path,
            space_knowledge::Column::DisplayName,
        ])
        .into_tuple::<(String, Option<String>)>()
        .one(transaction)
        .await?;
    Ok(row.map(|(path, display_name)| display_name_or_derived(&path, display_name.as_deref())))
}

fn agent_subject(event: &Event) -> Option<Uuid> {
    event
        .actor
        .as_ref()
        .and_then(|actor| actor.agent_id)
        .or_else(|| {
            event
                .refs
                .record
                .as_ref()
                .filter(|record| record.kind == "agent")
                .map(|record| record.id)
        })
        .or_else(|| {
            event
                .metadata
                .get("agent")
                .and_then(Value::as_str)
                .and_then(|id| id.parse().ok())
        })
}

fn take_owner(event: &mut Event) -> Result<()> {
    if let Some(owner) = event.metadata.get("to") {
        event.recipients = vec![serde_json::from_value(owner.clone())?];
    }
    Ok(())
}

fn take_recipients(event: &mut Event) -> Result<()> {
    if let Some(value) = event.metadata.remove("recipients") {
        event
            .recipients
            .extend(serde_json::from_value::<Vec<Uuid>>(value)?);
    }
    Ok(())
}

fn request_moment(kind: EventKind, event: &mut Event) -> Result<()> {
    if !matches!(
        kind,
        REQUEST_CREATED
            | REQUEST_DECISION_VOIDED
            | REQUEST_REMINDER_DUE
            | REQUEST_RESOLVED
            | REQUEST_WITHDRAWN
            | REQUEST_STALE
            | TASK_ACCEPTED
            | TASK_CANCELED
            | TASK_CLAIMED
            | TASK_DECLINED
            | TASK_FINISHED
            | TASK_ITEM_VERIFIED
            | TASK_RETURNED
            | TASK_UNCLAIMED
            | TASK_CHANGED
    ) {
        return Ok(());
    }
    take_recipients(event)?;
    let recipient = match kind {
        REQUEST_CREATED | REQUEST_REMINDER_DUE => event.metadata.get(REQUEST_WAITS_ON_AFTER),
        REQUEST_RESOLVED
            if event
                .metadata
                .get(REQUEST_ASKER_AGENT)
                .is_some_and(Value::is_null) =>
        {
            event.metadata.get(REQUEST_ASKER)
        }
        _ => None,
    };
    if let Some(person) = recipient.and_then(Value::as_str) {
        let person = Uuid::parse_str(person)?;
        if !event.recipients.contains(&person) {
            event.recipients.push(person);
        }
    }
    if let (Some(before), Some(after)) = (
        event.metadata.remove("before"),
        event.metadata.remove("after"),
    ) {
        event.states = Some(crate::States {
            before: before
                .as_str()
                .filter(|value| !value.is_empty())
                .map(str::to_owned),
            after: after.as_str().map(str::to_owned),
        });
    }
    Ok(())
}

async fn keep_transition_names(
    transaction: &DatabaseTransaction,
    facts: &[(Event, BTreeMap<Uuid, FactName>)],
) -> Result<()> {
    if facts.is_empty() {
        return Ok(());
    }
    let names = transition_scope_names(transaction, facts).await?;
    let agents = transition_agent_names(transaction, facts).await?;
    let mut kept = Vec::new();
    for (event, carried) in facts {
        let mut selected = carried.clone();
        for id in [
            event.tenant_id,
            event.refs.space_id,
            event.actor.as_ref().map(|actor| actor.person_id),
        ]
        .into_iter()
        .flatten()
        {
            if let Some(name) = names.get(&id) {
                selected.insert(id, name.clone());
            }
        }
        if let (Some(space), Some(agent)) = (event.refs.space_id, agent_subject(event))
            && let Some(name) = agents.get(&(space, agent))
        {
            selected.insert(
                agent,
                FactName {
                    name: name.clone(),
                    scopes: vec![
                        Scope {
                            kind: ScopeKind::Space,
                            id: space,
                        },
                        Scope {
                            kind: ScopeKind::Record,
                            id: agent,
                        },
                    ],
                },
            );
        }
        kept.push((event, selected));
    }
    keep_moment_facts_batch(
        transaction,
        &kept
            .iter()
            .map(|(event, names)| (*event, names))
            .collect::<Vec<_>>(),
    )
    .await?;
    Ok(())
}

async fn transition_scope_names(
    transaction: &DatabaseTransaction,
    facts: &[(Event, BTreeMap<Uuid, FactName>)],
) -> Result<BTreeMap<Uuid, FactName>> {
    let tenants = facts
        .iter()
        .filter_map(|(event, _)| event.tenant_id)
        .collect::<BTreeSet<_>>();
    let spaces = facts
        .iter()
        .filter_map(|(event, _)| event.refs.space_id)
        .collect::<BTreeSet<_>>();
    let people = facts
        .iter()
        .filter_map(|(event, _)| event.actor.as_ref().map(|actor| actor.person_id))
        .collect::<BTreeSet<_>>();
    let tenants = find_names::<space_tenant::Entity>(
        transaction,
        tenants,
        [space_tenant::Column::Id, space_tenant::Column::Name],
    )
    .await?;
    let spaces = find_names::<space::Entity>(
        transaction,
        spaces,
        [space::Column::Id, space::Column::Name],
    )
    .await?;
    let people = find_names::<space_person::Entity>(
        transaction,
        people,
        [space_person::Column::Id, space_person::Column::Name],
    )
    .await?;
    let mut names = BTreeMap::new();
    for (kind, rows) in [
        (ScopeKind::Tenant, tenants),
        (ScopeKind::Space, spaces),
        (ScopeKind::Record, people),
    ] {
        for (id, name) in rows {
            let scopes = if kind == ScopeKind::Tenant {
                Vec::new()
            } else {
                vec![Scope { kind, id }]
            };
            names.insert(id, FactName { name, scopes });
        }
    }
    Ok(names)
}

async fn transition_agent_names(
    transaction: &DatabaseTransaction,
    facts: &[(Event, BTreeMap<Uuid, FactName>)],
) -> Result<BTreeMap<(Uuid, Uuid), String>> {
    let spaces = facts
        .iter()
        .filter_map(|(event, _)| event.refs.space_id)
        .collect::<BTreeSet<_>>();
    let agents = facts
        .iter()
        .filter_map(|(event, _)| agent_subject(event))
        .collect::<BTreeSet<_>>();
    Ok(member::Entity::find()
        .select_only()
        .columns([
            member::Column::SpaceId,
            member::Column::AgentId,
            member::Column::AgentName,
        ])
        .filter(member::Column::SpaceId.is_in(spaces))
        .filter(member::Column::AgentId.is_in(agents))
        .into_tuple::<(Uuid, Uuid, Option<String>)>()
        .all(transaction)
        .await?
        .into_iter()
        .filter_map(|(space, agent, name)| Some(((space, agent), name?)))
        .collect())
}

async fn find_names<E: EntityTrait>(
    transaction: &DatabaseTransaction,
    ids: BTreeSet<Uuid>,
    [id, name]: [E::Column; 2],
) -> Result<Vec<(Uuid, String)>> {
    Ok(E::find()
        .filter(id.is_in(ids))
        .select_only()
        .columns([id, name])
        .into_tuple()
        .all(transaction)
        .await?)
}

fn cancellation_recipients(event: &Event, recipients: &[Uuid]) -> Vec<Uuid> {
    let Some(actor) = event
        .actor
        .as_ref()
        .filter(|actor| actor.kind == ActorKind::Person)
    else {
        return Vec::new();
    };
    recipients
        .iter()
        .copied()
        .filter(|person| *person != actor.person_id)
        .collect()
}
