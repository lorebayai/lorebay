use std::collections::{BTreeMap, BTreeSet};

use anyhow::{Context, Result};
use chrono::Utc;
use lorebay_storage::{Scope, ScopeKind};
use sea_orm::sea_query::{Expr, ExprTrait};
use sea_orm::{
    ColumnTrait, DatabaseTransaction, DbErr, EntityTrait, QueryFilter, QuerySelect, TryGetableMany,
};
use serde_json::{Map, Value};
use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::facts::READ_CHUNK;
use super::{
    Actor, ActorChannel, ActorKind, Event, EventLog, FactName, OWNER_AUTHORIZED, REQUEST_ASKER,
    REQUEST_ASKER_AGENT, REQUEST_WAITS_ON_AFTER, TARGET_PUBLIC_ID, keep_moment_facts_batch,
    target_scope_kind,
};
use crate::domain::display_name_or_derived;
use crate::domain::id::encode_task_id;
use crate::domain::require_live_tenant;
use crate::domain::stored::{require_stored_id, stored_id};
use crate::entity::{
    member, space, space_agent_file, space_goal, space_knowledge, space_person, space_task,
    space_tenant,
};
use crate::repository::{MemberRepository, SpaceRepository, published_attachment_condition};
use crate::{
    Caller, OperationWriteRecord, SpaceAccessError, SpaceRole, TASK_ACCEPTED, TASK_DECLINED,
    TASK_FINISHED, TASK_FLAGS_CHANGED, TASK_ITEM_VERIFIED, TASK_RETURNED, TASK_REVIEW_ASKED,
    WriteOperation, WriteScope, read_role,
};

// Rows read once for all of a write's events. Members and roles are keyed by space, then by the
// agent or person.
type Members = BTreeMap<(Uuid, Uuid), (Uuid, Option<String>)>;
#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct Names {
    records: BTreeMap<&'static str, BTreeMap<Uuid, String>>,
    files: BTreeMap<(Uuid, Uuid), String>,
}
type Roles = BTreeMap<(Uuid, Uuid), SpaceRole>;
type Tasks = BTreeMap<Uuid, TaskRow>;
// ID, random ID, agent, planner, person and title.
type TaskRow = (Uuid, Uuid, Option<Uuid>, Option<Uuid>, Uuid, String);
// Tenant ID, file ID, file name, link title and link address.
type FileRow = (Uuid, Uuid, Option<String>, Option<String>, Option<String>);

/// Where a drafted event's moment gets its names.
enum Source<'a> {
    // A join decision's membership event: its record's names, and nothing to complete.
    Membership(&'a OperationWriteRecord),
    // A record's own event, which current rows complete.
    Record(&'a OperationWriteRecord, EventKind),
    // A work transition's event, with the names it carries.
    Transition(&'a BTreeMap<Uuid, FactName>),
}

/// Records a member withdrawing an unpicked-up suggestion.
pub const SUGGESTION_WITHDRAWN: EventKind = EventKind {
    name: "suggestion.withdrawn",
    version: 1,
};
/// Records an agent addressing a member's suggestion.
pub const SUGGESTION_ADDRESSED: EventKind = EventKind {
    name: "suggestion.addressed",
    version: 1,
};
/// Records an agent declining a member's suggestion.
pub const SUGGESTION_DECLINED: EventKind = EventKind {
    name: "suggestion.declined",
    version: 1,
};
/// Records the first delivery of a member's suggestion.
pub const SUGGESTION_PICKED_UP: EventKind = EventKind {
    name: "suggestion.picked_up",
    version: 1,
};
/// Records an agent reading back a member's goal suggestion.
pub const SUGGESTION_READ_BACK: EventKind = EventKind {
    name: "suggestion.read_back",
    version: 1,
};
/// Records a member sending a suggestion to a task's or goal's agent.
pub const SUGGESTION_SENT: EventKind = EventKind {
    name: "suggestion.sent",
    version: 1,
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
/// An agent reported its cumulative spend on a goal.
pub const SPEND_REPORT_ADDED: EventKind = EventKind {
    name: "spend_report.added",
    version: 1,
};
/// Records round.added.
pub const ROUND_ADDED: EventKind = EventKind {
    name: "round.added",
    version: 1,
};
/// Records plan.revised.
pub const PLAN_REVISED: EventKind = EventKind {
    name: "plan.revised",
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
/// An agent bound its pursuing goal to a goal mode.
pub const GOAL_GOAL_MODE_BOUND: EventKind = EventKind {
    name: "goal.goal_mode_bound",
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
/// An agent proposed a change to a goal.
pub const GOAL_CHANGE_PROPOSED: EventKind = EventKind {
    name: "goal_change.proposed",
    version: 1,
};
/// The owner declined or dismissed a proposed change.
pub const GOAL_CHANGE_DECLINED: EventKind = EventKind {
    name: "goal_change.declined",
    version: 1,
};
/// An agent proposed a new goal for its owner.
pub const GOAL_PROPOSED: EventKind = EventKind {
    name: "goal.proposed",
    version: 1,
};
/// The owner activated a proposed goal.
pub const GOAL_APPROVED: EventKind = EventKind {
    name: "goal.approved",
    version: 1,
};
/// The owner declined a proposed goal.
pub const GOAL_DECLINED: EventKind = EventKind {
    name: "goal.declined",
    version: 1,
};
/// A declined ownership offer tells its offerer and the goal's current owner.
pub const GOAL_OFFER_DECLINED: EventKind = EventKind {
    name: "goal.offer_declined",
    version: 1,
};
/// A goal is offered without transferring ownership until acceptance.
pub const GOAL_OFFERED: EventKind = EventKind {
    name: "goal.offered",
    version: 1,
};
/// A goal passed to its next eligible owner.
pub const GOAL_OWNER_CHANGED: EventKind = EventKind {
    name: "goal.owner_changed",
    version: 1,
};
/// A goal became ready for its owner to confirm without an Achievement request.
pub const GOAL_READY_TO_CONFIRM: EventKind = EventKind {
    name: "goal.ready_to_confirm",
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
/// An agent's org join; `metadata.state` (`"pending"` or `"admitted"`) tells a held join apart from a first admission.
pub const AGENT_JOINED: EventKind = EventKind {
    name: "agent.joined",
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
/// A committed file version’s visible text was added to search.
pub const FILE_TEXT_ADDED: EventKind = EventKind {
    name: "file.text_added",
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
/// `RemoveFile`: a person removed a check file version.
pub const FILE_REMOVED: EventKind = EventKind {
    name: "file.removed",
    version: 1,
};
/// `ReportFile`: a person reported that a link record could not be opened.
pub const FILE_REPORTED: EventKind = EventKind {
    name: "file.reported",
    version: 1,
};
/// `WithdrawReport`: a person withdrew their broken-link report.
pub const FILE_REPORT_WITHDRAWN: EventKind = EventKind {
    name: "file.report_withdrawn",
    version: 1,
};
/// A space lead copied a stored version of a Done task's file.
pub const FILE_RESTORED: EventKind = EventKind {
    name: "file.restored",
    version: 1,
};
/// `CompleteAgentFile`: a file committed.
pub const FILE_UPLOADED: EventKind = EventKind {
    name: "file.uploaded",
    version: 1,
};
/// `DeleteFile`, with [`OWNER_AUTHORIZED`] in its metadata.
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
/// `EraseKnowledge`; metadata contains only the erased entry’s short-link token.
pub const KNOWLEDGE_ERASED: EventKind = EventKind {
    name: "knowledge.erased",
    version: 1,
};
/// A person's file attachment added a Knowledge version.
pub const KNOWLEDGE_FILE_ATTACHED: EventKind = EventKind {
    name: "knowledge.file_attached",
    version: 1,
};
/// A direct path move or rename.
pub const KNOWLEDGE_MOVED: EventKind = EventKind {
    name: "knowledge.moved",
    version: 1,
};
/// A new version left an open proposal that no longer applies.
pub const KNOWLEDGE_OUT_OF_DATE: EventKind = EventKind {
    name: "knowledge.out_of_date",
    version: 1,
};
/// An Owner erased the text of one Knowledge version.
pub const KNOWLEDGE_VERSION_ERASED: EventKind = EventKind {
    name: "knowledge.version_erased",
    version: 1,
};
/// The decided proposal keeps its decision and loses its words.
pub const KNOWLEDGE_PROPOSAL_ERASED: EventKind = EventKind {
    name: "knowledge.proposal_erased",
    version: 1,
};
/// An open Knowledge proposal ended when its entry was removed.
pub const KNOWLEDGE_PROPOSAL_ENDED: EventKind = EventKind {
    name: "knowledge.proposal_ended",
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
/// A person left the named space, alone or by leaving the tenant.
pub const MEMBER_LEFT: EventKind = EventKind {
    name: "member.left",
    version: 1,
};
/// A returning member previously had ownership of this active Private space moved on departure.
pub const MEMBER_FORMER_OWNER_RETURNED: EventKind = EventKind {
    name: "member.former_owner_returned",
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
/// A setup link for a person's account, with `metadata.setup_link` the link's ID.
pub const PERSON_SETUP_LINK_GIVEN: EventKind = EventKind {
    name: "person.setup_link_given",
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
/// A person the request waits on handed it off to another eligible decider.
pub const REQUEST_HANDED_OFF: EventKind = EventKind {
    name: "request.handed_off",
    version: 1,
};
/// A space lead reassigned an open request to another eligible decider.
pub const REQUEST_REASSIGNED: EventKind = EventKind {
    name: "request.reassigned",
    version: 1,
};
/// A relayed verdict that resolved no Result request was taken back.
pub const TASK_VERDICT_VOIDED: EventKind = EventKind {
    name: "task.verdict_voided",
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
/// A held answer could not be sent; it reaches its holder alone.
pub const REQUEST_ANSWER_NOT_SENT: EventKind = EventKind {
    name: "request.answer_not_sent",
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
/// Names a still-open request's promised answer time and optional relay.
pub const REQUEST_ACKNOWLEDGED: EventKind = EventKind {
    name: "request.acknowledged",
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
/// A canceled blocker removed from a task's dependencies.
pub const TASK_BLOCKER_REMOVED: EventKind = EventKind {
    name: "task.blocker_removed",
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
/// Records that the server's operator exported a copy of an account.
pub const ACCOUNT_EXPORTED: EventKind = EventKind {
    name: "account.exported",
    version: 1,
};

/// The operator replaced a record field and its stored copies.
pub const RECORD_FIELD_ERASED: EventKind = EventKind {
    name: "record.field_erased",
    version: 1,
};
/// Private operator notice to an affected account.
pub const ACCOUNT_CONTENT_ERASED: EventKind = EventKind {
    name: "account.content_erased",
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
pub const KNOWLEDGE_MARKED_UP_TO_DATE: EventKind = EventKind {
    name: "knowledge.marked_up_to_date",
    version: 1,
};
pub const KNOWLEDGE_REVIEW_DATE_SET: EventKind = EventKind {
    name: "knowledge.review_date_set",
    version: 1,
};
pub const KNOWLEDGE_TAKEN_BACK: EventKind = EventKind {
    name: "knowledge.taken_back",
    version: 1,
};
pub const KNOWLEDGE_VIEWED: EventKind = EventKind {
    name: "knowledge.viewed",
    version: 1,
};

pub const TOKEN_STOPPED: EventKind = EventKind {
    name: "token.stopped",
    version: 1,
};

const CORE_KINDS: &[EventKind] = &[
    RECORD_FIELD_ERASED,
    ACCOUNT_CONTENT_ERASED,
    TOKEN_STOPPED,
    GOAL_TERMS_CHANGED,
    GOAL_DROPPED,
    GOAL_ACHIEVED,
    GOAL_NOT_YET,
    GOAL_REOPENED,
    GOAL_HEALTH_CHANGED,
    GOAL_PURSUIT_STARTED,
    GOAL_PURSUIT_RELEASED,
    GOAL_GOAL_MODE_BOUND,
    FINDING_ADDED,
    ROUND_ADDED,
    SPEND_REPORT_ADDED,
    GOAL_UPDATE_ADDED,
    GOAL_UPDATE_MISSED,
    GOAL_PERIOD_ENDED,
    PLAN_REVISED,
    GOAL_VERIFIER_JOINED,
    GOAL_SET,
    GOAL_PROPOSED,
    GOAL_CHANGE_PROPOSED,
    GOAL_CHANGE_DECLINED,
    GOAL_APPROVED,
    GOAL_DECLINED,
    GOAL_OFFER_DECLINED,
    GOAL_OFFERED,
    GOAL_OWNER_CHANGED,
    GOAL_READY_TO_CONFIRM,
    KNOWLEDGE_DISMISSED,
    KNOWLEDGE_MARKED_UP_TO_DATE,
    KNOWLEDGE_REVIEW_DATE_SET,
    KNOWLEDGE_TAKEN_BACK,
    KNOWLEDGE_VIEWED,
    AGENT_DECLINED,
    AGENT_JOINED,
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
    FILE_REMOVED,
    FILE_REPORTED,
    FILE_REPORT_WITHDRAWN,
    FILE_RESTORED,
    FILE_STORE_ENDED,
    FILE_TEXT_ADDED,
    FILE_VERSION_PREVIEW_CHANGED,
    FILE_UPLOADED,
    FILE_VERSION_DELETED,
    KNOWLEDGE_APPROVED,
    KNOWLEDGE_DECLINED,
    KNOWLEDGE_EDITED,
    KNOWLEDGE_ERASED,
    KNOWLEDGE_FILE_ATTACHED,
    KNOWLEDGE_PROPOSAL_ERASED,
    KNOWLEDGE_MOVED,
    KNOWLEDGE_OUT_OF_DATE,
    KNOWLEDGE_PROPOSAL_ENDED,
    KNOWLEDGE_PROPOSED,
    KNOWLEDGE_REMOVED,
    KNOWLEDGE_RESTORED,
    KNOWLEDGE_VERSION_ERASED,
    KNOWLEDGE_RULE_CHANGED,
    KNOWLEDGE_WRITTEN,
    MEMBER_ADDED,
    MEMBER_CHANGED,
    MEMBER_FORMER_OWNER_RETURNED,
    MEMBER_LEFT,
    MEMBER_REMOVED,
    PERSON_ADDED,
    PERSON_CHANGED,
    PERSON_GRANTS_CHANGED,
    PERSON_SPACE_ROLE_CAP_CHANGED,
    PERSON_REMOVED,
    PERSON_SETUP_LINK_GIVEN,
    REQUEST_ACKNOWLEDGED,
    REQUEST_ANSWER_NOT_SENT,
    REQUEST_CREATED,
    REQUEST_DECISION_VOIDED,
    REQUEST_HELD,
    REQUEST_HOLD_TAKEN_BACK,
    REQUEST_OPENED,
    REQUEST_PASSED_ON,
    REQUEST_HANDED_OFF,
    REQUEST_REASSIGNED,
    REQUEST_REMINDER_DUE,
    REQUEST_RESOLVED,
    REQUEST_REVISED,
    REQUEST_STALE,
    REQUEST_WITHDRAWN,
    SUGGESTION_ADDRESSED,
    SUGGESTION_DECLINED,
    SUGGESTION_PICKED_UP,
    SUGGESTION_READ_BACK,
    SUGGESTION_SENT,
    SUGGESTION_WITHDRAWN,
    SPACE_ARCHIVED,
    SPACE_DELETED,
    SPACE_HOLD_CHANGED,
    SPACE_CHANGED,
    SPACE_CREATED,
    SPACE_RESTORED,
    TASK_ACCEPTED,
    TASK_BLOCKER_REMOVED,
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
    TASK_VERDICT_VOIDED,
    TASK_REVIEW_ASKED,
    TASK_STARTED,
    TENANT_CHANGED,
    TENANT_CREATED,
    TENANT_DELETED,
    ACCOUNT_CREATED,
    ACCOUNT_DELETION_STARTED,
    ACCOUNT_DELETED,
    ACCOUNT_STOP_CHANGED,
    ACCOUNT_EXPORTED,
];
const LEFT: &str = "left";
const PERSON: &str = "person";
const ROLE: &str = "role";
/// On a role change of a person who read as a Viewer before it, so they aren't told again.
pub(crate) const ALREADY_VIEWER: &str = "already_viewer";
pub(crate) const ALREADY_OWNER: &str = "already_owner";

/// The operation's name on its events and the kind it records; `None` where no contract names a kind.
const fn wire(operation: WriteOperation) -> (&'static str, Option<EventKind>) {
    (operation_name(operation), event_kind(operation))
}

#[expect(
    clippy::too_many_lines,
    reason = "exhaustive write-operation registry keeps every operation explicit"
)]
pub(crate) const fn operation_name(operation: WriteOperation) -> &'static str {
    match operation {
        WriteOperation::AnswerRequest => "AnswerRequest",
        WriteOperation::ApproveRequest => "ApproveRequest",
        WriteOperation::AskApproval => "AskApproval",
        WriteOperation::AskQuestion => "AskQuestion",
        WriteOperation::AskSponsor => "AskSponsor",
        WriteOperation::DeclineRequest => "DeclineRequest",
        WriteOperation::RecordKeyOutcome => "RecordKeyOutcome",
        WriteOperation::RecordKnowledgeReads => "RecordKnowledgeReads",
        WriteOperation::RecordSuggestionPickup => "RecordSuggestionPickup",
        WriteOperation::SuggestGoal => "SuggestGoal",
        WriteOperation::SuggestTask => "SuggestTask",
        WriteOperation::WithdrawSuggestion => "WithdrawSuggestion",
        WriteOperation::ReadBackSuggestion => "ReadBackSuggestion",
        WriteOperation::CorrectSuggestion => "CorrectSuggestion",
        WriteOperation::AddressSuggestion => "AddressSuggestion",
        WriteOperation::DeclineSuggestion => "DeclineSuggestion",
        WriteOperation::RecordRequestPickup => "RecordRequestPickup",
        WriteOperation::MarkRequestOpened => "MarkRequestOpened",
        WriteOperation::RecordSpaceContextDelivery => "RecordSpaceContextDelivery",
        WriteOperation::RecordStepUpOpener => "RecordStepUpOpener",
        WriteOperation::AcceptTask => "AcceptTask",
        WriteOperation::AddCheckpoint => "AddCheckpoint",
        WriteOperation::AddPin => "AddPin",
        WriteOperation::MakeGoalStanding => "MakeGoalStanding",
        WriteOperation::AddGoalPeriods => "AddGoalPeriods",
        WriteOperation::ChangeGoal => "ChangeGoal",
        WriteOperation::ChangeGoalGates => "ChangeGoalGates",
        WriteOperation::ChangeGoalHealth => "ChangeGoalHealth",
        WriteOperation::DropGoal => "DropGoal",
        WriteOperation::ApproveGoal => "ApproveGoal",
        WriteOperation::DeclineGoal => "DeclineGoal",
        WriteOperation::ProposeGoal => "ProposeGoal",
        WriteOperation::ProposeGoalChange => "ProposeGoalChange",
        WriteOperation::ConfirmGoal => "ConfirmGoal",
        WriteOperation::AckGoal => "AckGoal",
        WriteOperation::AnswerGoal => "AnswerGoal",
        WriteOperation::AcceptGoal => "AcceptGoal",
        WriteOperation::OfferGoal => "OfferGoal",
        WriteOperation::BlockGoal => "BlockGoal",
        WriteOperation::NotYetGoal => "NotYetGoal",
        WriteOperation::AddFinding => "AddFinding",
        WriteOperation::AddRound => "AddRound",
        WriteOperation::AddGoalUpdate => "AddGoalUpdate",
        WriteOperation::AddSpendReport => "AddSpendReport",
        WriteOperation::RevisePlan => "RevisePlan",
        WriteOperation::JoinGoal => "JoinGoal",
        WriteOperation::PursueGoal => "PursueGoal",
        WriteOperation::BindGoal => "BindGoal",
        WriteOperation::ReleaseGoal => "ReleaseGoal",
        WriteOperation::ReopenGoal => "ReopenGoal",
        WriteOperation::SetGoal => "SetGoal",
        WriteOperation::MovePin => "MovePin",
        WriteOperation::RemovePin => "RemovePin",
        WriteOperation::RemoveTaskBlocker => "RemoveTaskBlocker",
        WriteOperation::AddComment => "AddComment",
        WriteOperation::AddExportContents => "AddExportContents",
        WriteOperation::AddMember => "AddMember",
        WriteOperation::AddPerson => "AddPerson",
        WriteOperation::AddFileTexts => "AddFileTexts",
        WriteOperation::AddRenditions => "AddRenditions",
        WriteOperation::AddRequestReminders => "AddRequestReminders",
        WriteOperation::ApprovePersonRequest => "ApprovePersonRequest",
        WriteOperation::ApprovePersonalContextProposal => "ApprovePersonalContextProposal",
        WriteOperation::BindAgentSession => "BindAgentSession",
        WriteOperation::CancelTask => "CancelTask",
        WriteOperation::ChangeAccountStop => "ChangeAccountStop",
        WriteOperation::ChangeLapsedClaims => "ChangeLapsedClaims",
        WriteOperation::ChangeQuietFlags => "ChangeQuietFlags",
        WriteOperation::ChangeAppearance => "ChangeAppearance",
        WriteOperation::ChangeKnowledgeEntry => "ChangeKnowledgeEntry",
        WriteOperation::AttachKnowledge => "AttachKnowledge",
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
        WriteOperation::RemoveFile => "RemoveFile",
        WriteOperation::ReportFile => "ReportFile",
        WriteOperation::RestoreFile => "RestoreFile",
        WriteOperation::WithdrawReport => "WithdrawReport",
        WriteOperation::CreateAccount => "CreateAccount",
        WriteOperation::AddRun => "AddRun",
        WriteOperation::CreateAgentSignIn => "CreateAgentSignIn",
        WriteOperation::CreateCliSignIn => "CreateCliSignIn",
        WriteOperation::CreateToken => "CreateToken",
        WriteOperation::RevokeToken => "RevokeToken",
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
        WriteOperation::DeleteFile => "DeleteFile",
        WriteOperation::DeleteComment => "DeleteComment",
        WriteOperation::DeleteExpiredAccountLinks => "DeleteExpiredAccountLinks",
        WriteOperation::DeleteExpiredAuthorizationCodes => "DeleteExpiredAuthorizationCodes",
        WriteOperation::DeleteExpiredHandOffs => "DeleteExpiredHandOffs",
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
        WriteOperation::EraseKnowledge => "EraseKnowledge",
        WriteOperation::EraseRecordField => "EraseRecordField",
        WriteOperation::RemoveComment => "RemoveComment",
        WriteOperation::EndAbandonedStores => "EndAbandonedStores",
        WriteOperation::FinishTask => "FinishTask",
        WriteOperation::HandOffRequest => "HandOffRequest",
        WriteOperation::ReassignRequest => "ReassignRequest",
        WriteOperation::ViewKnowledge => "ViewKnowledge",
        WriteOperation::JoinOrg => "JoinOrg",
        WriteOperation::JoinSpace => "JoinSpace",
        WriteOperation::JoinSpaceAsOwner => "JoinSpaceAsOwner",
        WriteOperation::LeaveSpace => "LeaveSpace",
        WriteOperation::LinkFile => "LinkFile",
        WriteOperation::MarkInboxRead => "MarkInboxRead",
        WriteOperation::MarkSeen => "MarkSeen",
        WriteOperation::AddMute => "AddMute",
        WriteOperation::RemoveMute => "RemoveMute",
        WriteOperation::AddHomeOpen => "AddHomeOpen",
        WriteOperation::ChangeHomeLayout => "ChangeHomeLayout",
        WriteOperation::ChangeViewChoice => "ChangeViewChoice",
        WriteOperation::ChangeConnectTool => "ChangeConnectTool",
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
        WriteOperation::NotMeTask => "NotMeTask",
        WriteOperation::RemoveAgent => "RemoveAgent",
        WriteOperation::RemoveMember => "RemoveMember",
        WriteOperation::RemovePerson => "RemovePerson",
        WriteOperation::ReturnTask => "ReturnTask",
        WriteOperation::ReviewDateKnowledge => "ReviewDateKnowledge",
        WriteOperation::ReviewTask => "ReviewTask",
        WriteOperation::RevisePersonRequest => "RevisePersonRequest",
        WriteOperation::RevokeExports => "RevokeExports",
        WriteOperation::RollBackKnowledgeEntry => "RollBackKnowledgeEntry",
        WriteOperation::ArchiveSpace => "ArchiveSpace",
        WriteOperation::ChangeSpaceHold => "ChangeSpaceHold",
        WriteOperation::RestoreSpace => "RestoreSpace",
        WriteOperation::RotateJoinCode => "RotateJoinCode",
        WriteOperation::RuleKnowledge => "RuleKnowledge",
        WriteOperation::UpToDateKnowledge => "UpToDateKnowledge",
        WriteOperation::SetPersonalContext => "SetPersonalContext",
        WriteOperation::StartTask => "StartTask",
        WriteOperation::SubmitPersonRequest => "SubmitPersonRequest",
        WriteOperation::VerifyTask => "VerifyTask",
    }
}

pub(crate) const fn default_event_kind(operation: WriteOperation) -> Option<EventKind> {
    event_kind(operation)
}

#[expect(
    clippy::too_many_lines,
    reason = "exhaustive write-operation registry keeps every operation explicit"
)]
const fn event_kind(operation: WriteOperation) -> Option<EventKind> {
    match operation {
        WriteOperation::AcceptTask => Some(TASK_ACCEPTED),
        WriteOperation::AskQuestion | WriteOperation::AskApproval | WriteOperation::AskSponsor => {
            Some(REQUEST_CREATED)
        }
        WriteOperation::AnswerRequest
        | WriteOperation::ApproveRequest
        | WriteOperation::DeclineRequest => Some(REQUEST_RESOLVED),
        WriteOperation::RecordKeyOutcome => None,
        WriteOperation::RecordKnowledgeReads => None,
        WriteOperation::RecordSuggestionPickup => Some(SUGGESTION_PICKED_UP),
        WriteOperation::CorrectSuggestion
        | WriteOperation::SuggestGoal
        | WriteOperation::SuggestTask => Some(SUGGESTION_SENT),
        WriteOperation::ReadBackSuggestion => Some(SUGGESTION_READ_BACK),
        WriteOperation::WithdrawSuggestion => Some(SUGGESTION_WITHDRAWN),
        WriteOperation::AddressSuggestion => Some(SUGGESTION_ADDRESSED),
        WriteOperation::DeclineSuggestion => Some(SUGGESTION_DECLINED),
        WriteOperation::RecordRequestPickup => None,
        WriteOperation::MarkRequestOpened => Some(REQUEST_OPENED),
        WriteOperation::RecordSpaceContextDelivery => None,
        WriteOperation::RecordStepUpOpener => None,
        WriteOperation::AddCheckpoint => Some(TASK_CHECKPOINT_ADDED),
        WriteOperation::AddPin => Some(PIN_ADDED),
        WriteOperation::MakeGoalStanding
        | WriteOperation::ChangeGoal
        | WriteOperation::ChangeGoalGates => Some(GOAL_TERMS_CHANGED),
        WriteOperation::AddGoalPeriods => Some(GOAL_PERIOD_ENDED),
        WriteOperation::DropGoal => Some(GOAL_DROPPED),
        WriteOperation::ProposeGoal => Some(GOAL_PROPOSED),
        WriteOperation::ProposeGoalChange => Some(GOAL_CHANGE_PROPOSED),
        WriteOperation::ApproveGoal | WriteOperation::DeclineGoal => None,
        WriteOperation::ConfirmGoal => Some(GOAL_ACHIEVED),
        WriteOperation::AckGoal => None,
        WriteOperation::AcceptGoal => None,
        WriteOperation::OfferGoal => Some(GOAL_OFFERED),
        WriteOperation::AnswerGoal => Some(EventKind {
            name: "goal.unblocked",
            version: 1,
        }),
        WriteOperation::BlockGoal => Some(EventKind {
            name: "goal.blocked",
            version: 1,
        }),
        WriteOperation::NotYetGoal => Some(GOAL_NOT_YET),
        WriteOperation::AddFinding => Some(FINDING_ADDED),
        WriteOperation::AddRound => Some(ROUND_ADDED),
        WriteOperation::AddGoalUpdate => Some(GOAL_UPDATE_ADDED),
        WriteOperation::AddSpendReport => Some(SPEND_REPORT_ADDED),
        WriteOperation::RevisePlan => Some(PLAN_REVISED),
        WriteOperation::JoinGoal => Some(GOAL_VERIFIER_JOINED),
        WriteOperation::PursueGoal => Some(GOAL_PURSUIT_STARTED),
        WriteOperation::BindGoal => Some(GOAL_GOAL_MODE_BOUND),
        WriteOperation::ReleaseGoal => Some(GOAL_PURSUIT_RELEASED),
        WriteOperation::ReopenGoal => Some(GOAL_REOPENED),
        WriteOperation::ChangeGoalHealth => Some(GOAL_HEALTH_CHANGED),
        WriteOperation::SetGoal => Some(GOAL_SET),
        WriteOperation::MovePin => Some(PIN_MOVED),
        WriteOperation::RemovePin => Some(PIN_REMOVED),
        WriteOperation::RemoveTaskBlocker => Some(TASK_BLOCKER_REMOVED),
        WriteOperation::AddComment => Some(COMMENT_ADDED),
        WriteOperation::AddMember => Some(MEMBER_ADDED),
        WriteOperation::AddPerson => Some(PERSON_ADDED),
        WriteOperation::AddFileTexts => Some(FILE_TEXT_ADDED),
        WriteOperation::AddRenditions => Some(FILE_VERSION_PREVIEW_CHANGED),
        WriteOperation::AddRequestReminders => Some(REQUEST_REMINDER_DUE),
        WriteOperation::ApprovePersonRequest => Some(REQUEST_RESOLVED),
        WriteOperation::ApprovePersonalContextProposal => None,
        WriteOperation::BindAgentSession => None,
        WriteOperation::CancelTask => Some(crate::TASK_CANCELED),
        WriteOperation::ChangeAccountStop => Some(ACCOUNT_STOP_CHANGED),
        WriteOperation::ChangeLapsedClaims | WriteOperation::ChangeQuietFlags => None,
        WriteOperation::ChangeAppearance => None,
        WriteOperation::ChangeKnowledgeEntry => Some(KNOWLEDGE_EDITED),
        WriteOperation::AttachKnowledge => Some(KNOWLEDGE_FILE_ATTACHED),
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
        WriteOperation::RemoveFile => Some(FILE_REMOVED),
        WriteOperation::ReportFile => Some(FILE_REPORTED),
        WriteOperation::RestoreFile => Some(FILE_RESTORED),
        WriteOperation::WithdrawReport => Some(FILE_REPORT_WITHDRAWN),
        WriteOperation::CreateAccount => Some(ACCOUNT_CREATED),
        WriteOperation::AddRun => None,
        WriteOperation::CreateAgentSignIn => None,
        WriteOperation::CreateCliSignIn => None,
        WriteOperation::CreateToken | WriteOperation::RevokeToken => None,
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
        WriteOperation::DeleteFile => Some(FILE_VERSION_DELETED),
        WriteOperation::DeleteComment => Some(COMMENT_DELETED),
        WriteOperation::DeleteExpiredAccountLinks => None,
        WriteOperation::DeleteExpiredAuthorizationCodes => None,
        WriteOperation::DeleteExpiredHandOffs => None,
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
        WriteOperation::EraseKnowledge => Some(KNOWLEDGE_ERASED),
        WriteOperation::EraseRecordField => Some(RECORD_FIELD_ERASED),
        WriteOperation::RemoveComment => Some(COMMENT_REMOVED),
        WriteOperation::EndAbandonedStores => Some(FILE_STORE_ENDED),
        WriteOperation::FinishTask => Some(TASK_FINISHED),
        WriteOperation::JoinOrg => None,
        WriteOperation::JoinSpace => None,
        WriteOperation::JoinSpaceAsOwner => None,
        WriteOperation::LeaveSpace => Some(MEMBER_LEFT),
        WriteOperation::LinkFile => Some(FILE_LINKED),
        WriteOperation::MarkInboxRead
        | WriteOperation::MarkSeen
        | WriteOperation::AddMute
        | WriteOperation::RemoveMute => None,
        WriteOperation::AddHomeOpen
        | WriteOperation::ChangeHomeLayout
        | WriteOperation::ChangeViewChoice
        | WriteOperation::ChangeConnectTool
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
        WriteOperation::HandOffRequest => Some(REQUEST_HANDED_OFF),
        WriteOperation::ReassignRequest => Some(REQUEST_REASSIGNED),
        WriteOperation::ViewKnowledge => Some(KNOWLEDGE_VIEWED),
        WriteOperation::ProposePersonalContext => None,
        WriteOperation::RefuseAgentFile => Some(FILE_STORE_ENDED),
        WriteOperation::RegisterAgentFile => None,
        WriteOperation::RejectPersonRequest => Some(REQUEST_RESOLVED),
        WriteOperation::DismissKnowledge => Some(KNOWLEDGE_DISMISSED),
        WriteOperation::NotMeKnowledge => Some(KNOWLEDGE_TAKEN_BACK),
        WriteOperation::NotMeRequest => Some(REQUEST_DECISION_VOIDED),
        WriteOperation::NotMeTask => Some(TASK_VERDICT_VOIDED),
        WriteOperation::RemoveAgent => Some(AGENT_REMOVED),
        WriteOperation::RemoveMember => Some(MEMBER_REMOVED),
        WriteOperation::RemovePerson => Some(PERSON_REMOVED),
        WriteOperation::ReturnTask => Some(TASK_RETURNED),
        WriteOperation::ReviewDateKnowledge => Some(KNOWLEDGE_REVIEW_DATE_SET),
        WriteOperation::ReviewTask => Some(TASK_REVIEW_ASKED),
        WriteOperation::RevisePersonRequest => Some(REQUEST_REVISED),
        WriteOperation::RollBackKnowledgeEntry => Some(KNOWLEDGE_RESTORED),
        WriteOperation::ArchiveSpace => Some(SPACE_ARCHIVED),
        WriteOperation::DeleteSpace => Some(SPACE_DELETED),
        WriteOperation::ChangeSpaceHold => Some(SPACE_HOLD_CHANGED),
        WriteOperation::RestoreSpace => Some(SPACE_RESTORED),
        WriteOperation::RotateJoinCode => Some(SPACE_JOIN_CODE_ROTATED),
        WriteOperation::RuleKnowledge => Some(KNOWLEDGE_RULE_CHANGED),
        WriteOperation::UpToDateKnowledge => Some(KNOWLEDGE_MARKED_UP_TO_DATE),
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

/// Appends the operation records' events and runs in-write consumers in the caller's transaction.
pub(super) async fn append_write_events(
    log: &EventLog,
    transaction: &DatabaseTransaction,
    records: &[OperationWriteRecord],
) -> Result<()> {
    let mut events = Vec::with_capacity(records.len());
    let mut sources = Vec::with_capacity(records.len());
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
            sources.push(Source::Transition(&transition.fact_names));
            events.push(event);
        }
        let Some(kind) = record.event_kind.or(default_kind) else {
            continue;
        };
        let Some(mut event) = write_event(record, operation, kind)? else {
            continue;
        };
        event.metadata.extend(record.metadata.clone());
        sources.push(Source::Record(record, kind));
        events.push(event.clone());
        if let Some(kind) = membership_transition(record) {
            event.id = Uuid::now_v7();
            event.kind = kind.name.into();
            event.schema_version = kind.version;
            event.recipients.clear();
            event.metadata = serde_json::from_value(serde_json::json!({
                "before":{"state":"pending"}, "after":{"state":record.metadata["member_state"]}
            }))?;
            sources.push(Source::Membership(record));
            events.push(event);
        }
    }
    let names = complete_events(transaction, &mut events, &sources).await?;
    let facts = events.iter().zip(&names);
    let facts: Vec<_> = facts
        .filter_map(|(event, names)| Some((event, names.as_ref()?)))
        .collect();
    keep_moment_facts_batch(transaction, &facts).await?;
    log.append(transaction, &events).await?;
    Ok(())
}

/// Completes each record's own event and returns each moment's names, reading each table once.
async fn complete_events(
    transaction: &DatabaseTransaction,
    events: &mut [Event],
    sources: &[Source<'_>],
) -> Result<Vec<Option<BTreeMap<Uuid, FactName>>>> {
    let tasks = load_tasks(transaction, events).await?;
    for (event, source) in events.iter_mut().zip(sources) {
        if let Source::Record(record, _) = source {
            complete_task_event(&tasks, record.operation, event);
        }
    }
    // A canceled task's event names its agent only from here on.
    let members = load_agent_members(transaction, events).await?;
    let roles = load_person_roles(transaction, events, sources).await?;
    for (event, source) in events.iter_mut().zip(sources) {
        if let Source::Record(record, kind) = source {
            let rows = (&members, &roles);
            complete(transaction, (record, *kind), event, rows).await?;
        }
    }
    let found = load_names(transaction, events, &tasks).await?;
    let rows = (&found, &members);
    let moments = events.iter().zip(sources);
    let names = moments.map(|(event, source)| match source {
        Source::Record(record, _) => event
            .tenant_id
            .map(|_| keep_names(rows, event, &record.fact_names, record.caller.as_ref())),
        Source::Membership(record) => Some(keep_names(
            rows,
            event,
            &record.fact_names,
            record.caller.as_ref(),
        )),
        // A current name replaces the one a transition carries.
        Source::Transition(carried) => {
            let mut names = (*carried).clone();
            keep_scope_names(rows, event, &mut names);
            Some(names)
        }
    });
    Ok(names.collect())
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
        | WriteOperation::MakeGoalStanding
        | WriteOperation::AddGoalPeriods
        | WriteOperation::ChangeGoal
        | WriteOperation::ChangeGoalGates
        | WriteOperation::ChangeGoalHealth
        | WriteOperation::DropGoal
        | WriteOperation::ApproveGoal
        | WriteOperation::DeclineGoal
        | WriteOperation::ProposeGoal
        | WriteOperation::ProposeGoalChange
        | WriteOperation::ConfirmGoal
        | WriteOperation::AckGoal
        | WriteOperation::AnswerGoal
        | WriteOperation::AcceptGoal
        | WriteOperation::OfferGoal
        | WriteOperation::BlockGoal
        | WriteOperation::NotYetGoal
        | WriteOperation::AddFinding
        | WriteOperation::AddRound
        | WriteOperation::AddGoalUpdate
        | WriteOperation::AddSpendReport
        | WriteOperation::RevisePlan
        | WriteOperation::JoinGoal
        | WriteOperation::PursueGoal
        | WriteOperation::BindGoal
        | WriteOperation::ReleaseGoal
        | WriteOperation::ReopenGoal
        | WriteOperation::SetGoal
        | WriteOperation::MovePin
        | WriteOperation::RemovePin
        | WriteOperation::RemoveTaskBlocker
        | WriteOperation::ChangeSpaceLayout
        | WriteOperation::ChangeSpaceTemplate
        | WriteOperation::RestoreSpaceLayout
        | WriteOperation::HideSetupCard
        | WriteOperation::DismissSetupCard
        | WriteOperation::AddComment
        | WriteOperation::AddMember
        | WriteOperation::AddPerson
        | WriteOperation::AddFileTexts
        | WriteOperation::AddRenditions
        | WriteOperation::AddRequestReminders
        | WriteOperation::AnswerRequest
        | WriteOperation::ApprovePersonRequest
        | WriteOperation::ApprovePersonalContextProposal
        | WriteOperation::ApproveRequest
        | WriteOperation::HandOffRequest
        | WriteOperation::ReassignRequest
        | WriteOperation::ViewKnowledge
        | WriteOperation::AskApproval
        | WriteOperation::AskQuestion
        | WriteOperation::AskSponsor
        | WriteOperation::BindAgentSession
        | WriteOperation::CancelTask
        | WriteOperation::ChangeAccountStop
        | WriteOperation::ChangeAppearance
        | WriteOperation::ChangeKnowledgeEntry
        | WriteOperation::AttachKnowledge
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
        | WriteOperation::RemoveFile
        | WriteOperation::ReportFile
        | WriteOperation::RestoreFile
        | WriteOperation::WithdrawReport
        | WriteOperation::CreateAccount
        | WriteOperation::AddRun
        | WriteOperation::CreateAgentSignIn
        | WriteOperation::CreateToken
        | WriteOperation::RevokeToken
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
        | WriteOperation::DeleteFile
        | WriteOperation::DeleteComment
        | WriteOperation::DeleteExpiredAccountLinks
        | WriteOperation::DeleteExpiredAuthorizationCodes
        | WriteOperation::DeleteExpiredHandOffs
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
        | WriteOperation::EraseRecordField
        | WriteOperation::EraseKnowledge
        | WriteOperation::RemoveComment
        | WriteOperation::EndAbandonedStores
        | WriteOperation::AddExportContents
        | WriteOperation::CreateExport
        | WriteOperation::DeleteReadyExports
        | WriteOperation::RevokeExports
        | WriteOperation::FinishTask
        | WriteOperation::JoinOrg
        | WriteOperation::JoinSpace
        | WriteOperation::JoinSpaceAsOwner
        | WriteOperation::LeaveSpace
        | WriteOperation::LinkFile
        | WriteOperation::MarkInboxRead
        | WriteOperation::MarkSeen
        | WriteOperation::AddMute
        | WriteOperation::RemoveMute
        | WriteOperation::AddHomeOpen
        | WriteOperation::ChangeHomeLayout
        | WriteOperation::ChangeViewChoice
        | WriteOperation::ChangeConnectTool
        | WriteOperation::ChangeHomePins
        | WriteOperation::ChangeHomeTemplate
        | WriteOperation::CreateHomeLayout
        | WriteOperation::HideHomeSuggestion
        | WriteOperation::RestoreHomeLayout
        | WriteOperation::MarkUnusedAgentSignIn
        | WriteOperation::PassPersonRequest
        | WriteOperation::ProposePersonalContext
        | WriteOperation::RecordKeyOutcome
        | WriteOperation::RecordKnowledgeReads
        | WriteOperation::RecordSuggestionPickup
        | WriteOperation::CorrectSuggestion
        | WriteOperation::ReadBackSuggestion
        | WriteOperation::SuggestGoal
        | WriteOperation::SuggestTask
        | WriteOperation::WithdrawSuggestion
        | WriteOperation::AddressSuggestion
        | WriteOperation::DeclineSuggestion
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
        | WriteOperation::NotMeTask
        | WriteOperation::RemoveAgent
        | WriteOperation::RemoveMember
        | WriteOperation::RemovePerson
        | WriteOperation::ReturnTask
        | WriteOperation::ReviewDateKnowledge
        | WriteOperation::ReviewTask
        | WriteOperation::RevisePersonRequest
        | WriteOperation::RollBackKnowledgeEntry
        | WriteOperation::ArchiveSpace
        | WriteOperation::ChangeSpaceHold
        | WriteOperation::RestoreSpace
        | WriteOperation::RotateJoinCode
        | WriteOperation::RuleKnowledge
        | WriteOperation::UpToDateKnowledge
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
        .token_id(
            caller
                .token
                .as_ref()
                .map(|token| require_stored_id(&token.id))
                .transpose()?,
        )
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
    (record, kind): (&OperationWriteRecord, EventKind),
    event: &mut Event,
    (members, roles): (&Members, &Roles),
) -> Result<()> {
    request_moment(kind, event)?;
    recorded_for_moment(kind, event)?;
    match kind {
        TOKEN_STOPPED => token_stopped_recipients(event),
        COMMENT_ADDED
        | COMMENT_EDITED
        | EXPORT_READY
        | FILE_REPORTED
        | FILE_RESTORED
        | GOAL_HEALTH_CHANGED
        | GOAL_OFFER_DECLINED
        | GOAL_READY_TO_CONFIRM
        | KNOWLEDGE_APPROVED
        | KNOWLEDGE_DECLINED
        | KNOWLEDGE_OUT_OF_DATE
        | KNOWLEDGE_PROPOSAL_ENDED
        | MEMBER_FORMER_OWNER_RETURNED => take_recipients(event),
        FILE_VERSION_DELETED => mark_owner_authorized(transaction, record, event).await,
        SPACE_ARCHIVED => space_archive_moment(transaction, event).await,
        AGENT_DECLINED | AGENT_OK_GIVEN | AGENT_REMOVED => {
            agent_removal_moment(members, record.operation, kind, event)
        }
        MEMBER_ADDED | MEMBER_LEFT | MEMBER_REMOVED => {
            member_change_moment(event, kind, record.operation, roles);
            Ok(())
        }
        MEMBER_JOINED | MEMBER_CHANGED
            if event.metadata.get("reach") == Some(&Value::Bool(true)) =>
        {
            reach_join_moment(transaction, event).await
        }
        MEMBER_CHANGED => {
            role_moment(roles, event, record.operation);
            Ok(())
        }
        REQUEST_PASSED_ON | REQUEST_HANDED_OFF | REQUEST_REASSIGNED => {
            take_passed_on_request(event)
        }
        // A role change or departure passes on goals nobody chose to hand over.
        GOAL_OWNER_CHANGED if is_automatic_goal_transfer(event) => take_owner(event),
        PERSON_ADDED | PERSON_REMOVED => person_change_moment(transaction, kind, event).await,
        TENANT_DELETED => tenant_moment(transaction, event).await,
        _ => Ok(()),
    }
}

fn member_change_moment(
    event: &mut Event,
    kind: EventKind,
    operation: WriteOperation,
    roles: &Roles,
) {
    if kind == MEMBER_LEFT && operation != WriteOperation::RemovePerson {
        return;
    }
    if kind == MEMBER_ADDED
        && changed_person(event).and_then(|person| roles.get(&person)) == Some(&SpaceRole::Owner)
    {
        event.metadata.insert(ROLE.into(), Value::from("owner"));
    }
    member_moment(event, operation);
}

fn is_automatic_goal_transfer(event: &Event) -> bool {
    matches!(
        event.metadata.get("cause").and_then(Value::as_str),
        Some("role_changed" | "member_left" | "person_left" | "person_removed")
    )
}

async fn person_change_moment(
    transaction: &DatabaseTransaction,
    kind: EventKind,
    event: &mut Event,
) -> Result<()> {
    let left = person_moment(transaction, event).await?;
    if kind == PERSON_REMOVED {
        event.metadata.insert(LEFT.to_owned(), Value::Bool(left));
    }
    Ok(())
}

fn take_passed_on_request(event: &mut Event) -> Result<()> {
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

fn agent_removal_moment(
    members: &Members,
    operation: WriteOperation,
    kind: EventKind,
    event: &mut Event,
) -> Result<()> {
    let declined = kind == AGENT_DECLINED;
    if declined && event.refs.space_id.is_none() {
        return take_recipients(event);
    }
    let ok_admitted = kind == AGENT_OK_GIVEN
        && event.metadata.get("member_state").and_then(Value::as_str) == Some("active");
    let direct = operation == WriteOperation::RemoveAgent
        && event.metadata.get("cause").and_then(Value::as_str) == Some("agent_removed");
    if (declined || ok_admitted || direct)
        && let (Some(space), Some(agent)) = (event.refs.space_id, agent_subject(event))
        && let Some(&(account, _)) = members.get(&(space, agent))
        && event.actor.as_ref().map(|actor| actor.person_id) != Some(account)
    {
        event.recipients = vec![account];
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
fn complete_task_event(tasks: &Tasks, operation: WriteOperation, event: &mut Event) {
    let record = event.refs.record.as_ref();
    let record = record.filter(|record| record.kind == "task");
    if let Some(&(_, random_id, agent, planner, person, _)) =
        record.and_then(|record| tasks.get(&record.id))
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
}

// The audit log keeps a deleted version's entry only when Core authorized the actor as the space's Owner.
async fn mark_owner_authorized(
    transaction: &DatabaseTransaction,
    record: &OperationWriteRecord,
    event: &mut Event,
) -> Result<()> {
    let mut authorized = false;
    if let (Some(caller), Some(space_id)) = (&record.caller, event.refs.space_id) {
        // An agent is never an Owner.
        if !caller.is_agent() {
            let role = read_role(transaction, caller.person_id(), &space_id.to_string()).await?;
            authorized = role == Some(SpaceRole::Owner);
        }
    }
    event
        .metadata
        .insert(OWNER_AUTHORIZED.to_owned(), Value::Bool(authorized));
    Ok(())
}

// A changed member's row still exists, so its role is read after the change.
fn role_moment(roles: &Roles, event: &mut Event, operation: WriteOperation) {
    let Some(changed) = changed_person(event) else {
        return;
    };
    let already_viewer = event.metadata.remove(ALREADY_VIEWER).is_some();
    let already_owner = event.metadata.remove(ALREADY_OWNER).is_some();
    match roles.get(&changed) {
        Some(SpaceRole::Owner) if !already_owner => {
            event.metadata.insert(ROLE.into(), Value::from("owner"));
            member_moment(event, operation);
        }
        Some(SpaceRole::Viewer) if !already_viewer => {
            event.metadata.insert(ROLE.into(), Value::from("viewer"));
            member_moment(event, operation);
        }
        _ => {}
    }
}

/// The space and person of an event about a person's membership.
fn changed_person(event: &Event) -> Option<(Uuid, Uuid)> {
    let record = event.refs.record.as_ref()?;
    (record.kind == PERSON).then_some((event.refs.space_id?, record.id))
}

/// Makes a person member the moment's recipient; an org departure notifies goal and request recipients.
fn member_moment(event: &mut Event, operation: WriteOperation) {
    if operation == WriteOperation::RemovePerson {
        event.recipients = departure_recipients(&event.metadata);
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

fn departure_recipients(metadata: &Map<String, Value>) -> Vec<Uuid> {
    let mut recipients = Vec::new();
    let items = ["passed_requests", "passed_goals"]
        .into_iter()
        .filter_map(|key| metadata.get(key).and_then(Value::as_array))
        .flatten();
    for item in items {
        let Some(id) = item
            .get("to")
            .and_then(Value::as_str)
            .and_then(|text| Uuid::parse_str(text).ok())
        else {
            continue;
        };
        if !recipients.contains(&id) {
            recipients.push(id);
        }
    }
    recipients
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

/// The names a moment keeps so it still renders: its tenant's, space's, actor's and targets'.
fn keep_names(
    rows: (&Names, &Members),
    event: &Event,
    fact_names: &BTreeMap<Uuid, FactName>,
    caller: Option<&Caller>,
) -> BTreeMap<Uuid, FactName> {
    let mut names = BTreeMap::new();
    keep_scope_names(rows, event, &mut names);
    if let Some(token) = caller.and_then(|c| c.token.as_ref())
        && let Some(id) = stored_id(&token.id)
    {
        names.insert(
            id,
            FactName {
                name: token.name.clone(),
                scopes: Vec::new(),
            },
        );
    }
    if let Some(outermost) = &event.refs.outermost {
        let scopes = reference_scopes(event, outermost, None);
        keep_reference_name(rows.0, (event.tenant_id, outermost), scopes, &mut names);
    }
    // A proposal notice names its entry only as Core does at the read, so no title is kept for one.
    let notice = [
        KNOWLEDGE_APPROVED.name,
        KNOWLEDGE_OUT_OF_DATE.name,
        KNOWLEDGE_PROPOSAL_ENDED.name,
    ];
    if let Some(record) = &event.refs.record
        && !notice.contains(&event.kind.as_str())
    {
        let scopes = reference_scopes(event, record, event.refs.outermost.as_ref());
        keep_reference_name(rows.0, (event.tenant_id, record), scopes, &mut names);
    }
    for (id, name) in fact_names {
        let kept = names.entry(*id).or_insert_with(|| name.clone());
        kept.scopes.extend(name.scopes.iter().copied());
        kept.scopes
            .sort_unstable_by_key(|scope| (scope.kind.as_str(), scope.id));
        kept.scopes.dedup();
    }
    names
}

fn keep_scope_names(rows: (&Names, &Members), event: &Event, names: &mut BTreeMap<Uuid, FactName>) {
    if let Some(tenant_id) = event.tenant_id
        && let Some(name) = find_name(rows.0, "tenant", tenant_id)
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
        && let Some(name) = find_name(rows.0, "space", space_id)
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
    keep_actor_names(rows, event, names);
}

fn keep_actor_names(
    (found, members): (&Names, &Members),
    event: &Event,
    names: &mut BTreeMap<Uuid, FactName>,
) {
    if let Some(actor) = &event.actor
        && let Some(name) = find_name(found, "person", actor.person_id)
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
        && let Some((_, Some(name))) = members.get(&(space, agent))
    {
        names.insert(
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

fn keep_reference_name(
    found: &Names,
    (tenant, reference): (Option<Uuid>, &super::RecordRef),
    scopes: Vec<Scope>,
    names: &mut BTreeMap<Uuid, FactName>,
) {
    let name = if reference.kind == "file" {
        tenant.and_then(|tenant| found.files.get(&(tenant, reference.id)).cloned())
    } else {
        find_name(found, &reference.kind, reference.id)
    };
    if let Some(name) = name {
        names.insert(reference.id, FactName { name, scopes });
    }
}

fn find_name(names: &Names, kind: &str, id: Uuid) -> Option<String> {
    names.records.get(kind)?.get(&id).cloned()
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

fn recorded_for_moment(kind: EventKind, event: &mut Event) -> Result<()> {
    if matches!(
        kind,
        REQUEST_ACKNOWLEDGED
            | REQUEST_RESOLVED
            | TASK_ACCEPTED
            | TASK_DECLINED
            | TASK_RETURNED
            | KNOWLEDGE_APPROVED
            | KNOWLEDGE_DECLINED
            | KNOWLEDGE_MARKED_UP_TO_DATE
    ) && let Some(person) = event.metadata.get("recorded_for").and_then(Value::as_str)
    {
        let person = Uuid::parse_str(person)?;
        if !event.recipients.contains(&person) {
            event.recipients.push(person);
        }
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
        GOAL_DROPPED
            | GOAL_REOPENED
            | REQUEST_ANSWER_NOT_SENT
            | REQUEST_CREATED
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

async fn load_tasks(transaction: &DatabaseTransaction, events: &[Event]) -> Result<Tasks> {
    let ids = events
        .iter()
        .flat_map(|event| [&event.refs.outermost, &event.refs.record])
        .flatten()
        .filter(|target| target.kind == "task")
        .map(|target| target.id)
        .collect();
    use space_task::Column as Task;
    let columns = [
        Task::Id,
        Task::RandomId,
        Task::AgentId,
        Task::PlannerAgentId,
        Task::PersonId,
        Task::Title,
    ];
    let rows: Vec<TaskRow> =
        find_rows::<space_task::Entity, _, 6>(transaction, Some(&ids), columns).await?;
    Ok(rows.into_iter().map(|row| (row.0, row)).collect())
}

fn collect_name_ids(events: &[Event]) -> BTreeMap<&'static str, BTreeSet<Uuid>> {
    let mut ids = BTreeMap::<&'static str, BTreeSet<Uuid>>::new();
    for event in events {
        let actor = event.actor.as_ref().map(|actor| actor.person_id);
        let scopes = [
            ("tenant", event.tenant_id),
            ("space", event.refs.space_id),
            ("person", actor),
        ];
        for (kind, id) in scopes {
            ids.entry(kind).or_default().extend(id);
        }
        for target in [&event.refs.outermost, &event.refs.record]
            .into_iter()
            .flatten()
        {
            let kind = match target.kind.as_str() {
                "goal" => "goal",
                "knowledge" => "knowledge",
                "person" => "person",
                "space" => "space",
                "tenant" => "tenant",
                _ => continue,
            };
            ids.entry(kind).or_default().insert(target.id);
        }
    }
    ids
}

/// The names of everything the events point at, by reference kind.
async fn load_names(
    transaction: &DatabaseTransaction,
    events: &[Event],
    tasks: &Tasks,
) -> Result<Names> {
    let ids = collect_name_ids(events);
    let tenants: Vec<(Uuid, String)> = find_rows::<space_tenant::Entity, _, 2>(
        transaction,
        ids.get("tenant"),
        [space_tenant::Column::Id, space_tenant::Column::Name],
    )
    .await?;
    let spaces: Vec<(Uuid, String)> = find_rows::<space::Entity, _, 2>(
        transaction,
        ids.get("space"),
        [space::Column::Id, space::Column::Name],
    )
    .await?;
    let people: Vec<(Uuid, String)> = find_rows::<space_person::Entity, _, 2>(
        transaction,
        ids.get("person"),
        [space_person::Column::Id, space_person::Column::Name],
    )
    .await?;
    use space_goal::Column as Goal;
    let goals: Vec<(Uuid, String)> = find_rows::<space_goal::Entity, _, 2>(
        transaction,
        ids.get("goal"),
        [Goal::Id, Goal::Title],
    )
    .await?;
    let files = load_file_names(transaction, events).await?;
    let entries = load_knowledge_names(transaction, ids.get("knowledge")).await?;
    let tasks = tasks.values().map(|task| (task.0, task.5.clone()));
    Ok(Names {
        records: BTreeMap::from([
            ("goal", goals.into_iter().collect()),
            ("knowledge", entries),
            ("person", people.into_iter().collect()),
            ("space", spaces.into_iter().collect()),
            ("task", tasks.collect()),
            ("tenant", tenants.into_iter().collect()),
        ]),
        files,
    })
}

async fn load_file_names(
    tx: &DatabaseTransaction,
    events: &[Event],
) -> Result<BTreeMap<(Uuid, Uuid), String>> {
    use space_agent_file::Column as File;
    let pairs = events
        .iter()
        .filter_map(|event| Some((event.tenant_id?, &event.refs)))
        .flat_map(|(tenant, refs)| {
            [&refs.outermost, &refs.record]
                .into_iter()
                .flatten()
                .filter(|target| target.kind == "file")
                .map(move |target| (tenant, target.id))
        })
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect::<Vec<_>>();
    let mut names = BTreeMap::new();
    for chunk in pairs.chunks(READ_CHUNK) {
        let rows: Vec<FileRow> = space_agent_file::Entity::find()
            .select_only()
            .columns([
                File::TenantId,
                File::Id,
                File::FileName,
                File::LinkTitle,
                File::LinkAddress,
            ])
            .filter(
                Expr::tuple([Expr::col(File::TenantId), Expr::col(File::Id)])
                    .in_tuples(chunk.iter().copied()),
            )
            .filter(published_attachment_condition())
            .into_tuple()
            .all(tx)
            .await?;
        names.extend(
            rows.into_iter()
                .filter_map(|(tenant, id, name, title, address)| {
                    Some(((tenant, id), name.or(title).or(address)?))
                }),
        );
    }
    Ok(names)
}

async fn load_knowledge_names(
    transaction: &DatabaseTransaction,
    ids: Option<&BTreeSet<Uuid>>,
) -> Result<BTreeMap<Uuid, String>> {
    use space_knowledge::Column as Entry;
    let columns = [
        Entry::Id,
        Entry::Path,
        Entry::DisplayName,
        Entry::DerivedDisplayName,
    ];
    let entries: Vec<(Uuid, String, Option<String>, Option<String>)> =
        find_rows::<space_knowledge::Entity, _, 4>(transaction, ids, columns).await?;
    Ok(entries
        .into_iter()
        .map(|(id, path, display_name, derived_display_name)| {
            (
                id,
                display_name_or_derived(
                    &path,
                    display_name.as_deref(),
                    derived_display_name.as_deref(),
                ),
            )
        })
        .collect())
}

/// The members of the agents the events name, in the spaces they name.
async fn load_agent_members(
    transaction: &DatabaseTransaction,
    events: &[Event],
) -> Result<Members> {
    let pairs: BTreeSet<_> = events
        .iter()
        .filter_map(|event| Some((event.refs.space_id?, agent_subject(event)?)))
        .collect();
    let mut members = Members::new();
    for chunk in Vec::from_iter(pairs).chunks(READ_CHUNK) {
        use member::Column as Member;
        let rows = member::Entity::find()
            .select_only()
            .columns([
                Member::SpaceId,
                Member::AgentId,
                Member::AccountId,
                Member::AgentName,
            ])
            .filter(Member::SpaceId.is_in(chunk.iter().map(|pair| pair.0)))
            .filter(Member::AgentId.is_in(chunk.iter().map(|pair| pair.1)))
            .into_tuple::<(Uuid, Uuid, Uuid, Option<String>)>()
            .all(transaction)
            .await?;
        let rows = rows.into_iter();
        members.extend(rows.map(|(space, agent, account, name)| ((space, agent), (account, name))));
    }
    Ok(members)
}

/// Each changed person's role in the space after the change, as `read_role` answers it.
async fn load_person_roles(
    transaction: &DatabaseTransaction,
    events: &[Event],
    sources: &[Source<'_>],
) -> Result<Roles> {
    let changed: BTreeSet<_> = events
        .iter()
        .zip(sources)
        .filter(|(_, source)| matches!(source, Source::Record(_, MEMBER_ADDED | MEMBER_CHANGED)))
        .filter(|(event, _)| event.metadata.get("reach") != Some(&Value::Bool(true)))
        .filter_map(|(event, _)| changed_person(event))
        .collect();
    let mut roles = Roles::new();
    for chunk in Vec::from_iter(changed).chunks(READ_CHUNK) {
        let spaces = SpaceRepository::builder()
            .connection(transaction)
            .build()
            .live_by_ids(chunk.iter().map(|pair| pair.0.to_string()).collect())
            .await?;
        for tenant in BTreeSet::from_iter(spaces.iter().map(|space| space.tenant_id)) {
            require_live_tenant(transaction, &tenant.to_string())
                .await
                .map_err(SpaceAccessError::from)?;
        }
        let rows = member::Entity::find()
            .filter(member::Column::SpaceId.is_in(spaces.iter().map(|space| space.id)))
            .filter(member::Column::AccountId.is_in(chunk.iter().map(|pair| pair.1)))
            .filter(member::Column::AgentId.is_null())
            .filter(member::Column::State.eq("active"))
            .all(transaction)
            .await?;
        for row in rows {
            let role = SpaceRole::try_from(row.role.as_str())
                .map_err(|error| DbErr::Type(error.to_string()))?;
            roles.insert((row.space_id, row.account_id), role);
        }
    }
    Ok(roles)
}

/// The rows of these IDs, with one read for every `READ_CHUNK` of them; the first column is the ID.
async fn find_rows<E: EntityTrait, R: TryGetableMany, const N: usize>(
    transaction: &DatabaseTransaction,
    ids: Option<&BTreeSet<Uuid>>,
    columns: [E::Column; N],
) -> Result<Vec<R>> {
    let ids: Vec<Uuid> = ids.into_iter().flatten().copied().collect();
    let mut rows = Vec::new();
    for chunk in ids.chunks(READ_CHUNK) {
        let found = E::find()
            .select_only()
            .columns(columns)
            .filter(columns[0].is_in(chunk.iter().copied()))
            .into_tuple::<R>();
        rows.extend(found.all(transaction).await?);
    }
    Ok(rows)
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

fn token_stopped_recipients(event: &mut Event) -> Result<()> {
    event.recipients = event
        .metadata
        .get("person_id")
        .and_then(Value::as_str)
        .and_then(stored_id)
        .into_iter()
        .collect();
    Ok(())
}
/// A pursuing agent posted a periodic goal update.
pub const GOAL_UPDATE_ADDED: EventKind = EventKind {
    name: "goal_update.added",
    version: 1,
};
/// A pursued update period passed its grace time without an update.
pub const GOAL_UPDATE_MISSED: EventKind = EventKind {
    name: "goal.update_missed",
    version: 1,
};

/// A standing goal period settled after its due time.
pub const GOAL_PERIOD_ENDED: EventKind = EventKind {
    name: "goal.period_ended",
    version: 1,
};
