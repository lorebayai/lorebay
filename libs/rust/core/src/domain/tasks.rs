use std::collections::{BTreeMap, HashMap, HashSet};
use std::slice::from_ref;
use std::time::{Duration, SystemTime};

use lorebay_http::ApiTime;
use lorebay_messages::{Message, Value, message};
use lorebay_storage::PurgeClass;
use lorebay_types::{CursorBinding, Reference, Secret, SortKey, is_id_shaped, sha256_hex};
use sea_orm::entity::prelude::DateTimeWithTimeZone;
use sea_orm::sea_query::SelectStatement;
use sea_orm::{ActiveModelTrait, DatabaseTransaction, DbErr, IntoActiveModel, Set};
use serde::ser::SerializeMap;
use serde::{Serialize, Serializer};
use serde_json::json;
use thiserror::Error;
use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::agent_file_reports::LinkReports;
use super::agent_file_stores::cleanup_file_versions;
use super::agent_files::{agent_file_refs, file_person_names};
use super::agent_names::{agent_name, agent_names_for_caller};
use super::comments::lock_task_pins_and_comments;
use super::goals::{
    GoalError, GoalQuery, SpendSource, UsedResults, finish_task_spend, hold_after_close,
    list_goals, mark_used_results, record_task_spend, validate_used_results,
};
use super::id::{decode_task_id, encode_task_id, primary_key, random_task_id};
use super::key::{KeyKind, format_key};
use super::live::{can_read_live_task, readable_live_tasks};
use super::pagination::{
    Page, PageOptions, PageSizeError, cursor_binding, decode_keyset, encode_keyset,
};
use super::people::{people_names, people_with_former, person_by_id, person_by_username};
use super::person_request_apply::StepUpWait;
use super::record_deletion::{DeletedRecord, RecordDeletion};
use super::request_decide::{end_offers, live_database_now, replay_end_offers};
use super::request_reads::{task_request_words, waiting_notice};
use super::short_links::{LinkKind, request_short_link, reserve_link_token, short_link};
use super::space_access::{
    AuthorizedSpace, READ_ROLES, SpaceAccessError, WRITE_ROLES, check_active_person, check_space,
    read_operation_allowed,
};
use super::space_files::FileVisibility;
use super::space_hold::{EffectiveClaim, HoldEpisodes};
use super::spaces::{SpaceIdentity, space_identity};
use super::task_access::{
    GoalLocks, TaskAccessError, TaskAction, TaskCheck, TaskStateHint, check_checkpoint_task,
    check_file_task, check_task, check_task_with_goal, display_error, resolve_task,
};
use super::task_endings::{apply_result, apply_title, clean_task_text};
use super::task_history::checkpoint_preview;
use super::task_holds::sponsor_can_write;
use super::task_leases::{check_live_claim, task_claim, task_episodes, waiting_silent_flag};
use super::task_links::{
    RemovedBlocker, add_task_links, blocked_flags, check_link_counts, checked_links, clean_brief,
    insert_links, resolve_blockers, stored_removed_blocker_person_ids,
};
use super::task_marks::{add_agent_marks, checkpoint_slot, read_slots, summary_slots};
use super::task_offers::latest_offer;
use super::task_result_sections::ResultSection;
use super::task_results::{
    checkpoint_results, delete_results_for_task, filter_task_files, hydrate_task_results,
    result_page, snapshot_draft,
};
use super::task_review::{TaskReviewContext, TaskReviewState, apply_task_review, used_by_name};
use super::task_state::{change_state, goal_state_group, record_goal_states};
use super::task_verdicts::{TaskReturnTag, TaskVerdict, VerdictResultMeta, build_task_verdicts};
use super::turned_down::TurnedDown;
use super::{
    AgentCheckpointPreview, AgentFile, AgentMark, CallerError, CheckpointBody, CheckpointHeadline,
    CheckpointSize, CheckpointSteps, NewCheckpoint, TaskCancelCode, TaskCancellation, TaskFailure,
    TaskFailureSource, TaskFilterError, TaskFilters, TaskGroup, TaskKeyword, TaskKnowledgeLink,
    TaskLink, TaskPassageError, TaskResult, TaskResultInput, TaskResultVersion, TaskState,
    TaskTextError, TaskTitle, VerifiedAgentOutcome,
};
use crate::domain::stored::{require_stored_id, stored_time, valid_wire_time, wire_time};
use crate::entity::{
    space, space_agent_file as agent_file, space_checkpoint as checkpoint, space_goal,
    space_person_request, space_task as task, space_task_result, space_task_verdict,
};
use crate::operation::{OperationAccess, boxed, object_ref, object_refs};
use crate::repository::PinRepository;
use crate::repository::{
    AgentArrivalRepository, AgentFileReportRepository, AgentFileRepository,
    AgentFileVersionRepository, CheckpointRepository, CommentRepository, CommentTargetRepository,
    GoalFilter, GoalRepository, MemberRepository, NamespaceTaskAfter, NamespaceTaskQuery,
    PersonRequestRepository, RequestAssignmentRepository, SpaceRepository, TaskListFilter,
    TaskRepository, TaskResultRepository, TaskVerdictRepository,
};
use crate::{
    ActorChannel, AgentIdentity, CallContext, CallTarget, Caller, Entitlements, LibrarySettings,
    LibraryState, OperationHandle, PersonRequestStatus, RequestRead, ServerWordsInput, SpaceRole,
    TargetKind, TaskSettings, TextSanitizer, Write, WriteOperation, fold_letters, messages,
};
use crate::{StoredReason, TaskFlag};

pub(super) const LIST_TASKS: &str = "list_tasks";

#[derive(Debug, Error)]
#[error("{}", self.message().english())]
#[non_exhaustive]
pub enum TaskError {
    #[error(transparent)]
    Access(#[from] TaskAccessError),
    AlreadyDecided(Message),
    #[error(transparent)]
    Caller(#[from] CallerError),
    CancelPreview(Message),
    CheckpointNotFound,
    CheckpointTooLong {
        key: String,
        actual: usize,
        limit: usize,
    },
    #[error(transparent)]
    Database(#[from] DbErr),
    #[error(transparent)]
    Filter(#[from] TaskFilterError),
    #[error(transparent)]
    Goal(#[from] super::GoalError),
    GoalNotInForce(Message),
    #[error(transparent)]
    Internal(#[from] anyhow::Error),
    InvalidCursor,
    #[error(transparent)]
    InvalidPageSize(#[from] PageSizeError),
    /// The person's own verdict over a channel that isn't their browser; nothing was recorded.
    #[error("{}", self.message().english())]
    NeedsClick(Box<StepUpWait>),
    #[error(transparent)]
    NoChanges(#[from] TaskChangeError),
    NotAbandoned(Message),
    NotFound,
    OtherSponsor(Message),
    OwnPartyAccept(Message),
    #[error(transparent)]
    Passage(#[from] TaskPassageError),
    RelayNotAllowed(Message),
    ResultChanged {
        key: String,
        latest: i64,
        given: i64,
    },
    ResultSectionTooLong {
        key: String,
        section: ResultSection,
        actual: usize,
        limit: usize,
    },
    ReviewOpen(Message),
    Taken(Message),
    #[error("{error}")]
    Text {
        field: &'static str,
        error: TaskTextError,
    },
    Validation {
        field: &'static str,
        code: &'static str,
        detail: Message,
    },
    VerifiedItemNotFound,
    VersionChanged(Message),
}

/// Input for starting a standalone task or planning a child task.
#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct NewTask {
    pub title: TaskTitle,
    /// A goal's key or ID in the space; omitted for Unfiled.
    #[builder(default = None)]
    pub goal: Option<String>,
    /// One line saying what a planned task is for.
    #[builder(default = None)]
    pub brief: Option<String>,
    /// The keys or IDs, in the space, of the tasks a planned task is blocked by.
    #[builder(default = Vec::new())]
    pub blocked_by: Vec<String>,
    /// The paths of the Knowledge entries a planned task links.
    #[builder(default = Vec::new())]
    pub knowledge: Vec<String>,
}

impl From<TaskTitle> for NewTask {
    fn from(title: TaskTitle) -> Self {
        Self {
            title,
            goal: None,
            brief: None,
            blocked_by: Vec::new(),
            knowledge: Vec::new(),
        }
    }
}

/// The goal a task serves.
#[derive(Clone, Debug, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct TaskGoal {
    pub id: Uuid,
    pub key: String,
    pub title: String,
}

impl From<&space_goal::Model> for TaskGoal {
    fn from(goal: &space_goal::Model) -> Self {
        Self {
            id: goal.id,
            key: format_key(KeyKind::Goal, goal.number),
            title: goal.title.clone(),
        }
    }
}

/// An active task belonging to the reader's party, with its current space identity.
#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct NamespaceTaskSummary {
    pub space: SpaceIdentity,
    pub summary: TaskSummary,
}

#[derive(Clone, Debug, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct CreatedTask {
    pub parent: Option<ParentTask>,
    pub goal: Option<TaskGoal>,
    #[serde(skip)]
    pub space_id: Uuid,
    pub task_title: String,
    pub key: String,
    pub task_id: Secret<String>,
    pub short_link: Option<String>,
    #[builder(default = Vec::new())]
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub removed: Vec<String>,
    pub claim: Option<super::TaskClaim>,
}

impl CreatedTask {
    /// Reads the newly created task inside its creation transaction when callers need a full write response.
    pub async fn into_task_write(
        self,
        write: &Write<'_>,
        caller: &Caller,
    ) -> Result<TaskWrite, TaskError> {
        let task = readable_task(write.handle(), caller, self.task_id.expose()).await?;
        task_write_response(write, caller, task, self.removed).await
    }
}

#[derive(Clone, Debug, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct ParentTask {
    pub task_id: Secret<String>,
    pub key: String,
    pub short_link: Option<String>,
}

impl ParentTask {
    pub(super) fn from_model(task: &task::Model, settings: &LibrarySettings) -> Self {
        Self {
            task_id: Secret::from(encode_task_id(task.random_id)),
            key: format_key(KeyKind::Task, task.number),
            short_link: short_link(settings, LinkKind::Task, &task.link_token),
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct CheckpointResultAdded {
    pub decisions: Vec<i64>,
    pub verified: Vec<String>,
    pub open: Vec<i64>,
}

#[derive(Clone, Debug, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct CheckpointResult {
    pub result: TaskResult,
    pub added: CheckpointResultAdded,
    pub notes_since: u64,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct CheckpointLack {
    pub section: ResultSection,
    pub name: String,
}

#[derive(Clone, Debug, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct Checkpoint {
    pub id: String,
    pub at: i64,
    pub agent: AgentIdentity,
    #[builder(default = None)]
    #[serde(skip)]
    pub agent_mark: Option<Box<AgentMark>>,
    pub headline: String,
    pub body: Option<String>,
    pub steps: Option<CheckpointSteps>,
    pub chapter: i64,
    #[builder(default = None)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub result: Option<CheckpointResult>,
}

#[derive(Clone, Debug, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct CheckpointAdded {
    pub task_id: Secret<String>,
    pub key: String,
    pub short_link: Option<String>,
    pub title: String,
    pub checkpoint: Checkpoint,
    pub lacks: Vec<CheckpointLack>,
    #[builder(default = None)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub next: Option<String>,
    #[builder(default = Vec::new())]
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub removed: Vec<String>,
    /// Public IDs of source tasks, in first-seen order.
    #[builder(default = Vec::new())]
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub used_task_ids: Vec<String>,
}

#[derive(Clone, Debug, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct LatestCheckpoint {
    pub headline: String,
    pub at: i64,
}

#[derive(Clone, Debug, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct Task {
    pub claim: Option<super::TaskClaim>,
    pub flags: Vec<super::TaskFlag>,
    pub parent: Option<ParentTask>,
    pub goal: Option<TaskGoal>,
    pub agent_name: Option<String>,
    #[builder(default = None)]
    #[serde(skip)]
    pub agent_mark: Option<Box<AgentMark>>,
    pub planner_agent_name: Option<String>,
    #[builder(default = None)]
    #[serde(skip)]
    pub planner_agent_mark: Option<Box<AgentMark>>,
    pub state_changed_agent_name: Option<String>,
    #[builder(default = None)]
    #[serde(skip)]
    pub state_changed_agent_mark: Option<Box<AgentMark>>,
    pub holder_id: Option<String>,
    pub key: String,
    pub task_id: Secret<String>,
    pub short_link: Option<String>,
    pub title: String,
    #[builder(default = None)]
    pub brief: Option<String>,
    /// The tasks this one is blocked by that its reader can read; loaded for single-task reads and exports.
    #[builder(default = Vec::new())]
    pub blocked_by: Vec<TaskLink>,
    /// The tasks this one blocks, under the same rules; at most 100 unless the server sets another number, lowest ID first.
    #[builder(default = Vec::new())]
    pub blocks: Vec<TaskLink>,
    /// Canceled blockers removed from this task; loaded for single-task reads only.
    #[builder(default = Vec::new())]
    pub blockers_removed: Vec<RemovedBlocker>,
    /// The tasks planned under this one that its reader can read, open ones first; loaded for single-task reads.
    #[builder(default = Vec::new())]
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub subtasks: Vec<TaskLink>,
    /// How many more sub-tasks there are than `subtasks` names, such as "and 3 more".
    #[builder(default = None)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub more_subtasks: Option<String>,
    #[builder(default = Vec::new())]
    pub knowledge: Vec<TaskKnowledgeLink>,
    pub state: TaskState,
    pub attempt: i64,
    pub group: Option<TaskGroup>,
    #[builder(default = None)]
    pub review: Option<TaskReviewState>,
    #[builder(default = None)]
    pub review_words: Option<String>,
    #[builder(default = None)]
    pub review_reason: Option<String>,
    #[builder(default = None)]
    pub review_revision: Option<i64>,
    #[builder(default = None)]
    pub review_request: Option<RequestRead<TaskWaitingRequest>>,
    #[builder(default = None)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub waiting_request: Option<RequestRead<TaskWaitingRequest>>,
    #[builder(default = Vec::new())]
    pub verdicts: Vec<TaskVerdict>,
    #[builder(default = None)]
    pub used_by: Option<AgentIdentity>,
    #[builder(default = None)]
    #[serde(skip)]
    pub used_by_mark: Option<Box<AgentMark>>,
    #[builder(default = None)]
    pub return_reason: Option<String>,
    #[builder(default = None)]
    pub return_tag: Option<TaskReturnTag>,
    pub person: String,
    pub person_id: String,
    /// Present only when the task's person has left or was removed from the tenant.
    #[builder(default = false)]
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub person_former: bool,
    pub agent_id: Option<String>,
    pub holder: Option<String>,
    pub state_reason: Option<String>,
    pub state_reason_code: Option<String>,
    pub state_reason_values: Option<serde_json::Value>,
    pub state_changed_by: Option<String>,
    pub state_changed_agent_id: Option<String>,
    pub state_changed_at: i64,
    pub planner: Option<String>,
    pub planner_agent_id: Option<String>,
    pub result: Option<TaskResult>,
    #[builder(default = None)]
    pub stepped_in: Option<super::SteppedIn>,
    pub result_version: i64,
    pub failure: Option<TaskFailure>,
    pub cancel_reason: Option<TaskCancellation>,
    pub side_effects: Option<String>,
    pub created_at: i64,
    pub started_at: Option<i64>,
    pub ended_at: Option<i64>,
    pub last_activity_at: i64,
    pub latest_checkpoint: Option<LatestCheckpoint>,
    /// Every checkpoint of the task, not only the outline page read.
    pub checkpoint_count: u64,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum TaskGoalChange {
    Under(String),
    Unfiled,
}

impl TaskGoalChange {
    pub fn parse(value: &str) -> Self {
        if value == "unfiled" {
            Self::Unfiled
        } else {
            Self::Under(value.to_owned())
        }
    }

    pub fn reference(&self) -> Option<&str> {
        match self {
            Self::Under(reference) => Some(reference.as_str()),
            Self::Unfiled => None,
        }
    }
}

impl From<String> for TaskGoalChange {
    fn from(value: String) -> Self {
        Self::parse(&value)
    }
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct TaskChanges {
    #[builder(default = None)]
    pub title: Option<TaskTitle>,
    #[builder(default = None)]
    pub state: Option<TaskState>,
    #[builder(default = None)]
    pub result: Option<TaskResultInput>,
    #[builder(default = None)]
    pub goal: Option<TaskGoalChange>,
}

#[derive(Clone, Debug, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct TaskOffer {
    pub request_id: String,
    pub key: String,
    pub to: TaskWaitingPerson,
    pub taken: bool,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
/// How the reader can offer the task, subject to their space role.
pub enum TaskOffering {
    ByAgent,
    ByHand,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct TaskRead {
    pub suggestions: Vec<RequestRead<super::Suggestion>>,
    pub waiting_requests: Vec<RequestRead<TaskWaitingRequest>>,
    pub offer: Option<RequestRead<TaskOffer>>,
    #[builder(default = None)]
    pub offering: Option<TaskOffering>,
    /// Rework eligibility on browser reads of a Done task with an agent.
    #[builder(default = None)]
    pub rework: Option<TaskRework>,
    pub space: SpaceIdentity,
    pub task: Task,
    pub outline: Option<Page<Checkpoint>>,
    pub preview: Option<AgentCheckpointPreview>,
    pub files: Vec<AgentFile>,
    pub results: Option<Page<TaskResultVersion>>,
}

#[derive(Clone, Copy, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct TaskRework {
    /// The latest agent has write access and a live sign-in.
    pub agent_active: bool,
    /// The latest sponsor has an active write-capable membership.
    pub sponsor_can_rework: bool,
}

#[derive(Clone, Debug, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct TaskWaitingPerson {
    pub id: String,
    pub name: String,
    #[builder(default = false)]
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub former: bool,
}

#[derive(Clone, Debug, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct TaskWaitingRequest {
    pub id: String,
    pub key: String,
    pub kind: String,
    pub blocking: bool,
    pub waits_on: Option<TaskWaitingPerson>,
    pub asked_at: ApiTime,
    pub short_link: Option<String>,
}

#[derive(Clone, Debug)]
pub struct TaskWrite {
    pub read: TaskRead,
    pub removed: Vec<String>,
    pub say: Option<String>,
    /// Explains why the named reviewer was passed over, omitted on keyed replays.
    pub reviewer_note: Option<String>,
    /// The review request's web address, given with `say`.
    pub address: Option<String>,
    pub review_request: Option<Uuid>,
}

#[derive(Clone, Debug)]
pub enum TaskInclude {
    Outline(PageOptions),
    Preview(CheckpointSize),
    Results(PageOptions),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TaskIncludeRequest {
    Both,
    None,
    Outline,
    Results,
}

impl TaskInclude {
    /// Whether the read is an agent's checkpoint preview, which ignores paging.
    pub fn previews(caller: &Caller, requested: TaskIncludeRequest) -> bool {
        caller.is_agent() && requested == TaskIncludeRequest::Outline
    }
}

#[derive(Debug, Error)]
#[error("{}", self.message().english())]
pub struct TaskChangeError;

impl TaskChangeError {
    pub const FIELD: &str = "body";
    pub const FIELD_CODE: &str = "required";

    /// The field refusal's words.
    pub fn message(&self) -> Message {
        message!(messages, "core-validation-failed-task-change-required")
    }
}

impl TaskChanges {
    pub fn validate(&self) -> Result<(), TaskError> {
        if self.title.is_none()
            && self.state.is_none()
            && self.result.is_none()
            && self.goal.is_none()
        {
            return Err(TaskChangeError.into());
        }
        if matches!(
            self.state,
            Some(TaskState::Done | TaskState::Failed | TaskState::Canceled)
        ) {
            return Err(TaskError::Validation {
                field: "state",
                code: "invalid",
                detail: message!(messages, "core-validation-failed-finish-state"),
            });
        }
        Ok(())
    }
}

impl CreatedTask {
    fn from_model(
        (task, parent, goal): (task::Model, Option<ParentTask>, Option<TaskGoal>),
        settings: &LibrarySettings,
    ) -> Self {
        Self {
            parent,
            goal,
            space_id: task.space_id,
            removed: Vec::new(),
            claim: task.claim_lapses_at.map(|at| super::TaskClaim {
                lapses_at: wire_time(at),
                lapsed: false,
            }),
            short_link: short_link(settings, LinkKind::Task, &task.link_token),
            task_title: task.title,
            key: format_key(KeyKind::Task, task.number),
            task_id: Secret::from(encode_task_id(task.random_id)),
        }
    }
}

impl Task {
    fn from_model(
        (task, person, parent, cancel_of, goal): (
            task::Model,
            String,
            Option<ParentTask>,
            Option<ParentTask>,
            Option<TaskGoal>,
        ),
        settings: &LibrarySettings,
    ) -> Result<Self, DbErr> {
        let claim = task.claim_lapses_at.map(|at| super::TaskClaim {
            lapses_at: wire_time(at),
            lapsed: task.claim_lapsed_at.is_some(),
        });
        let failure = stored_failure(&task, &settings.catalogs);
        let cancel_reason = stored_cancellation(&task, cancel_of)?;
        let (state_reason, state_reason_code, state_reason_values) =
            visible_state_reason(&task, &settings.catalogs, cancel_reason.as_ref());
        let attempt = if task.state == "done" {
            task.result_version
        } else {
            task.result_version + 1
        };
        let state = TaskState::try_from(task.state.as_str())
            .map_err(|_| DbErr::Type("Invalid task state".into()))?;
        let checkpoint_count = u64::try_from(task.checkpoint_count)
            .map_err(|_| DbErr::Type("Negative checkpoint count".into()))?;
        let latest_checkpoint =
            stored_checkpoint(task.latest_checkpoint_headline, task.latest_checkpoint_at);
        Ok(Self::builder()
            .claim(claim)
            .flags(Vec::new())
            .parent(parent)
            .goal(goal)
            .key(format_key(KeyKind::Task, task.number))
            .task_id(Secret::from(encode_task_id(task.random_id)))
            .short_link(short_link(settings, LinkKind::Task, &task.link_token))
            .title(task.title)
            .brief(task.brief)
            .state(state)
            .attempt(attempt)
            .group(None)
            .person(person)
            .person_id(task.person_id.to_string())
            .agent_id(task.agent_id.map(|id| id.to_string()))
            .holder(task.holder.map(|id| id.to_string()))
            .holder_id(task.holder.map(|id| id.to_string()))
            .agent_name(None)
            .planner_agent_name(None)
            .state_changed_agent_name(None)
            .state_reason(state_reason)
            .state_reason_code(state_reason_code)
            .state_reason_values(state_reason_values)
            .state_changed_by(task.state_changed_by.map(|id| id.to_string()))
            .state_changed_agent_id(task.state_changed_agent_id.map(|id| id.to_string()))
            .state_changed_at(wire_time(task.state_changed_at))
            .planner(task.planner_person_id.map(|id| id.to_string()))
            .planner_agent_id(task.planner_agent_id.map(|id| id.to_string()))
            .created_at(wire_time(task.created_at))
            .result(None)
            .result_version(task.result_version)
            .failure(failure)
            .cancel_reason(cancel_reason)
            .side_effects(task.side_effects)
            .started_at(task.started_at.map(wire_time))
            .ended_at(task.ended_at.map(wire_time))
            .last_activity_at(wire_time(task.last_activity_at))
            .latest_checkpoint(latest_checkpoint)
            .checkpoint_count(checkpoint_count)
            .build())
    }
}

fn visible_state_reason(
    task: &task::Model,
    catalogs: &lorebay_messages::Catalogs,
    cancel_reason: Option<&TaskCancellation>,
) -> (Option<String>, Option<String>, Option<serde_json::Value>) {
    let (words, values) = match cancel_reason {
        Some(reason) if reason.code == TaskCancelCode::Duplicate && reason.of.is_none() => {
            (Some("duplicate".to_owned()), Some(serde_json::json!({})))
        }
        _ => (
            StoredReason::task(task).map(|reason| reason.message(catalogs).english()),
            task.state_reason_values.clone(),
        ),
    };
    (words, task.state_reason_code.clone(), values)
}

/// The state reason a read would show this caller, which hides a duplicate of a task they can't read.
pub(super) async fn readable_state_reason(
    (state, caller): (&LibraryState, &Caller),
    handle: OperationHandle<'_>,
    task: &task::Model,
) -> anyhow::Result<Option<String>> {
    let parents = parents_for((state, Some(caller)), handle, from_ref(task)).await?;
    let cancel_of = task.cancel_of.and_then(|id| parents.get(&id).cloned());
    let cancel_reason = stored_cancellation(task, cancel_of)?;
    Ok(visible_state_reason(task, handle.catalogs(), cancel_reason.as_ref()).0)
}

fn stored_checkpoint(
    headline: Option<String>,
    at: Option<DateTimeWithTimeZone>,
) -> Option<LatestCheckpoint> {
    headline.zip(at).map(|(headline, at)| LatestCheckpoint {
        headline,
        at: wire_time(at),
    })
}

fn stored_failure(
    task: &task::Model,
    catalogs: &lorebay_messages::Catalogs,
) -> Option<TaskFailure> {
    (task.state == "failed").then(|| TaskFailure {
        reason: StoredReason::task(task)
            .map(|reason| reason.message(catalogs).english())
            .unwrap_or_default(),
        reason_code: task.state_reason_code.clone(),
        reason_values: task.state_reason_values.clone(),
        source: if task.state_changed_agent_id.is_some() {
            TaskFailureSource::Agent
        } else {
            TaskFailureSource::Rule
        },
        tried: task.failure_tried.clone(),
        needs: task.failure_needs.clone(),
        next: task.failure_next.clone(),
    })
}

fn stored_cancellation(
    task: &task::Model,
    cancel_of: Option<ParentTask>,
) -> Result<Option<TaskCancellation>, DbErr> {
    let (Some(code), Some(words)) = (task.cancel_code.as_deref(), task.cancel_words.as_ref())
    else {
        return Ok(None);
    };
    let code = TaskCancelCode::try_from(code)
        .map_err(|_| DbErr::Type("Invalid task cancel code".into()))?;
    Ok(Some(TaskCancellation {
        code,
        words: words.clone(),
        of: cancel_of,
    }))
}

impl TryFrom<(checkpoint::Model, String)> for Checkpoint {
    type Error = DbErr;

    fn try_from((checkpoint, name): (checkpoint::Model, String)) -> Result<Self, Self::Error> {
        let steps = match (checkpoint.steps_done, checkpoint.steps_of) {
            (None, None) => None,
            (Some(done), Some(of)) => Some(
                CheckpointSteps::try_new(done, of)
                    .map_err(|error| DbErr::Type(error.to_string()))?,
            ),
            _ => return Err(DbErr::Type("Incomplete checkpoint steps".into())),
        };
        Ok(Self::builder()
            .id(checkpoint.id.to_string())
            .at(wire_time(checkpoint.created_at))
            .agent(AgentIdentity {
                id: checkpoint.agent_id.to_string(),
                name,
            })
            .headline(checkpoint.headline)
            .body(checkpoint.body)
            .steps(steps)
            .chapter(checkpoint.chapter)
            .build())
    }
}

impl From<SpaceAccessError> for TaskError {
    fn from(error: SpaceAccessError) -> Self {
        Self::Access(error.into())
    }
}

impl TaskError {
    pub const fn code(&self) -> &'static str {
        match self {
            Self::Access(error) => error.code(),
            Self::AlreadyDecided(_) => "request.already_decided",
            Self::Caller(error) => error.code(),
            Self::Database(_) | Self::Internal(_) => "server.internal",
            Self::Filter(_) | Self::InvalidCursor | Self::InvalidPageSize(_) => {
                "request.invalid_query"
            }
            Self::Goal(super::GoalError::NotJoined(_)) => "goal.not_joined",
            Self::Goal(super::GoalError::StateInvalid(_)) => "goal.state_invalid",
            Self::Goal(super::GoalError::Validation { .. }) => "validation.failed",
            Self::Goal(_) => "server.internal",
            Self::GoalNotInForce(_) => "task.goal_not_in_force",
            Self::NeedsClick(_) => "caller.browser_only",
            Self::NoChanges(_) => "request.invalid_body",
            Self::NotFound => "task.not_found",
            Self::OtherSponsor(_) => "task.other_sponsor",
            Self::OwnPartyAccept(_) => "access.role_not_allowed",
            Self::Passage(error) => error.code(),
            Self::RelayNotAllowed(_) => "request.relay_not_allowed",
            Self::CheckpointNotFound => "checkpoint.not_found",
            Self::VerifiedItemNotFound => "verified_item.not_found",
            Self::ResultChanged { .. } => "task.result_changed",
            Self::ReviewOpen(_) => "task.review_open",
            Self::Taken(_) => "task.taken",
            Self::NotAbandoned(_) => "task.not_abandoned",
            Self::CancelPreview(_) => "validation.failed",
            Self::CheckpointTooLong { .. }
            | Self::ResultSectionTooLong { .. }
            | Self::Text { .. }
            | Self::Validation { .. } => "validation.failed",
            Self::VersionChanged(_) => "request.version_changed",
        }
    }

    /// The refusal's words; none for a failure that answers as a server error.
    pub fn message(&self) -> Message {
        let number = |value: usize| Value::Number(i64::try_from(value).unwrap_or(i64::MAX));
        match self {
            Self::Goal(error) => error.message(),
            Self::Access(error) => error.message(),
            Self::AlreadyDecided(detail)
            | Self::CancelPreview(detail)
            | Self::GoalNotInForce(detail)
            | Self::NotAbandoned(detail)
            | Self::OtherSponsor(detail)
            | Self::OwnPartyAccept(detail)
            | Self::RelayNotAllowed(detail)
            | Self::ReviewOpen(detail)
            | Self::Taken(detail)
            | Self::Validation { detail, .. }
            | Self::VersionChanged(detail) => detail.clone(),
            Self::Caller(error) => error.message(),
            Self::CheckpointNotFound => message!(messages, "checkpoint-not-found"),
            Self::CheckpointTooLong { key, actual, limit } => message!(
                messages,
                "core-validation-failed-checkpoint-too-long",
                task = Value::Text(key.clone()),
                actual = number(*actual),
                limit = number(*limit)
            ),
            Self::Database(_) | Self::Internal(_) => Message::default(),
            Self::Filter(error) => error.message(),
            Self::InvalidCursor => message!(messages, "request-invalid-query-invalid-cursor"),
            Self::InvalidPageSize(error) => error.message(),
            Self::NeedsClick(wait) => wait.detail.clone(),
            Self::NoChanges(error) => error.message(),
            Self::NotFound => message!(messages, "task-not-found"),
            Self::Passage(error) => error.message(),
            Self::ResultChanged { key, latest, given } => message!(
                messages,
                "task-result-changed",
                task = Value::Text(key.clone()),
                latest = Value::Count(*latest),
                given = Value::Count(*given)
            ),
            Self::ResultSectionTooLong {
                key,
                section,
                actual,
                limit,
            } => message!(
                messages,
                "core-validation-failed-result-section-too-long",
                task = Value::Text(key.clone()),
                section = Value::Text(section_key(*section).to_owned()),
                actual = number(*actual),
                limit = number(*limit)
            ),
            Self::Text { error, .. } => error.message(),
            Self::VerifiedItemNotFound => message!(messages, "verified-item-not-found"),
        }
    }
}

fn section_key(section: ResultSection) -> &'static str {
    match section {
        ResultSection::Headline => "headline",
        ResultSection::Deliverables => "deliverables",
        ResultSection::Decisions => "decisions",
        ResultSection::Verified => "verified",
        ResultSection::Open => "open",
        ResultSection::Next => "next",
        ResultSection::Confidence => "confidence",
    }
}

fn section_name(section: ResultSection) -> String {
    message!(
        messages,
        "task-result-section",
        section = Value::Text(section_key(section).to_owned())
    )
    .english()
}

#[derive(Clone, Debug, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct TaskSummary {
    pub claim: Option<super::TaskClaim>,
    pub flags: Vec<super::TaskFlag>,
    pub parent: Option<ParentTask>,
    pub goal: Option<TaskGoal>,
    pub holder_id: Option<String>,
    pub agent_name: Option<String>,
    #[builder(default = None)]
    #[serde(skip)]
    pub agent_mark: Option<Box<AgentMark>>,
    pub planner_agent_name: Option<String>,
    #[builder(default = None)]
    #[serde(skip)]
    pub planner_agent_mark: Option<Box<AgentMark>>,
    pub key: String,
    pub task_id: Secret<String>,
    pub short_link: Option<String>,
    pub title: String,
    pub state: TaskState,
    pub attempt: i64,
    pub group: Option<TaskGroup>,
    #[builder(default = None)]
    pub review: Option<TaskReviewState>,
    #[builder(default = None)]
    pub review_words: Option<String>,
    #[builder(default = None)]
    pub review_reason: Option<String>,
    #[builder(default = None)]
    pub review_revision: Option<i64>,
    #[builder(default = None)]
    pub review_request: Option<RequestRead<TaskWaitingRequest>>,
    #[builder(default = None)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub waiting_request: Option<RequestRead<TaskWaitingRequest>>,
    pub person: String,
    pub person_id: String,
    /// True when the task's person has left or was removed from the tenant.
    #[builder(default = false)]
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub person_former: bool,
    pub agent_id: Option<String>,
    pub holder: Option<String>,
    pub state_reason: Option<String>,
    pub state_reason_code: Option<String>,
    pub state_reason_values: Option<serde_json::Value>,
    pub state_changed_at: i64,
    pub planner: Option<String>,
    pub planner_agent_id: Option<String>,
    pub last_activity_at: i64,
    pub latest_checkpoint: Option<LatestCheckpoint>,
}

impl From<Task> for TaskSummary {
    fn from(task: Task) -> Self {
        Self {
            claim: task.claim,
            flags: task
                .flags
                .into_iter()
                .filter(|flag| flag.kind.shown_in_list())
                .collect(),
            parent: task.parent,
            goal: task.goal,
            agent_name: task.agent_name,
            agent_mark: task.agent_mark,
            planner_agent_name: task.planner_agent_name,
            planner_agent_mark: task.planner_agent_mark,
            key: task.key,
            task_id: task.task_id,
            short_link: task.short_link,
            title: task.title,
            state: task.state,
            attempt: task.attempt,
            group: task.group,
            review: task.review,
            review_words: task.review_words,
            review_reason: task.review_reason,
            review_revision: task.review_revision,
            review_request: task.review_request,
            waiting_request: task.waiting_request,
            person: task.person,
            person_id: task.person_id,
            person_former: task.person_former,
            agent_id: task.agent_id.map(|id| id.to_string()),
            holder_id: task.holder_id,
            holder: task.holder,
            state_reason: task.state_reason,
            state_reason_code: task.state_reason_code,
            state_reason_values: task.state_reason_values,
            state_changed_at: task.state_changed_at,
            planner: task.planner,
            planner_agent_id: task.planner_agent_id.map(|id| id.to_string()),
            last_activity_at: task.last_activity_at,
            latest_checkpoint: task.latest_checkpoint,
        }
    }
}

impl Serialize for NamespaceTaskSummary {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let task = &self.summary;
        let mut row = serializer.serialize_map(None)?;
        row.serialize_entry("space", &self.space)?;
        row.serialize_entry("claim", &task.claim)?;
        row.serialize_entry("flags", &task.flags)?;
        row.serialize_entry("holder_id", &task.holder_id)?;
        row.serialize_entry("agent_name", &task.agent_name)?;
        row.serialize_entry("planner_agent_name", &task.planner_agent_name)?;
        row.serialize_entry("key", &task.key)?;
        row.serialize_entry("task_id", &task.task_id)?;
        row.serialize_entry("short_link", &task.short_link)?;
        row.serialize_entry("parent", &task.parent)?;
        row.serialize_entry("goal", &task.goal)?;
        row.serialize_entry("title", &task.title)?;
        row.serialize_entry("state", &task.state)?;
        row.serialize_entry("attempt", &task.attempt)?;
        row.serialize_entry("review", &task.review)?;
        row.serialize_entry("review_words", &task.review_words)?;
        row.serialize_entry("review_reason", &task.review_reason)?;
        row.serialize_entry("review_revision", &task.review_revision)?;
        row.serialize_entry("review_request", &task.review_request)?;
        if let Some(waiting_request) = &task.waiting_request {
            row.serialize_entry("waiting_request", waiting_request)?;
        }
        row.serialize_entry("person", &task.person)?;
        row.serialize_entry("person_id", &task.person_id)?;
        if task.person_former {
            row.serialize_entry("person_former", &true)?;
        }
        row.serialize_entry("agent_id", &task.agent_id)?;
        row.serialize_entry("holder", &task.holder)?;
        row.serialize_entry("state_reason", &task.state_reason)?;
        row.serialize_entry("state_reason_code", &task.state_reason_code)?;
        row.serialize_entry("state_reason_values", &task.state_reason_values)?;
        row.serialize_entry("planner", &task.planner)?;
        row.serialize_entry("planner_agent_id", &task.planner_agent_id)?;
        row.serialize_entry("last_activity_at", &task.last_activity_at)?;
        row.serialize_entry("latest_checkpoint", &task.latest_checkpoint)?;
        row.end()
    }
}

pub async fn create_task(
    write: &mut Write<'_>,
    caller: &Caller,
    space: &str,
    task: impl Into<NewTask>,
) -> Result<CreatedTask, TaskError> {
    write
        .begin_operation(caller, WriteOperation::StartTask, CallTarget::Space(space))
        .await??;
    caller.agent()?;
    let task = task.into();
    check_started_task(&task)?;
    let content = PlannedContent {
        title: task.title,
        brief: None,
        blockers: Vec::new(),
        knowledge: Vec::new(),
    };
    create_new_task(
        write,
        caller,
        space,
        content,
        TaskCreation::Started(task.goal.as_deref()),
    )
    .await
}

pub async fn plan_task(
    write: &mut Write<'_>,
    caller: &Caller,
    space: &str,
    parent: &str,
    task: impl Into<NewTask>,
) -> Result<CreatedTask, TaskError> {
    write
        .begin_operation(caller, WriteOperation::CreateTask, CallTarget::Space(space))
        .await??;
    caller.agent()?;
    if decode_task_id(parent).is_none() {
        return Err(TaskError::NotFound);
    }
    let task = task.into();
    if task.goal.is_some() {
        return Err(TaskError::Validation {
            field: "goal",
            code: "invalid",
            detail: message!(messages, "core-validation-failed-parent-goal"),
        });
    }
    let most = write.task_settings().links_per_task;
    check_link_counts(&task.blocked_by, &task.knowledge, most)?;
    let blockers = resolve_blockers(write.transaction(), caller, space, &task.blocked_by).await?;
    // The parent and its child's blockers lock together, in ID order.
    let blocker_ids: Vec<_> = blockers.iter().flatten().copied().collect();
    let (mut parent, goal) = check_task_with_goal(
        write.access(),
        caller,
        TaskCheck {
            task_id: parent,
            path_space: Some(space),
            action: TaskAction::PlanChild,
        },
        &blocker_ids,
    )
    .await?;
    super::task_leases::renew(write, caller, &mut parent).await?;
    if parent.state != "working" {
        let waiting = TaskAccessError::Waiting {
            requests: String::new(),
        };
        let context = (write.state(), write.transaction());
        return Err(display_error(context, caller, &parent, waiting)
            .await?
            .into());
    }
    if let Some(goal) = goal.as_ref() {
        let at = (write.transaction(), write.state().settings());
        check_active_goal(at, &caller.tenant_id, goal, GoalUse::Plan).await?;
    }
    let content = PlannedContent {
        title: task.title,
        brief: task.brief,
        blockers,
        knowledge: task.knowledge,
    };
    create_new_task(
        write,
        caller,
        space,
        content,
        TaskCreation::Planned(&parent, goal.as_ref()),
    )
    .await
}

pub async fn add_checkpoint(
    write: &mut Write<'_>,
    caller: &Caller,
    target: TaskTarget<'_>,
    input: NewCheckpoint,
) -> Result<CheckpointAdded, TaskError> {
    write
        .begin_operation(caller, WriteOperation::AddCheckpoint, target.into())
        .await??;
    let agent_id = require_stored_id(caller.agent()?)?;
    let (mut task, goals, locked) = check_checkpoint_task(
        write.access(),
        caller,
        target.check(TaskAction::AppendCheckpoint),
        &input.used,
    )
    .await?;
    let goal = goals.current.as_ref();
    if input.spend.is_some() {
        let ids: Vec<_> = goal.into_iter().map(|row| row.id).collect();
        hold_after_close(write, &ids).await?;
    }
    let uses = if input.used.is_empty() {
        UsedResults::default()
    } else {
        check_live_claim(write, caller, &mut task).await?;
        let goal = goal.ok_or_else(|| GoalError::Validation {
            field: "used".into(),
            detail: message!(
                messages,
                "core-validation-failed-checkpoint-use-requires-goal"
            ),
        })?;
        validate_used_results(
            write.transaction(),
            goal,
            (&input.used, &goals.used_tasks),
            &locked,
            Some(agent_id),
        )
        .await
        .map_err(|error| match error {
            GoalError::NotFound => TaskError::NotFound,
            error => error.into(),
        })?
    };
    super::task_leases::renew(write, caller, &mut task).await?;
    save_checkpoint(write, caller, task, goal, (input, uses, agent_id)).await
}

async fn save_checkpoint(
    write: &mut Write<'_>,
    caller: &Caller,
    task: task::Model,
    goal: Option<&space_goal::Model>,
    (input, uses, agent_id): (NewCheckpoint, UsedResults, Uuid),
) -> Result<CheckpointAdded, TaskError> {
    let key = format_key(KeyKind::Task, task.number);
    let spend = input.spend.clone();
    let transaction = write.transaction();
    let (next_count, chapter) = checkpoint_numbers(task.checkpoint_count)?;
    let mut sanitizer = TextSanitizer::new();
    let limits = &write.state().settings().core.texts;
    let input = clean_checkpoint(input, &key, &mut sanitizer, limits)?;
    let time = checkpoint_time(&task, write.now_millis()?)?;
    let (checkpoint, task, has_result) = save_checkpoint_and_result(
        transaction,
        caller,
        task,
        (
            input,
            &key,
            time,
            next_count,
            chapter,
            &mut sanitizer,
            limits,
        ),
    )
    .await?;
    let source = SpendSource::Checkpoint(checkpoint.id);
    let pending = record_task_spend(write, caller, goal, spend, source).await?;
    let task = if has_result {
        settle_task_requests(write, caller, task, true).await?
    } else {
        task
    };
    finish_task_spend(write, caller, goal, pending).await?;
    let marks = (write.state(), caller);
    let mut added = checkpoint_added(marks, write.handle(), &task, checkpoint.clone()).await?;
    added.removed = sanitizer.into_removals();
    added.used_task_ids = uses.task_ids.into_iter().map(encode_task_id).collect();
    mark_used_results(
        write,
        agent_id,
        &uses.result_ids,
        checkpoint.created_at.to_utc(),
    )
    .await?;
    record_checkpoint_event(write, caller, &task, checkpoint.id, &uses.result_ids);
    Ok(added)
}

fn record_checkpoint_event(
    write: &mut Write<'_>,
    caller: &Caller,
    task: &task::Model,
    checkpoint_id: Uuid,
    used: &[Uuid],
) {
    let mut refs = object_refs("checkpoint", checkpoint_id, Some(task.space_id));
    refs.outermost = Some(object_ref("task", task.id));
    let mut metadata = BTreeMap::new();
    if let Some(goal_id) = task.goal_id.filter(|_| !used.is_empty()) {
        metadata.insert("goal_id".into(), json!(goal_id));
        metadata.insert("used_result_ids".into(), json!(used));
    }
    write.record_metadata(
        WriteOperation::AddCheckpoint,
        &caller.tenant_id,
        vec![refs],
        metadata,
    );
}

async fn save_checkpoint_and_result(
    transaction: &DatabaseTransaction,
    caller: &Caller,
    mut task: task::Model,
    (input, key, time, next_count, chapter, sanitizer, limits): (
        NewCheckpoint,
        &str,
        i64,
        i64,
        i64,
        &mut TextSanitizer,
        &crate::TextSettings,
    ),
) -> Result<(checkpoint::Model, task::Model, bool), TaskError> {
    let headline = String::from(input.headline);
    let checkpoint = CheckpointRepository::builder()
        .connection(transaction)
        .build()
        .insert(checkpoint::ActiveModel {
            id: Set(primary_key()),
            tenant_id: Set(task.tenant_id),
            task_id: Set(task.id),
            agent_id: Set(require_stored_id(caller.agent()?)?),
            headline: Set(headline.clone()),
            body: Set(input.body.map(String::from)),
            steps_done: Set(input.steps.as_ref().map(CheckpointSteps::done)),
            steps_of: Set(input.steps.as_ref().map(CheckpointSteps::of)),
            chapter: Set(chapter),
            created_at: Set(stored_time(time)?),
        })
        .await?;
    let has_result = input.result.is_some();
    if let Some(result) = input.result {
        apply_result(
            transaction,
            caller,
            &mut task,
            result,
            (key, time, sanitizer, limits),
        )
        .await?;
        snapshot_draft(transaction, &task, checkpoint.id).await?;
    }
    let mut active = task.into_active_model();
    active.last_activity_at = Set(stored_time(time)?);
    active.latest_checkpoint_headline = Set(Some(headline));
    active.latest_checkpoint_at = Set(Some(stored_time(time)?));
    active.checkpoint_count = Set(next_count);
    let task = TaskRepository::builder()
        .token_space(caller.token_space())
        .connection(transaction)
        .build()
        .update(active.reset_all())
        .await?;
    Ok((checkpoint, task, has_result))
}

pub async fn change_task(
    write: &mut Write<'_>,
    caller: &Caller,
    target: TaskTarget<'_>,
    changes: TaskChanges,
) -> Result<TaskWrite, TaskError> {
    changes.validate()?;
    write
        .begin_operation(caller, WriteOperation::ChangeTask, target.into())
        .await??;
    let action = change_action(&changes);
    let (mut task, goals) = if let Some(goal) = changes.goal.as_ref() {
        check_file_task(
            write.access(),
            caller,
            target.check(action),
            goal.reference(),
        )
        .await?
    } else {
        let (task, current) =
            check_task_with_goal(write.access(), caller, target.check(action), &[]).await?;
        (task, GoalLocks::builder().current(current).build())
    };
    if action == TaskAction::File {
        super::task_leases::check_live_claim(write, caller, &mut task).await?;
    } else {
        super::task_leases::renew(write, caller, &mut task).await?;
    }
    let has_result = changes.result.is_some();
    let (changed, removed) =
        apply_task_changes(write, caller, (&task, &goals), changes, action).await?;
    if changed == task {
        super::goals::refresh_task_goals(write, from_ref(&task)).await?;
        write.finish_without_record();
        return task_write_response(write, caller, task, removed).await;
    }
    let old_goal = task.goal_id;
    let (task, goal_change) = save_changed_task(write, caller, &task, changed).await?;
    let task = if action == TaskAction::File {
        task
    } else {
        settle_task_requests(write, caller, task, has_result).await?
    };
    let mut refs = object_refs("task", task.id, Some(task.space_id));
    refs.version = (task.result_version > 0).then_some(task.result_version);
    write.record_metadata(
        WriteOperation::ChangeTask,
        &caller.tenant_id,
        vec![refs],
        goal_change,
    );
    super::goals::refresh_goals(
        write,
        &old_goal.into_iter().chain(task.goal_id).collect::<Vec<_>>(),
    )
    .await?;
    task_write_response(write, caller, task, removed).await
}

async fn save_changed_task(
    write: &Write<'_>,
    caller: &Caller,
    before: &task::Model,
    changed: task::Model,
) -> Result<(task::Model, BTreeMap<String, serde_json::Value>), TaskError> {
    let goal_change = if before.goal_id != changed.goal_id {
        BTreeMap::from([
            ("previous_goal_id".into(), serde_json::json!(before.goal_id)),
            ("next_goal_id".into(), serde_json::json!(changed.goal_id)),
        ])
    } else {
        BTreeMap::new()
    };
    let goal_or_group_changed = (before.goal_id, goal_state_group(&before.state)?)
        != (changed.goal_id, goal_state_group(&changed.state)?);
    let saved = TaskRepository::builder()
        .token_space(caller.token_space())
        .connection(write.transaction())
        .build()
        .update(changed.into_active_model().reset_all())
        .await?;
    if goal_or_group_changed {
        let now = stored_time(write.now_millis()?)?;
        record_goal_states(write.transaction(), from_ref(&saved), now).await?;
    }
    Ok((saved, goal_change))
}

const fn change_action(changes: &TaskChanges) -> TaskAction {
    if changes.goal.is_some()
        && changes.title.is_none()
        && changes.state.is_none()
        && changes.result.is_none()
    {
        TaskAction::File
    } else {
        TaskAction::Change
    }
}

async fn apply_task_changes(
    write: &Write<'_>,
    caller: &Caller,
    (task, goals): (&task::Model, &GoalLocks),
    changes: TaskChanges,
    action: TaskAction,
) -> Result<(task::Model, Vec<String>), TaskError> {
    let tx = write.transaction();
    let mut changed = task.clone();
    if let Some(goal_change) = changes.goal.as_ref() {
        apply_goal_change(write, caller, (&mut changed, goals), goal_change, action).await?;
    }
    let rest = TaskChanges {
        goal: None,
        ..changes
    };
    let result = if action == TaskAction::File {
        Ok((changed, Vec::new()))
    } else {
        changed_task(
            tx,
            caller,
            changed,
            rest,
            (write.now_millis()?, &write.state().settings().core.texts),
        )
        .await
    };
    match result {
        Err(TaskError::Access(error @ TaskAccessError::Waiting { .. })) => {
            Err(display_error((write.state(), tx), caller, task, error)
                .await?
                .into())
        }
        result => result,
    }
}

async fn apply_goal_change(
    write: &Write<'_>,
    caller: &Caller,
    (task, goals): (&mut task::Model, &GoalLocks),
    goal_change: &TaskGoalChange,
    action: TaskAction,
) -> Result<(), TaskError> {
    let tx = write.transaction();
    let current_id = task.goal_id;
    let target_id = match goal_change {
        TaskGoalChange::Unfiled => None,
        TaskGoalChange::Under(reference) => {
            let target = match goals.target.as_ref() {
                Some(row) => row,
                None => return Err(missing_goal_error(tx, task.space_id, reference).await?),
            };
            let allowed = read_operation_allowed(
                tx,
                write.state(),
                caller,
                CallTarget::Object(TargetKind::Goal, &target.id.to_string()),
                "get_goal",
            )
            .await?;
            if !allowed {
                return Err(missing_goal_error(tx, task.space_id, reference).await?);
            }
            Some(target.id)
        }
    };
    if action == TaskAction::File && !caller.is_agent() {
        if !matches!(task.state.as_str(), "working" | "waiting" | "done") {
            return Err(TaskAccessError::StateInvalid(task.state.clone()).into());
        }
    } else {
        check_task_changes(task)?;
    }
    if target_id == current_id {
        return Ok(());
    }
    if caller.is_agent() && goals.current.as_ref().is_some_and(|g| g.state != "active") {
        return Err(TaskAccessError::invalid_state(
            task.state.clone(),
            TaskStateHint::GoalInactive,
        )
        .into());
    }
    if let Some(goal) = goals.target.as_ref() {
        let at = (tx, write.state().settings());
        check_active_goal(at, &caller.tenant_id, goal, GoalUse::Change).await?;
    }
    task.goal_id = target_id;
    Ok(())
}

async fn missing_goal_error(
    tx: &DatabaseTransaction,
    space_id: Uuid,
    reference: &str,
) -> Result<TaskError, DbErr> {
    let space_name = SpaceRepository::builder()
        .connection(tx)
        .build()
        .live_by_id(&space_id.to_string())
        .await?
        .map_or_else(String::new, |space| space.name);
    Ok(missing_goal_validation(&space_name, reference))
}

fn missing_goal_validation(space_name: &str, reference: &str) -> TaskError {
    TaskError::Validation {
        field: "goal",
        code: "invalid",
        detail: message!(
            messages,
            "core-validation-failed-goal-missing",
            space = Value::Text(space_name.to_owned()),
            reference = Value::Text(reference.to_owned())
        ),
    }
}

/// Lists active goals in `space_id` to offer after an unfiled task start.
pub async fn goals_to_file_under(
    state: &LibraryState,
    caller: &Caller,
    space_id: &str,
) -> (Vec<TaskGoal>, bool) {
    let query = GoalQuery {
        state: Some("active".to_owned()),
        ..GoalQuery::default()
    };
    let page = PageOptions {
        page_size: state.settings().core.tasks.start_goals_offered,
        cursor: None,
    };
    match list_goals(state, caller, space_id, query, page).await {
        Ok(listed) => (
            listed
                .items
                .into_iter()
                .map(|item| TaskGoal {
                    id: item.id,
                    key: item.key,
                    title: item.title,
                })
                .collect(),
            listed.next_cursor.is_some(),
        ),
        Err(error) => {
            tracing::warn!(%error, space_id, "Could not list active goals for task start");
            (Vec::new(), false)
        }
    }
}

pub(super) async fn task_write_response(
    write: &Write<'_>,
    caller: &Caller,
    task: task::Model,
    removed: Vec<String>,
) -> Result<TaskWrite, TaskError> {
    Ok(TaskWrite {
        reviewer_note: None,
        read: full_task(
            (write.state(), caller, ToolMarks::Fill),
            write.handle(),
            task,
            None,
            (
                write.now_millis()?,
                write.pick_now().await?,
                write.task_settings(),
            ),
        )
        .await?,
        removed,
        say: None,
        address: None,
        review_request: None,
    })
}

pub async fn delete_task(
    write: &mut Write<'_>,
    caller: &Caller,
    target: TaskTarget<'_>,
) -> Result<(), TaskError> {
    write
        .begin_operation(caller, WriteOperation::DeleteTask, target.into())
        .await??;
    caller.person()?;
    let check = target.check(TaskAction::Delete);
    let locked_task = lock_task_pins_and_comments(write, caller, check).await?;
    let task = check_task(write.access(), caller, check).await?;
    if locked_task != Some(task.id) {
        return Err(TaskError::NotFound);
    }
    let deleted_reason = super::request_decide::deleted_offer_reason();
    let offers = end_offers(write, caller, &task, ("task_deleted", &deleted_reason))
        .await
        .map_err(anyhow::Error::from)?;
    let db_at_millis = write.pick_now().await?.timestamp_millis();
    let deletion = RecordDeletion::builder()
        .tenant_id(task.tenant_id)
        .space_id(task.space_id)
        .id(task.id)
        .at_millis(write.now_millis()?)
        .db_at_millis(Some(db_at_millis))
        .target(DeletedRecord::Task)
        .offers(offers)
        .build();
    let mut changed = TaskVerdictRepository::builder()
        .connection(write.transaction())
        .build()
        .tasks_declined_as(task.id)
        .await?;
    changed.retain(|id| *id != task.id && Some(*id) != task.parent_id);
    changed.extend(task.parent_id);
    let deleted = delete_task_source(write.transaction(), write.entitlements(), &deletion).await?;
    write.clear_pending_arrivals_for_task(task.tenant_id, task.id, &deleted.result_requests);
    deletion.record(write).await?;
    let mut refs = object_refs("task", task.id, Some(task.space_id));
    refs.version = (task.result_version > 0).then_some(task.result_version);
    write.record(WriteOperation::DeleteTask, &caller.tenant_id, vec![refs]);
    for id in changed {
        write.record_kind_metadata(
            WriteOperation::DeleteTask,
            crate::TASK_CHANGED,
            &caller.tenant_id,
            (
                vec![object_refs("task", id, Some(task.space_id))],
                Default::default(),
            ),
        );
    }
    for file in deleted.files {
        write.record(
            WriteOperation::DeleteTask,
            &caller.tenant_id,
            vec![agent_file_refs(&file)],
        );
    }
    Ok(())
}

pub(super) async fn replay_task_deletion(
    tx: &DatabaseTransaction,
    entitlements: &dyn Entitlements,
    deletion: &RecordDeletion,
) -> Result<(), TaskError> {
    let task = TaskRepository::builder()
        .connection(tx)
        .build()
        .lock_by_id(&deletion.id.to_string())
        .await?;
    if task.is_some_and(|task| {
        task.tenant_id == deletion.tenant_id && task.space_id == deletion.space_id
    }) {
        let app_at = stored_time(deletion.at_millis)?.to_utc();
        let compare_at = stored_time(deletion.db_at_millis.unwrap_or(deletion.at_millis))?.to_utc();
        replay_end_offers(
            tx,
            (deletion.tenant_id, deletion.id),
            (app_at, compare_at),
            &deletion.offers,
        )
        .await
        .map_err(anyhow::Error::from)?;
        delete_task_source(tx, entitlements, deletion).await?;
    }
    Ok(())
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct DeletedTaskSource {
    files: Vec<agent_file::Model>,
    result_requests: Vec<Uuid>,
}

async fn delete_task_source(
    tx: &DatabaseTransaction,
    entitlements: &dyn Entitlements,
    deletion: &RecordDeletion,
) -> Result<DeletedTaskSource, TaskError> {
    let task_id = deletion.id;
    PinRepository(tx)
        .delete_for_outer((deletion.tenant_id, deletion.space_id), task_id)
        .await?;
    let files_repo = AgentFileRepository::builder().connection(tx).build();
    files_repo.lock_for_task(task_id).await?;
    let file_ids: Vec<Uuid> = files_repo
        .completed(&task_id.to_string())
        .await?
        .into_iter()
        .map(|row| row.id)
        .collect();
    AgentFileReportRepository::builder()
        .connection(tx)
        .build()
        .delete_for_files(deletion.tenant_id, &file_ids)
        .await?;
    delete_results_for_task(tx, task_id, stored_time(deletion.at_millis)?).await?;
    let versions = AgentFileVersionRepository::builder()
        .connection(tx)
        .build()
        .delete_for_task(task_id)
        .await?;
    let files = files_repo
        .delete_task_agent_files(&task_id.to_string())
        .await?;
    let result_requests =
        delete_task_records(tx, deletion.tenant_id, deletion.space_id, task_id).await?;
    cleanup_file_versions(
        tx,
        entitlements,
        &versions,
        PurgeClass::Hour,
        SystemTime::now(),
    )
    .await
    .map_err(anyhow::Error::from)?;
    Ok(DeletedTaskSource::builder()
        .files(files)
        .result_requests(result_requests)
        .build())
}

async fn delete_task_records(
    transaction: &DatabaseTransaction,
    tenant_id: Uuid,
    space_id: Uuid,
    task_id: Uuid,
) -> Result<Vec<Uuid>, TaskError> {
    crate::repository::MemberSuggestionAnchorRepository::builder()
        .connection(transaction)
        .build()
        .delete_for_task(tenant_id, space_id, task_id)
        .await?;
    crate::repository::MemberSuggestionRepository::builder()
        .connection(transaction)
        .build()
        .delete_for_task(tenant_id, space_id, task_id)
        .await?;
    CommentRepository::builder()
        .connection(transaction)
        .build()
        .delete_outer(tenant_id, task_id)
        .await?;
    CommentTargetRepository::builder()
        .connection(transaction)
        .build()
        .delete_outer(tenant_id, task_id)
        .await?;
    CheckpointRepository::builder()
        .connection(transaction)
        .build()
        .delete_for_task(task_id)
        .await?;
    let requests_repo = PersonRequestRepository::builder()
        .connection(transaction)
        .build();
    let result_requests = requests_repo.result_ids_for_task(task_id).await?;
    let arrival_repo = AgentArrivalRepository::builder()
        .connection(transaction)
        .build();
    arrival_repo
        .lock_for_task_and_requests(tenant_id, task_id, &result_requests)
        .await?;
    arrival_repo
        .delete_for_requests(tenant_id, &result_requests)
        .await?;
    RequestAssignmentRepository::builder()
        .connection(transaction)
        .build()
        .delete_for_requests(&result_requests)
        .await?;
    requests_repo.delete_ids(&result_requests).await?;
    requests_repo
        .clear_task_references(tenant_id, task_id)
        .await?;
    arrival_repo
        .clear_or_delete_for_task(tenant_id, task_id)
        .await?;
    TaskRepository::builder()
        .connection(transaction)
        .build()
        .delete(tenant_id, task_id)
        .await?;
    Ok(result_requests)
}

/// Lists the party's working and waiting tasks across spaces the caller can open.
pub async fn list_namespace_tasks(
    state: &LibraryState,
    caller: &Caller,
    options: PageOptions,
) -> Result<Page<NamespaceTaskSummary>, TaskError> {
    options.validate(state.settings().core.pages.largest)?;
    let binding = cursor_binding(
        format!("namespace-tasks:{}", sha256_hex(&caller.tenant_id)),
        1,
        caller,
    );
    let after = namespace_task_position(&options, &binding)?;
    state
        .run_read(caller, LIST_TASKS, CallTarget::None, async |handle| {
            check_active_person(handle, caller).await?;
            let agent_id = caller.agent_id();
            let query = NamespaceTaskQuery::builder()
                .token_space(caller.token_space())
                .tenant_id(caller.tenant_id.as_str())
                .person_id(caller.person_id())
                .agent_id(agent_id)
                .build();
            let spaces = namespace_task_spaces(state, handle, caller, LIST_TASKS, &query).await?;
            let now = state.now_millis()?;
            let db_now = live_database_now(handle.transaction()).await?;
            let snapshot = super::task_snapshot::for_namespace(
                handle.transaction(),
                &query,
                &spaces,
                db_now,
                state.settings().core.tasks.claim_lease,
            )
            .await?;
            let mut records = TaskRepository::builder()
                .connection(handle.transaction())
                .snapshot(Some(snapshot))
                .build()
                .list_namespace(&query, &spaces, after.as_ref(), options.page_size + 1)
                .await?;
            let has_more = records.len() as u64 > options.page_size;
            records.truncate(options.page_size as usize);
            let next_cursor = records.last().filter(|_| has_more).map(|row| {
                encode_keyset(
                    &binding,
                    SortKey::Text(row.last_activity_at.timestamp_micros().to_string()),
                    row.id,
                )
            });
            let mut items = namespace_task_items(
                handle,
                (state, caller),
                records,
                (now, db_now, &state.settings().core.tasks),
            )
            .await?;
            let slots = summary_slots(items.iter_mut().map(|item| &mut item.summary));
            add_agent_marks(state, handle.transaction(), &caller.tenant_id, slots).await?;
            Ok(Page { items, next_cursor })
        })
        .await
}

pub async fn read_task(
    state: &LibraryState,
    caller: &Caller,
    space: &str,
    key: &str,
    include: Option<TaskInclude>,
) -> Result<TaskRead, TaskError> {
    state
        .run_read(
            caller,
            "get_task",
            CallTarget::Space(space),
            async |handle| {
                let task = task_in_space(handle, caller, space, key).await?;
                task_with(handle, (state, caller), task, include).await
            },
        )
        .await
}

/// Reads a task by its ID alone, as `read_task` would; one in no space the caller can read is `NotFound`.
pub async fn read_task_by_id(
    state: &LibraryState,
    caller: &Caller,
    task_id: &str,
    include: Option<TaskInclude>,
) -> Result<TaskRead, TaskError> {
    state
        .run_read(
            caller,
            "get_task",
            CallTarget::Object(TargetKind::Task, task_id),
            async |handle| {
                let task = readable_task(handle, caller, task_id).await?;
                task_with(handle, (state, caller), task, include).await
            },
        )
        .await
}

/// Reads the checkpoint and its current result snapshot for write replay.
pub async fn read_checkpoint(
    state: &LibraryState,
    caller: &Caller,
    task_id: &str,
    checkpoint_id: &str,
) -> Result<CheckpointAdded, TaskError> {
    state
        .run_read(
            caller,
            "get_task",
            CallTarget::Object(TargetKind::Task, task_id),
            async |handle| {
                let task = readable_task(handle, caller, task_id).await?;
                let checkpoint = CheckpointRepository::builder()
                    .connection(handle.transaction())
                    .build()
                    .by_id(&task.id.to_string(), checkpoint_id)
                    .await?
                    .ok_or(TaskError::CheckpointNotFound)?;
                let marks = (state, caller);
                checkpoint_added(marks, handle, &task, checkpoint).await
            },
        )
        .await
}

#[derive(Clone, Copy, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct TaskTarget<'a> {
    pub path_space: Option<&'a str>,
    /// The task's ID, or its key when `path_space` names its space.
    pub task_id: &'a str,
}

impl<'a> TaskTarget<'a> {
    pub(super) fn check(self, action: TaskAction) -> TaskCheck<'a> {
        TaskCheck {
            path_space: self.path_space,
            task_id: self.task_id,
            action,
        }
    }
}

impl<'a> From<TaskTarget<'a>> for CallTarget<'a> {
    fn from(target: TaskTarget<'a>) -> Self {
        target.path_space.map_or(
            CallTarget::Object(TargetKind::Task, target.task_id),
            CallTarget::Space,
        )
    }
}

#[derive(Clone, Copy)]
enum TaskCreation<'a> {
    GoalPlan(&'a space_goal::Model),
    Planned(&'a task::Model, Option<&'a space_goal::Model>),
    Started(Option<&'a str>),
}

impl<'a> TaskCreation<'a> {
    const fn parent(self) -> Option<&'a task::Model> {
        match self {
            Self::Planned(parent, _) => Some(parent),
            Self::GoalPlan(_) | Self::Started(_) => None,
        }
    }

    /// The goal the caller already holds; a started task names its goal instead.
    const fn goal(self) -> Option<&'a space_goal::Model> {
        match self {
            Self::GoalPlan(goal) => Some(goal),
            Self::Planned(_, goal) => goal,
            Self::Started(_) => None,
        }
    }

    const fn is_planned(self) -> bool {
        matches!(self, Self::GoalPlan(_) | Self::Planned(..))
    }

    fn model(
        self,
        caller: &Caller,
        (space_id, goal_id): (Uuid, Option<Uuid>),
        (number, title, link_token): (i64, TaskTitle, String),
        now: i64,
    ) -> Result<task::ActiveModel, TaskError> {
        let planned = self.is_planned();
        let person = require_stored_id(&caller.person_id)?;
        let caller_agent = caller.agent_id();
        let agent = if planned {
            None
        } else {
            Some(require_stored_id(caller.agent()?)?)
        };
        let held = (!planned).then(|| caller.holding_session()).flatten();
        let timestamp = stored_time(now)?;
        let title = String::from(title);
        Ok(task::ActiveModel {
            id: Set(primary_key()),
            tenant_id: Set(require_stored_id(&caller.tenant_id)?),
            space_id: Set(space_id),
            number: Set(number),
            link_token: Set(link_token),
            random_id: Set(random_task_id().map_err(anyhow::Error::from)?),
            person_id: Set(person),
            agent_id: Set(agent),
            holder: Set(agent),
            holding_sign_in_id: Set(held.map(|(id, _)| id)),
            holding_session_key: Set(held.map(|(_, key)| key.to_owned())),
            claimed_at: Set((!planned).then_some(timestamp)),
            goal_id: Set(goal_id),
            parent_id: Set(self.parent().map(|parent| parent.id)),
            planner_person_id: Set(planned.then_some(person)),
            planner_agent_id: Set(planned.then_some(caller_agent).flatten()),
            state_changed_by: Set(Some(person)),
            state_changed_agent_id: Set(caller_agent),
            title_person_id: Set(Some(person)),
            title_agent_id: Set(caller_agent),
            text_folded: Set(fold_letters(&title)),
            title: Set(title),
            state: Set(if planned { "planned" } else { "working" }.to_owned()),
            started_at: Set((!planned).then_some(timestamp)),
            ..blank_task_fields(timestamp)
        })
    }

    const fn operation(self) -> WriteOperation {
        match self {
            Self::GoalPlan(_) => WriteOperation::RevisePlan,
            Self::Planned(_, _) => WriteOperation::CreateTask,
            Self::Started(_) => WriteOperation::StartTask,
        }
    }
}

fn blank_task_fields(timestamp: DateTimeWithTimeZone) -> task::ActiveModel {
    task::ActiveModel {
        claim_lapses_at: Set(None),
        claim_lease_started_at: Set(None),
        claim_lapsed_at: Set(None),
        lapsed_holder: Set(None),
        quiet: Set(false),
        last_holder_write_at: Set(timestamp),
        state_changed_at: Set(timestamp),
        latest_checkpoint_headline: Set(None),
        latest_checkpoint_at: Set(None),
        checkpoint_count: Set(0),
        created_at: Set(timestamp),
        brief: Set(None),
        result_headline: Set(None),
        result_version: Set(0),
        result_revision: Set(0),
        result_changed_at: Set(None),
        failure_tried: Set(None),
        failure_needs: Set(None),
        failure_next: Set(None),
        side_effects: Set(None),
        sponsor_opened_at: Set(None),
        cancel_code: Set(None),
        cancel_words: Set(None),
        cancel_of: Set(None),
        ended_at: Set(None),
        last_activity_at: Set(timestamp),
        ..Default::default()
    }
}

async fn resolve_start_goal(
    (transaction, settings): (&DatabaseTransaction, &crate::LibrarySettings),
    tenant: &str,
    space: &space::Model,
    reference: &str,
) -> Result<space_goal::Model, TaskError> {
    let Some(goal) = GoalRepository::builder()
        .connection(transaction)
        .build()
        .lock_in_space(space.id, reference)
        .await?
    else {
        return Err(missing_goal_validation(&space.name, reference));
    };
    check_active_goal((transaction, settings), tenant, &goal, GoalUse::Start).await?;
    Ok(goal)
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum GoalUse {
    Change,
    Plan,
    Start,
}

async fn check_active_goal(
    (transaction, settings): (&DatabaseTransaction, &crate::LibrarySettings),
    tenant: &str,
    goal: &space_goal::Model,
    usage: GoalUse,
) -> Result<(), TaskError> {
    if goal.state == "active" {
        return Ok(());
    }
    let key = Value::Text(format_key(KeyKind::Goal, goal.number));
    if goal.state == "proposed" {
        let reason = super::goals::proposed_refusal((transaction, settings), goal)
            .await
            .map_err(anyhow::Error::from)?;
        let action = match usage {
            GoalUse::Change => "changed",
            GoalUse::Plan => "planned",
            GoalUse::Start => "started",
        };
        return Err(TaskError::GoalNotInForce(message!(
            messages,
            "task-goal-proposed-refusal",
            action = Value::Text(action.to_owned()),
            reason = Value::Message(reason)
        )));
    }
    let reason = goal
        .drop_reason
        .as_deref()
        .filter(|reason| !reason.is_empty())
        .map(|reason| Value::Text(reason.to_owned()));
    let sentence = match (usage, goal.state.as_str()) {
        (GoalUse::Change, "dropped") => {
            let dropper = goal_actor_name(transaction, tenant, goal.finished_by_person_id).await?;
            goal_change_dropped_message(key, dropper, reason)
        }
        (GoalUse::Change, _) => message!(messages, "task-goal-not-in-force-change", goal = key),
        (_, "dropped") => {
            let action = start_or_plan_action(usage);
            let dropper = goal_actor_name(transaction, tenant, goal.finished_by_person_id).await?;
            goal_dropped_message(action, key, dropper, reason)
        }
        _ => message!(
            messages,
            "task-goal-not-in-force",
            action = start_or_plan_action(usage),
            goal = key
        ),
    };
    Err(TaskError::GoalNotInForce(sentence))
}

fn start_or_plan_action(usage: GoalUse) -> Value {
    let word = if usage == GoalUse::Plan {
        "planned"
    } else {
        "started"
    };
    Value::Text(word.to_owned())
}

fn goal_change_dropped_message(
    goal: Value,
    dropper: GoalDropper,
    reason: Option<Value>,
) -> Message {
    match (dropper, reason) {
        (GoalDropper::Named(name), Some(reason)) => message!(
            messages,
            "task-goal-not-in-force-change-dropped-reason",
            goal = goal,
            dropper = Value::Text(name),
            reason = reason
        ),
        (GoalDropper::Named(name), None) => message!(
            messages,
            "task-goal-not-in-force-change-dropped",
            goal = goal,
            dropper = Value::Text(name)
        ),
        (who, Some(reason)) => message!(
            messages,
            "task-goal-not-in-force-change-dropped-unknown-reason",
            goal = goal,
            who = Value::Text(unknown_dropper(who).to_owned()),
            reason = reason
        ),
        (who, None) => message!(
            messages,
            "task-goal-not-in-force-change-dropped-unknown",
            goal = goal,
            who = Value::Text(unknown_dropper(who).to_owned())
        ),
    }
}

enum GoalDropper {
    FormerMember,
    Named(String),
    Unknown,
}

fn goal_dropped_message(
    action: Value,
    goal: Value,
    dropper: GoalDropper,
    reason: Option<Value>,
) -> Message {
    match (dropper, reason) {
        (GoalDropper::Named(name), Some(reason)) => message!(
            messages,
            "task-goal-not-in-force-dropped-reason",
            action = action,
            goal = goal,
            dropper = Value::Text(name),
            reason = reason
        ),
        (GoalDropper::Named(name), None) => message!(
            messages,
            "task-goal-not-in-force-dropped",
            action = action,
            goal = goal,
            dropper = Value::Text(name)
        ),
        (who, Some(reason)) => message!(
            messages,
            "task-goal-not-in-force-dropped-unknown-reason",
            action = action,
            goal = goal,
            who = Value::Text(unknown_dropper(who).to_owned()),
            reason = reason
        ),
        (who, None) => message!(
            messages,
            "task-goal-not-in-force-dropped-unknown",
            action = action,
            goal = goal,
            who = Value::Text(unknown_dropper(who).to_owned())
        ),
    }
}

fn unknown_dropper(dropper: GoalDropper) -> &'static str {
    match dropper {
        GoalDropper::FormerMember => "former",
        GoalDropper::Unknown | GoalDropper::Named(_) => "person",
    }
}

async fn goal_actor_name(
    tx: &DatabaseTransaction,
    tenant: &str,
    person_id: Option<Uuid>,
) -> Result<GoalDropper, DbErr> {
    let Some(person_id) = person_id else {
        return Ok(GoalDropper::Unknown);
    };
    let names = people_names(tx, tenant, &[person_id.to_string()]).await?;
    Ok(names
        .get(&person_id.to_string())
        .cloned()
        .map_or(GoalDropper::FormerMember, GoalDropper::Named))
}

fn check_started_task(task: &NewTask) -> Result<(), TaskError> {
    let planned_only = [
        ("brief", task.brief.is_some()),
        ("blocked_by", !task.blocked_by.is_empty()),
        ("knowledge", !task.knowledge.is_empty()),
    ];
    match planned_only.into_iter().find(|(_, given)| *given) {
        Some((field, _)) => Err(TaskError::Validation {
            field,
            code: "invalid",
            detail: message!(messages, "core-validation-failed-planned-only"),
        }),
        None => Ok(()),
    }
}

/// What a new task records; only a planned one has more than a title.
struct PlannedContent {
    title: TaskTitle,
    brief: Option<String>,
    /// Already locked rows' IDs, with `None` for a reference that named no task.
    blockers: Vec<Option<Uuid>>,
    knowledge: Vec<String>,
}

/// Creates the Planned tasks of a plan revision that has entered the goal's space, in the given
/// order, with one statement per table.
pub(in crate::domain) async fn create_goal_planned_tasks(
    write: &mut Write<'_>,
    caller: &Caller,
    goal: &space_goal::Model,
    planned: Vec<(TaskTitle, String)>,
) -> Result<Vec<task::Model>, TaskError> {
    if planned.is_empty() {
        return Ok(Vec::new());
    }
    let count = i64::try_from(planned.len()).map_err(anyhow::Error::from)?;
    // Reserve tokens before take_numbers locks space to keep short_link -> space lock order.
    let mut tokens = Vec::with_capacity(planned.len());
    for _ in 0..planned.len() {
        tokens.push(
            reserve_link_token(
                write.transaction(),
                LinkKind::Task,
                write.state().settings().core.short_link_tries,
            )
            .await?,
        );
    }
    let first = SpaceRepository::builder()
        .connection(write.transaction())
        .build()
        .take_numbers(
            &goal.space_id.to_string(),
            space::Column::NextTaskNumber,
            count,
        )
        .await?;
    let now = write.now_millis()?;
    let creation = TaskCreation::GoalPlan(goal);
    let mut models = Vec::with_capacity(planned.len());
    for ((number, (title, brief)), token) in (first..).zip(planned).zip(tokens) {
        let content = (title, Some(brief));
        let (title, brief) = clean_text(
            content,
            number,
            &mut TextSanitizer::new(),
            &write.state().settings().core.texts,
        )?;
        let ids = (goal.space_id, Some(goal.id));
        let mut model = creation.model(caller, ids, (number, title, token), now)?;
        model.brief = Set(brief);
        models.push(model);
    }
    let mut tasks = TaskRepository::builder()
        .token_space(caller.token_space())
        .connection(write.transaction())
        .build()
        .insert_many(models)
        .await?;
    tasks.sort_unstable_by_key(|task| task.number);
    record_goal_states(write.transaction(), &tasks, stored_time(now)?).await?;
    for task in &tasks {
        write.record_kind(
            creation.operation(),
            crate::TASK_PLANNED,
            &caller.tenant_id,
            vec![object_refs("task", task.id, Some(task.space_id))],
        );
    }
    Ok(tasks)
}

async fn create_new_task(
    write: &mut Write<'_>,
    caller: &Caller,
    space: &str,
    content: PlannedContent,
    creation: TaskCreation<'_>,
) -> Result<CreatedTask, TaskError> {
    let authorized = check_space(write.access(), caller, space, WRITE_ROLES).await?;
    let space_id = authorized.space.id;
    let started_goal = match creation {
        TaskCreation::Started(Some(reference)) => Some(
            resolve_start_goal(
                (write.transaction(), write.state().settings()),
                &caller.tenant_id,
                &authorized.space,
                reference,
            )
            .await?,
        ),
        _ => None,
    };
    let goal = creation.goal().or(started_goal.as_ref());
    let reader = (write.state(), caller);
    let links = (&content.blockers[..], &content.knowledge[..]);
    let (blockers, entries) = checked_links(reader, write.transaction(), space_id, links).await?;
    let core = &write.state().settings().core;
    let link_token =
        reserve_link_token(write.transaction(), LinkKind::Task, core.short_link_tries).await?;
    let number = take_task_number(write.transaction(), space_id).await?;
    let mut sanitizer = TextSanitizer::new();
    let text = (content.title, content.brief);
    let (title, brief) = clean_text(text, number, &mut sanitizer, &core.texts)?;
    let now = write.now_millis()?;
    let mut model = creation.model(
        caller,
        (space_id, goal.map(|row| row.id)),
        (number, title, link_token),
        now,
    )?;
    model.brief = Set(brief);
    if matches!(creation, TaskCreation::Started(_)) {
        apply_started_lease(&mut model, now, write.task_settings().claim_lease)?;
    }
    let task = insert_created_task(write, caller, model).await?;
    insert_links(write, &task, (&blockers, &entries)).await?;
    write.record(
        creation.operation(),
        &caller.tenant_id,
        vec![object_refs("task", task.id, Some(space_id))],
    );
    super::goals::refresh_task_goals(write, from_ref(&task)).await?;
    let parent = visible_created_parent(write, caller, creation.parent()).await?;
    let goal = goal.map(TaskGoal::from);
    let mut created = CreatedTask::from_model((task, parent, goal), write.state().settings());
    created.removed = sanitizer.into_removals();
    Ok(created)
}

async fn insert_created_task(
    write: &Write<'_>,
    caller: &Caller,
    model: task::ActiveModel,
) -> Result<task::Model, TaskError> {
    let task = TaskRepository::builder()
        .token_space(caller.token_space())
        .connection(write.transaction())
        .build()
        .insert(model)
        .await?;
    record_goal_states(write.transaction(), from_ref(&task), task.created_at).await?;
    Ok(task)
}

async fn take_task_number(
    transaction: &DatabaseTransaction,
    space_id: Uuid,
) -> Result<i64, TaskError> {
    Ok(SpaceRepository::builder()
        .connection(transaction)
        .build()
        .take_number(&space_id.to_string(), space::Column::NextTaskNumber)
        .await?)
}

fn apply_started_lease(
    model: &mut task::ActiveModel,
    now: i64,
    lease: Duration,
) -> Result<(), TaskError> {
    model.claim_lease_started_at = Set(Some(stored_time(now)?));
    model.claim_lapses_at = Set(Some(stored_time(
        now + i64::try_from(lease.as_millis()).map_err(anyhow::Error::from)?,
    )?));
    Ok(())
}

fn clean_text(
    (title, brief): (TaskTitle, Option<String>),
    number: i64,
    sanitizer: &mut TextSanitizer,
    limits: &crate::TextSettings,
) -> Result<(TaskTitle, Option<String>), TaskError> {
    let title = clean_created_title(title, number, sanitizer, limits.title)?;
    let brief = brief
        .map(|brief| clean_brief(brief, number, sanitizer, limits.brief))
        .transpose()?;
    Ok((title, brief))
}

async fn visible_created_parent(
    write: &Write<'_>,
    caller: &Caller,
    parent: Option<&task::Model>,
) -> Result<Option<ParentTask>, TaskError> {
    match parent {
        Some(parent)
            if can_read_live_task(write.state(), write.handle(), caller, parent).await? =>
        {
            Ok(Some(ParentTask::from_model(
                parent,
                write.state().settings(),
            )))
        }
        _ => Ok(None),
    }
}

fn clean_created_title(
    title: TaskTitle,
    number: i64,
    sanitizer: &mut TextSanitizer,
    limit: usize,
) -> Result<TaskTitle, TaskError> {
    let mut title = String::from(title);
    sanitizer.clean(
        &mut title,
        &format!("{}'s title", format_key(KeyKind::Task, number)),
    );
    crate::check_length(&title, limit).map_err(|length| TaskError::Text {
        field: "title",
        error: TaskTextError::TooLong(length),
    })?;
    TaskTitle::try_from(title).map_err(|error| TaskError::Text {
        field: "title",
        error,
    })
}

async fn changed_task(
    transaction: &DatabaseTransaction,
    caller: &Caller,
    mut task: task::Model,
    changes: TaskChanges,
    (now, limits): (i64, &crate::TextSettings),
) -> Result<(task::Model, Vec<String>), TaskError> {
    check_task_changes(&task)?;
    if let Some(state) = changes.state {
        change_state(&mut task, state, None, caller, now)?;
    }
    let mut sanitizer = TextSanitizer::new();
    let key = format_key(KeyKind::Task, task.number);
    if let Some(title) = changes.title {
        apply_title(
            caller,
            &mut task,
            title,
            (&key, &mut sanitizer, limits.title),
        )?;
    }
    if let Some(result) = changes.result {
        apply_result(
            transaction,
            caller,
            &mut task,
            result,
            (&key, now, &mut sanitizer, limits),
        )
        .await?;
    }
    Ok((task, sanitizer.into_removals()))
}

pub(super) async fn names_for_with_former(
    caller: &Caller,
    handle: OperationHandle<'_>,
    tasks: &[task::Model],
    state_changers: impl Iterator<Item = String>,
) -> anyhow::Result<(HashMap<String, String>, HashSet<String>)> {
    let tenant = &caller.tenant_id;
    let mut ids: Vec<String> = tasks
        .iter()
        .flat_map(|task| {
            [
                Some(task.person_id.to_string()),
                task.planner_person_id.map(|id| id.to_string()),
            ]
        })
        .flatten()
        .chain(state_changers)
        .collect();
    ids.sort_unstable();
    ids.dedup();
    if ids.is_empty() {
        return Ok((HashMap::new(), HashSet::new()));
    }
    let mut names = HashMap::new();
    let mut former = HashSet::new();
    for (id, (name, is_former)) in people_with_former(handle.transaction(), tenant, &ids).await? {
        if is_former {
            former.insert(id.clone());
        }
        names.insert(id, name);
    }
    let mut spaces = tasks.iter().map(|task| task.space_id).collect::<Vec<_>>();
    spaces.sort_unstable();
    spaces.dedup();
    names.extend(
        agent_names_for_caller(handle.transaction(), &spaces, caller)
            .await?
            .into_iter()
            .map(|(id, name)| (id.to_string(), name)),
    );
    Ok((names, former))
}

pub(super) async fn readable_tasks(
    state: &LibraryState,
    tx: &DatabaseTransaction,
    caller: Option<&Caller>,
    tasks: &[task::Model],
) -> anyhow::Result<HashMap<Uuid, ParentTask>> {
    let allowed = readable_live_tasks(state, tx, caller, tasks).await?;
    Ok(tasks
        .iter()
        .filter(|task| allowed.contains(&task.id))
        .map(|task| (task.id, ParentTask::from_model(task, state.settings())))
        .collect())
}

pub(super) async fn parents_for(
    (state, caller): (&LibraryState, Option<&Caller>),
    handle: OperationHandle<'_>,
    tasks: &[task::Model],
) -> anyhow::Result<HashMap<Uuid, ParentTask>> {
    let mut missing: HashSet<Uuid> = tasks
        .iter()
        .flat_map(|task| [task.parent_id, task.cancel_of])
        .flatten()
        .collect();
    if missing.is_empty() {
        return Ok(HashMap::new());
    }
    let mut rows = Vec::new();
    for task in tasks {
        if missing.remove(&task.id) {
            rows.push(task.clone());
        }
    }
    if !missing.is_empty() {
        let ids: Vec<_> = missing.into_iter().collect();
        rows.extend(
            TaskRepository::builder()
                .token_space(caller.and_then(Caller::token_space))
                .connection(handle.transaction())
                .build()
                .by_ids(&ids)
                .await?,
        );
    }
    readable_tasks(state, handle.transaction(), caller, &rows).await
}

pub(super) async fn goals_for(
    handle: OperationHandle<'_>,
    tasks: &[task::Model],
) -> Result<HashMap<Uuid, TaskGoal>, DbErr> {
    Ok(goal_references(&goal_rows_for(handle, tasks).await?))
}

fn goal_references(rows: &[space_goal::Model]) -> HashMap<Uuid, TaskGoal> {
    rows.iter()
        .map(|goal| (goal.id, TaskGoal::from(goal)))
        .collect()
}

async fn goal_rows_for(
    handle: OperationHandle<'_>,
    tasks: &[task::Model],
) -> Result<Vec<space_goal::Model>, DbErr> {
    let mut ids = tasks
        .iter()
        .filter_map(|task| task.goal_id)
        .collect::<Vec<_>>();
    ids.sort_unstable();
    ids.dedup();
    GoalRepository::builder()
        .connection(handle.transaction())
        .build()
        .by_ids(&ids)
        .await
}

fn related_goal(
    id: Option<Uuid>,
    goals: &HashMap<Uuid, TaskGoal>,
) -> Result<Option<TaskGoal>, DbErr> {
    id.map(|id| {
        goals
            .get(&id)
            .cloned()
            .ok_or_else(|| DbErr::Type("Missing task goal identity".into()))
    })
    .transpose()
}

pub(super) fn named_task(
    task: task::Model,
    names: &HashMap<String, String>,
    (now, episodes, timers, settings): (i64, &HoldEpisodes, &TaskSettings, &LibrarySettings),
    grouped: bool,
    (parents, goals): (&HashMap<Uuid, ParentTask>, &HashMap<Uuid, TaskGoal>),
) -> Result<(Task, Option<EffectiveClaim>), TaskError> {
    let name = names
        .get(&task.person_id.to_string())
        .cloned()
        .ok_or_else(|| DbErr::Type("Missing task person name".into()))?;
    let planner = task
        .planner_person_id
        .as_ref()
        .map(|id| {
            names
                .get(&id.to_string())
                .cloned()
                .ok_or_else(|| DbErr::Type("Missing planner person name".into()))
        })
        .transpose()?;
    let parent = task.parent_id.and_then(|id| parents.get(&id).cloned());
    let cancel_of = task.cancel_of.and_then(|id| parents.get(&id).cloned());
    let goal = related_goal(task.goal_id, goals)?;
    let claim = task_claim(&task, now, episodes, timers.lapse)?;
    let task_flags = super::task_leases::flags(&task, (now, timers.stalled_after), episodes, claim);
    let quiet = task.quiet && task.state == "working";
    let mut result = Task::from_model((task, name, parent, cancel_of, goal), settings)?;
    result.flags = task_flags;
    result.claim = claim.map(|claim| super::TaskClaim {
        lapses_at: claim.lapses_at.timestamp_millis(),
        lapsed: claim.is_lapsed,
    });
    result.group = grouped
        .then(|| {
            let shown = timers.done_shown_for;
            TaskGroup::of(result.state, result.state_changed_at, now, shown)
        })
        .flatten();
    if quiet && grouped {
        result.group = Some(TaskGroup::FailedOrQuiet);
    }
    result.planner = planner;
    result.agent_name = result
        .agent_id
        .as_ref()
        .and_then(|id| names.get(id).cloned());
    result.planner_agent_name = result
        .planner_agent_id
        .as_ref()
        .and_then(|id| names.get(id).cloned());
    result.state_changed_agent_name = result
        .state_changed_agent_id
        .as_ref()
        .and_then(|id| names.get(id).cloned());
    result.holder = result
        .holder_id
        .as_ref()
        .and_then(|id| names.get(id).cloned());
    Ok((result, claim))
}

/// `Skip` for an answer that shows no agent, or that fills its marks after adding to the read.
#[derive(Clone, Copy, Eq, PartialEq)]
pub(super) enum ToolMarks {
    Fill,
    Skip,
}

async fn open_result_for_done(
    tx: &DatabaseTransaction,
    task: &task::Model,
) -> Result<Option<space_person_request::Model>, TaskError> {
    if task.state != "done" {
        return Ok(None);
    }
    Ok(PersonRequestRepository::builder()
        .connection(tx)
        .build()
        .open_result_for_task(task.id)
        .await?)
}

pub(super) fn full_task(
    reader: (&LibraryState, &Caller, ToolMarks),
    handle: OperationHandle<'_>,
    task: task::Model,
    checkpoints: Option<Page<Checkpoint>>,
    time: (i64, chrono::DateTime<chrono::Utc>, &TaskSettings),
) -> impl Future<Output = Result<TaskRead, TaskError>> {
    boxed(async move || {
        let mut read = read_full_task(reader, handle, task, checkpoints, time).await?;
        filter_task_files(
            (reader.0, reader.1),
            handle,
            &read.space.id,
            &mut read.files,
            read.task.result.iter_mut(),
        )
        .await?;
        Ok(read)
    })
}

async fn read_full_task(
    (state, caller, marks): (&LibraryState, &Caller, ToolMarks),
    handle: OperationHandle<'_>,
    task: task::Model,
    checkpoints: Option<Page<Checkpoint>>,
    (now, db_now, timers): (i64, chrono::DateTime<chrono::Utc>, &TaskSettings),
) -> Result<TaskRead, TaskError> {
    let tx = handle.transaction();
    let task = load_snapshot_task(tx, task.id, db_now, timers.claim_lease).await?;
    let parents = parents_for((state, Some(caller)), handle, from_ref(&task)).await?;
    let goal_rows = goal_rows_for(handle, from_ref(&task)).await?;
    let goals = goal_references(&goal_rows);
    let (holding, open_result, latest_offer) =
        load_full_task_requests(tx, caller, &task, db_now).await?;
    let refs = FullTaskRequestRefs {
        holding: holding.as_slice(),
        latest_offer: latest_offer.as_ref(),
        open_result: open_result.as_ref(),
    };
    let (names, former) = full_task_names(caller, handle, &task, refs).await?;
    let person_former = former.contains(&task.person_id.to_string());
    let (space, files, silent_flag, result, episodes) = load_full_task_extras(
        (state, caller),
        tx,
        handle,
        &task,
        (now, timers.stalled_after),
    )
    .await?;
    let suggestions = super::suggestions::suggestions_for_task(state, tx, &task).await?;
    let (task_id, planner_id, raw_blockers_removed) = (
        task.id,
        task.planner_person_id,
        task.blockers_removed.clone(),
    );
    let filing = (task.space_id, task_id, task.goal_id);
    let (mut task, claim) = named_task(
        task,
        &names,
        (now, &episodes, timers, state.settings()),
        true,
        (&parents, &goals),
    )?;
    task.person_former = person_former;
    task.result = result;
    task.flags.extend(silent_flag);
    add_task_links_and_review(
        (state, caller),
        handle,
        (filing, planner_id, raw_blockers_removed.as_ref(), &mut task),
        (open_result, &names, &former),
        (db_now, timers.claim_lease),
    )
    .await?;
    let mut read = task_record(task, &names, space, checkpoints, files)?;
    finish_full_task_read(
        (state, caller, marks),
        (handle, task_id, (now, db_now)),
        &mut read,
        (suggestions, latest_offer, goal_rows.first(), claim),
        (holding, (&names, &former)),
    )
    .await?;
    Ok(read)
}

type ReadPeople<'a> = (&'a HashMap<String, String>, &'a HashSet<String>);

type FullTaskLinkTarget<'a> = (
    (Uuid, Uuid, Option<Uuid>),
    Option<Uuid>,
    Option<&'a serde_json::Value>,
    &'a mut Task,
);

async fn finish_full_task_read(
    (state, caller, marks): (&LibraryState, &Caller, ToolMarks),
    (handle, task_id, (now, db_now)): (
        OperationHandle<'_>,
        Uuid,
        (i64, chrono::DateTime<chrono::Utc>),
    ),
    read: &mut TaskRead,
    (suggestions, latest_offer, goal, claim): (
        Vec<super::Suggestion>,
        Option<space_person_request::Model>,
        Option<&space_goal::Model>,
        Option<EffectiveClaim>,
    ),
    (holding, (names, former)): (Vec<space_person_request::Model>, ReadPeople<'_>),
) -> Result<(), TaskError> {
    read.suggestions = suggestions.into_iter().map(RequestRead::Full).collect();
    read.offer = build_task_offer(latest_offer, (names, former))?.map(RequestRead::Full);
    read.offering = task_offering(caller, read, goal, (claim, now));
    complete_read(
        (state, caller, marks),
        (handle, task_id, db_now),
        read,
        (holding, (names, former)),
    )
    .await
}

async fn add_task_links_and_review(
    (state, caller): (&LibraryState, &Caller),
    handle: OperationHandle<'_>,
    (filing, planner_id, raw_blockers_removed, task): FullTaskLinkTarget<'_>,
    (open_result, names, former): (
        Option<space_person_request::Model>,
        &HashMap<String, String>,
        &HashSet<String>,
    ),
    timing: (chrono::DateTime<chrono::Utc>, Duration),
) -> Result<(), TaskError> {
    let tx = handle.transaction();
    let task_id = filing.1;
    add_task_links(
        (state, caller),
        tx,
        (task_id, raw_blockers_removed, task),
        (names, former),
        timing,
    )
    .await?;
    boxed(|| add_plan_flag((tx, caller), task, filing)).await?;
    let review = (open_result, planner_id, (names, former));
    boxed(|| populate_full_task_review(((state, caller), task_id), handle, task, review)).await
}

type FullTaskExtras = (
    SpaceIdentity,
    Vec<AgentFile>,
    Option<TaskFlag>,
    Option<TaskResult>,
    HoldEpisodes,
);

async fn load_full_task_extras(
    (state, caller): (&LibraryState, &Caller),
    tx: &DatabaseTransaction,
    handle: OperationHandle<'_>,
    task: &task::Model,
    silence: (i64, Duration),
) -> Result<FullTaskExtras, TaskError> {
    let space = space_identity(handle, &task.space_id.to_string()).await?;
    let files = completed_agent_files(tx, state.settings(), caller, task).await?;
    let silent_flag = waiting_silent_flag(tx, &caller.tenant_id, task, silence).await?;
    let result = boxed(|| load_single_task_result(tx, (caller, state.settings()), task)).await?;
    let episodes = task_episodes(tx, from_ref(task))
        .await?
        .remove(&task.space_id)
        .unwrap_or_default();
    Ok((space, files, silent_flag, result, episodes))
}

async fn load_full_task_requests(
    tx: &DatabaseTransaction,
    caller: &Caller,
    task: &task::Model,
    db_now: chrono::DateTime<chrono::Utc>,
) -> Result<
    (
        Vec<space_person_request::Model>,
        Option<space_person_request::Model>,
        Option<space_person_request::Model>,
    ),
    TaskError,
> {
    let reopened =
        super::goals::reopened_gates(tx, super::goals::GateScope::Tasks(&[task.id]), db_now)
            .await?;
    let holding = PersonRequestRepository::builder()
        .token_space(caller.token_space())
        .connection(tx)
        .build()
        .effective_open_for_tasks(&[task.id], db_now, &reopened)
        .await?;
    let open_result = open_result_for_done(tx, task).await?;
    let latest = latest_offer(tx, task, db_now).await?;
    Ok((holding, open_result, latest))
}

fn task_offering(
    caller: &Caller,
    read: &TaskRead,
    goal: Option<&space_goal::Model>,
    (claim, now): (Option<EffectiveClaim>, i64),
) -> Option<TaskOffering> {
    if caller.is_agent()
        || read.space.state != "active"
        || read.space.hold.is_some()
        || goal.is_some_and(|goal| goal.state != "active")
    {
        return None;
    }
    let task = &read.task;
    match task.state {
        TaskState::Planned => Some(TaskOffering::ByHand),
        TaskState::Working if task.person_id == caller.person_id() => match claim {
            Some(claim) if claim.grace_ended(now) => None,
            Some(claim) if claim.is_lapsed => Some(TaskOffering::ByHand),
            _ => task.holder_id.as_ref().map(|_| TaskOffering::ByAgent),
        },
        _ => None,
    }
}

async fn load_snapshot_task(
    tx: &DatabaseTransaction,
    task_id: Uuid,
    db_now: chrono::DateTime<chrono::Utc>,
    claim_lease: Duration,
) -> Result<task::Model, TaskError> {
    let snapshot = super::task_snapshot::for_tasks(tx, &[task_id], db_now, claim_lease).await?;
    TaskRepository::builder()
        .connection(tx)
        .snapshot(Some(snapshot))
        .build()
        .by_id(&task_id.to_string())
        .await?
        .ok_or(TaskError::NotFound)
}

async fn add_plan_flag(
    (tx, caller): (&DatabaseTransaction, &Caller),
    task: &mut Task,
    (space_id, task_id, goal_id): (Uuid, Uuid, Option<Uuid>),
) -> Result<(), TaskError> {
    if matches!(task.state, TaskState::Working | TaskState::Waiting)
        && let Some(goal_id) = goal_id
    {
        let not_in_plan = super::goals::not_in_plan_flag((tx, caller), space_id, task_id, goal_id)
            .await
            .map_err(anyhow::Error::from)?;
        task.flags.extend(not_in_plan);
        if let Some(goal) = GoalRepository::builder()
            .connection(tx)
            .build()
            .by_id(&goal_id.to_string())
            .await?
            .filter(|g| g.state == "proposed")
        {
            let owner = goal_actor_name(tx, &caller.tenant_id, Some(goal.owner_person_id)).await?;
            if let GoalDropper::Named(owner) = owner {
                task.flags.push(crate::TaskFlag {
                    kind: crate::TaskFlagKind::NotInForce,
                    words: message!(
                        messages,
                        "task-goal-proposed-flag",
                        goal = Value::Text(format_key(KeyKind::Goal, goal.number)),
                        owner = Value::Text(owner)
                    )
                    .english(),
                });
            }
        }
    }
    Ok(())
}

type PeopleWithFormer<'a> = (&'a HashMap<String, String>, &'a HashSet<String>);

async fn complete_read(
    (state, caller, marks): (&LibraryState, &Caller, ToolMarks),
    (handle, task_id, db_now): (OperationHandle<'_>, Uuid, chrono::DateTime<chrono::Utc>),
    read: &mut TaskRead,
    (holding, people): (Vec<space_person_request::Model>, PeopleWithFormer<'_>),
) -> Result<(), TaskError> {
    let tx = handle.transaction();
    super::task_stepped_in::load_stepped_in(
        (handle, state),
        caller,
        (task_id, &mut read.task),
        &read.suggestions,
        db_now,
    )
    .await?;
    read.waiting_requests = waiting_request_records(holding, people, state.settings())?;
    if let Some(words) = task_request_words((state, tx), caller).await? {
        let slug = &read.space.slug;
        for request in read
            .waiting_requests
            .iter_mut()
            .chain(&mut read.task.review_request)
        {
            conceal_task_request(request, &words, slug);
        }
        if let Some(stepped_in) = &mut read.task.stepped_in {
            for answer in &mut stepped_in.answers {
                if let RequestRead::Full(full) = answer {
                    *answer = waiting_notice((&full.id, Some(slug)), &words, full.status);
                }
            }
        }
        read.offer = read.offer.take().and_then(|offer| match offer {
            RequestRead::Full(offer) if !offer.taken => Some(waiting_notice(
                (&offer.request_id, Some(slug)),
                &words,
                PersonRequestStatus::Pending,
            )),
            _ => None,
        });
    }
    conceal_task_suggestions((state, caller), tx, read).await?;
    if marks == ToolMarks::Fill {
        let slots = read_slots(read);
        add_agent_marks(state, tx, &caller.tenant_id, slots).await?;
    }
    Ok(())
}

async fn conceal_task_suggestions(
    (state, caller): (&LibraryState, &Caller),
    tx: &DatabaseTransaction,
    read: &mut TaskRead,
) -> Result<(), TaskError> {
    if !read.suggestions.is_empty()
        && super::suggestions::is_shared_channel(state, tx, caller).await?
    {
        let address = super::suggestions::task_suggestion_address_for_slug(
            state,
            tx,
            caller,
            &read.space.slug,
            &read.task.key,
        )
        .await?;
        if let Some(stepped_in) = &mut read.task.stepped_in {
            for suggestion in &mut stepped_in.suggestions {
                *suggestion = RequestRead::Waiting {
                    say: super::agent_waiting::generic_suggestion_notice(&address, false),
                    address: address.clone(),
                };
            }
        }
        let task_open = matches!(read.task.state, TaskState::Working | TaskState::Waiting);
        for suggestion in &mut read.suggestions {
            let waiting = task_open
                && matches!(
                    suggestion,
                    RequestRead::Full(item)
                        if !item.receipts.iter().any(|receipt| {
                            matches!(receipt.kind.as_str(), "withdrawn" | "addressed" | "declined")
                        })
                );
            *suggestion = RequestRead::Waiting {
                say: super::agent_waiting::generic_suggestion_notice(&address, waiting),
                address: address.clone(),
            };
        }
    }
    Ok(())
}

async fn populate_full_task_review(
    ((state, caller), task_id): ((&LibraryState, &Caller), Uuid),
    handle: OperationHandle<'_>,
    task: &mut Task,
    (open_result, planner_person_id, people): (
        Option<space_person_request::Model>,
        Option<Uuid>,
        PeopleWithFormer<'_>,
    ),
) -> Result<(), TaskError> {
    if task.result_version <= 0 {
        return Ok(());
    }
    let Some(result_row) = TaskResultRepository::builder()
        .connection(handle.transaction())
        .build()
        .by_task_version(task_id, task.result_version)
        .await?
    else {
        return Ok(());
    };
    if task.state == TaskState::Done {
        populate_done_task_review(
            (state, caller),
            handle,
            task,
            (&result_row, open_result, planner_person_id, people),
        )
        .await?;
    } else if matches!(task.state, TaskState::Working | TaskState::Waiting)
        && result_row.review_state == "changes_requested"
    {
        populate_returned_task_reason(handle, task, result_row.id).await?;
    }
    Ok(())
}

async fn populate_done_task_review(
    (state, caller): (&LibraryState, &Caller),
    handle: OperationHandle<'_>,
    task: &mut Task,
    (result_row, open_result, planner_person_id, people): (
        &space_task_result::Model,
        Option<space_person_request::Model>,
        Option<Uuid>,
        PeopleWithFormer<'_>,
    ),
) -> Result<(), TaskError> {
    let verdict_rows = TaskVerdictRepository::builder()
        .connection(handle.transaction())
        .build()
        .for_results(&[result_row.id])
        .await?;
    let last_accepted = if result_row.version > 1 && result_row.review_state == "unreviewed" {
        TaskResultRepository::builder()
            .connection(handle.transaction())
            .build()
            .last_accepted_versions(&[result_row.task_id])
            .await?
            .remove(&result_row.task_id)
    } else {
        None
    };
    let built = build_task_verdicts(
        (state, Some(caller)),
        (handle.transaction(), &caller.tenant_id),
        VerdictResultMeta {
            task_id: result_row.task_id,
            version: result_row.version,
            agent_id: result_row.agent_id,
            task_key: task.key.clone(),
        },
        &verdict_rows,
    )
    .await?;
    let latest_verdict = built
        .iter()
        .rfind(|verdict| verdict.voided_by.is_none())
        .and_then(|latest| {
            verdict_rows
                .iter()
                .find(|row| row.sequence == latest.sequence)
        });
    task.verdicts = built;
    let used_by = used_by_name(result_row.used_by_agent_id, people.0)?;
    apply_task_review(
        task,
        TaskReviewContext {
            result_row: Some(result_row),
            open_result,
            latest_verdict,
            last_accepted_version: last_accepted,
            used_by,
            settings: state.settings(),
            planner_person_id,
        },
        people,
        true,
    )
    .map_err(Into::into)
}

async fn populate_returned_task_reason(
    handle: OperationHandle<'_>,
    task: &mut Task,
    result_id: Uuid,
) -> Result<(), TaskError> {
    let latest = TaskVerdictRepository::builder()
        .connection(handle.transaction())
        .build()
        .latest_for_result(result_id)
        .await?;
    apply_returned_task_reason(task, latest.as_ref())
}

pub(super) fn apply_returned_task_reason(
    task: &mut Task,
    latest: Option<&space_task_verdict::Model>,
) -> Result<(), TaskError> {
    if let Some(latest) = latest {
        task.return_reason = latest.reason.clone();
        task.return_tag = latest
            .return_tag
            .as_deref()
            .map(TaskReturnTag::try_from)
            .transpose()?;
    }
    Ok(())
}

fn build_task_offer(
    row: Option<space_person_request::Model>,
    (names, former): (&HashMap<String, String>, &HashSet<String>),
) -> Result<Option<TaskOffer>, TaskError> {
    let Some(row) = row else {
        return Ok(None);
    };
    let Some(recipient) = row.waits_on else {
        return Ok(None);
    };
    let id = recipient.to_string();
    let name = names
        .get(&id)
        .cloned()
        .ok_or_else(|| DbErr::Type("Missing offer recipient name".into()))?;
    let key = format_key(
        KeyKind::Request,
        row.number
            .ok_or_else(|| DbErr::Type("Offer request is missing its number".into()))?,
    );
    let is_former = former.contains(&id);
    Ok(Some(TaskOffer {
        request_id: row.id.to_string(),
        key,
        to: TaskWaitingPerson {
            id,
            name,
            former: is_former,
        },
        taken: row.status == "resolved",
    }))
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct FullTaskRequestRefs<'a> {
    holding: &'a [space_person_request::Model],
    latest_offer: Option<&'a space_person_request::Model>,
    open_result: Option<&'a space_person_request::Model>,
}

async fn full_task_names(
    caller: &Caller,
    handle: OperationHandle<'_>,
    task: &task::Model,
    requests: FullTaskRequestRefs<'_>,
) -> Result<(HashMap<String, String>, HashSet<String>), TaskError> {
    let extra = task
        .state_changed_by
        .map(|id| id.to_string())
        .into_iter()
        .chain(
            requests
                .holding
                .iter()
                .filter_map(|row| row.waits_on.map(|id| id.to_string())),
        )
        .chain(
            requests
                .open_result
                .and_then(|row| row.waits_on)
                .map(|id| id.to_string()),
        )
        .chain(
            requests
                .latest_offer
                .and_then(|row| row.waits_on)
                .map(|id| id.to_string()),
        )
        .chain(stored_removed_blocker_person_ids(
            task.blockers_removed.as_ref(),
        )?);
    let (names, former) = names_for_with_former(caller, handle, from_ref(task), extra).await?;
    Ok((names, former))
}

pub(super) fn conceal_task_request(
    request: &mut RequestRead<TaskWaitingRequest>,
    words: &ServerWordsInput,
    slug: &str,
) {
    if let RequestRead::Full(full) = request {
        *request = waiting_notice((&full.id, Some(slug)), words, PersonRequestStatus::Pending);
    }
}

pub(super) fn waiting_request_record(
    row: space_person_request::Model,
    (names, former): (&HashMap<String, String>, &HashSet<String>),
    settings: &LibrarySettings,
) -> Result<RequestRead<TaskWaitingRequest>, DbErr> {
    Ok(RequestRead::Full(TaskWaitingRequest {
        short_link: request_short_link(settings, &row.link_token),
        id: row.id.to_string(),
        key: format_key(
            KeyKind::Request,
            row.number
                .ok_or_else(|| DbErr::Type("Task request is missing its number".into()))?,
        ),
        kind: row.kind,
        blocking: row.blocking,
        waits_on: row
            .waits_on
            .map(|id| {
                let id = id.to_string();
                let name = names
                    .get(&id)
                    .cloned()
                    .ok_or_else(|| DbErr::Type("Missing waiting person name".into()))?;
                let is_former = former.contains(&id);
                Ok::<_, DbErr>(TaskWaitingPerson {
                    id,
                    name,
                    former: is_former,
                })
            })
            .transpose()?,
        asked_at: ApiTime(row.created_at.with_timezone(&chrono::Utc)),
    }))
}

async fn load_single_task_result(
    transaction: &DatabaseTransaction,
    (caller, settings): (&Caller, &LibrarySettings),
    task: &task::Model,
) -> Result<Option<TaskResult>, TaskError> {
    let row = current_result_row(transaction, task).await?;
    let Some(row) = row else {
        return Ok(None);
    };
    let mut hydrated =
        hydrate_task_results(transaction, (caller, settings), task, from_ref(&row), None).await?;
    Ok(hydrated.remove(&row.id))
}

pub(super) async fn current_result_row(
    transaction: &DatabaseTransaction,
    task: &task::Model,
) -> Result<Option<space_task_result::Model>, DbErr> {
    let result_repo = TaskResultRepository::builder()
        .connection(transaction)
        .build();
    for version in current_result_versions(task) {
        if let Some(row) = result_repo.by_task_version(task.id, version).await? {
            return Ok(Some(row));
        }
    }
    Ok(None)
}

pub(super) fn current_result_versions(task: &task::Model) -> impl Iterator<Item = i64> {
    let latest = (task.result_version > 0).then_some(task.result_version);
    match task.state.as_str() {
        "done" => [latest, None],
        "failed" | "canceled" => [Some(0), latest],
        _ => [Some(0), None],
    }
    .into_iter()
    .flatten()
}

fn waiting_request_records(
    rows: Vec<space_person_request::Model>,
    people: (&HashMap<String, String>, &HashSet<String>),
    settings: &LibrarySettings,
) -> Result<Vec<RequestRead<TaskWaitingRequest>>, DbErr> {
    rows.into_iter()
        .map(|row| waiting_request_record(row, people, settings))
        .collect()
}

fn task_record(
    mut task: Task,
    names: &HashMap<String, String>,
    space: SpaceIdentity,
    checkpoints: Option<Page<Checkpoint>>,
    files: Vec<AgentFile>,
) -> Result<TaskRead, TaskError> {
    name_task_state_changer(&mut task, names)?;
    Ok(TaskRead {
        suggestions: Vec::new(),
        waiting_requests: Vec::new(),
        offer: None,
        offering: None,
        rework: None,
        space,
        task,
        outline: checkpoints,
        preview: None,
        files,
        results: None,
    })
}

pub(super) fn name_task_state_changer(
    task: &mut Task,
    names: &HashMap<String, String>,
) -> Result<(), DbErr> {
    task.state_changed_by = task
        .state_changed_by
        .take()
        .map(|id| {
            names
                .get(&id)
                .cloned()
                .ok_or_else(|| DbErr::Type("Missing state changer person name".into()))
        })
        .transpose()?;
    Ok(())
}

pub(super) async fn readable_task(
    handle: OperationHandle<'_>,
    caller: &Caller,
    task_id: &str,
) -> Result<task::Model, TaskError> {
    handle
        .check_live_tenant(&caller.tenant_id)
        .await
        .map_err(SpaceAccessError::from)?;
    let task = resolve_task(handle.transaction(), caller, None, task_id)
        .await
        .map_err(unknown_task_access)?
        .ok_or(TaskError::NotFound)?;
    let space = task.space_id.to_string();
    let access = OperationAccess::Read(handle);
    check_space(access, caller, &space, READ_ROLES)
        .await
        .map_err(unknown_task)?;
    Ok(task)
}

pub(super) async fn task_in_space(
    handle: OperationHandle<'_>,
    caller: &Caller,
    space: &str,
    task: &str,
) -> Result<task::Model, TaskError> {
    let access = OperationAccess::Read(handle);
    let authorized = check_space(access, caller, space, READ_ROLES).await?;
    task_in_resolved_space(handle.transaction(), caller, &authorized.space, task).await
}

pub(super) async fn task_in_resolved_space(
    transaction: &DatabaseTransaction,
    caller: &Caller,
    space: &space::Model,
    task: &str,
) -> Result<task::Model, TaskError> {
    resolve_task(transaction, caller, Some(space), task)
        .await?
        .filter(|found| found.space_id == space.id)
        .ok_or(TaskError::NotFound)
}

async fn completed_agent_files(
    transaction: &DatabaseTransaction,
    settings: &LibrarySettings,
    caller: &Caller,
    task: &task::Model,
) -> Result<Vec<AgentFile>, DbErr> {
    let rows = AgentFileRepository::builder()
        .connection(transaction)
        .build()
        .completed(&task.id.to_string())
        .await?;
    if rows.is_empty() {
        return Ok(Vec::new());
    }
    let names = agent_names_for_caller(transaction, from_ref(&task.space_id), caller).await?;
    let versions = FileVisibility::load(transaction, &rows).await?;
    let people = file_person_names(transaction, &caller.tenant_id, &rows, versions.rows()).await?;
    let turned_down = TurnedDown::load(transaction, &rows).await?;
    let reports = LinkReports::load(transaction, &rows).await?;
    rows.into_iter()
        .filter(|row| versions.visible(row))
        .map(|row| {
            let id = row.id;
            let version = versions.version(id);
            let mut file = AgentFile::from_row(row, version, &names, &people, settings)?;
            turned_down.mark(id, &mut file);
            reports.mark(id, &mut file);
            Ok(file)
        })
        .collect()
}

pub(super) async fn listing_space(
    handle: OperationHandle<'_>,
    caller: &Caller,
    space: &str,
    filters: &TaskFilters,
) -> Result<AuthorizedSpace, TaskError> {
    let roles = if filters.claimable {
        WRITE_ROLES
    } else {
        READ_ROLES
    };
    Ok(check_space(OperationAccess::Read(handle), caller, space, roles).await?)
}

pub(super) async fn filter_goal(
    handle: OperationHandle<'_>,
    space_id: Uuid,
    filters: &TaskFilters,
) -> Result<Option<GoalFilter>, TaskError> {
    let Some(goal) = filters.goal.as_deref() else {
        return Ok(None);
    };
    if goal == "unfiled" {
        return Ok(Some(GoalFilter::Unfiled));
    }
    let found = GoalRepository::builder()
        .connection(handle.transaction())
        .build()
        .by_space_and_number(space_id, goal)
        .await?;
    Ok(Some(
        found.map_or(GoalFilter::None, |row| GoalFilter::Goal(row.id)),
    ))
}

const ALL_RESULT_SECTIONS: [ResultSection; 7] = [
    ResultSection::Headline,
    ResultSection::Deliverables,
    ResultSection::Decisions,
    ResultSection::Verified,
    ResultSection::Open,
    ResultSection::Next,
    ResultSection::Confidence,
];

async fn checkpoint_added(
    (state, caller): (&LibraryState, &Caller),
    handle: OperationHandle<'_>,
    task: &task::Model,
    checkpoint: checkpoint::Model,
) -> Result<CheckpointAdded, TaskError> {
    let transaction = handle.transaction();
    let names = agent_names_for_caller(transaction, from_ref(&task.space_id), caller).await?;
    let cp_id = checkpoint.id;
    let mut checkpoint = named_checkpoint(&names, checkpoint)?;
    let mut snapshots = checkpoint_results(
        transaction,
        (caller, state.settings()),
        task,
        &[&checkpoint],
        Some(&names),
    )
    .await?;
    checkpoint.result = snapshots.remove(&cp_id);
    filter_task_files(
        (state, caller),
        handle,
        &task.space_id.to_string(),
        &mut Vec::new(),
        checkpoint
            .result
            .iter_mut()
            .map(|snapshot| &mut snapshot.result),
    )
    .await?;
    let lacks = checkpoint_lacks(handle, (state, caller), task, checkpoint.result.as_ref()).await?;
    let next =
        super::suggestions::next_unanswered_suggestion(state, transaction, caller, task).await?;
    let slots = vec![checkpoint_slot(&mut checkpoint)];
    add_agent_marks(state, transaction, &caller.tenant_id, slots).await?;
    Ok(CheckpointAdded {
        task_id: Secret::from(encode_task_id(task.random_id)),
        key: format_key(KeyKind::Task, task.number),
        short_link: short_link(state.settings(), LinkKind::Task, &task.link_token),
        title: task.title.clone(),
        checkpoint,
        lacks,
        next,
        removed: Vec::new(),
        used_task_ids: Vec::new(),
    })
}

async fn checkpoint_lacks(
    handle: OperationHandle<'_>,
    (state, caller): (&LibraryState, &Caller),
    task: &task::Model,
    snapshot: Option<&CheckpointResult>,
) -> Result<Vec<CheckpointLack>, TaskError> {
    if let Some(snapshot) = snapshot {
        return Ok(lacks_from_result(&snapshot.result));
    }
    let (transaction, settings) = (handle.transaction(), state.settings());
    let mut current = load_single_task_result(transaction, (caller, settings), task).await?;
    let mut files = if current.is_none() {
        completed_agent_files(transaction, settings, caller, task).await?
    } else {
        Vec::new()
    };
    filter_task_files(
        (state, caller),
        handle,
        &task.space_id.to_string(),
        &mut files,
        current.iter_mut(),
    )
    .await?;
    if let Some(current) = current {
        return Ok(lacks_from_result(&current));
    }
    let has_files = !files.is_empty();
    Ok(ALL_RESULT_SECTIONS
        .into_iter()
        .filter(|section| !(has_files && *section == ResultSection::Deliverables))
        .map(|section| CheckpointLack {
            section,
            name: section_name(section),
        })
        .collect())
}

fn lacks_from_result(result: &TaskResult) -> Vec<CheckpointLack> {
    let mut lacks: Vec<CheckpointLack> = result
        .empty_sections
        .iter()
        .map(|section| CheckpointLack {
            section: *section,
            name: section_name(*section),
        })
        .collect();
    for item in &result.verified {
        if matches!(
            item.outcome,
            VerifiedAgentOutcome::Pass | VerifiedAgentOutcome::Fail
        ) && item.evidence.is_none()
        {
            lacks.push(CheckpointLack {
                section: ResultSection::Verified,
                name: format!("evidence for {}", item.key),
            });
        }
    }
    lacks
}

pub(super) async fn checkpoint_page(
    transaction: &DatabaseTransaction,
    caller: &Caller,
    task: &task::Model,
    (options, largest): (PageOptions, u16),
) -> Result<Page<Checkpoint>, TaskError> {
    options.validate(largest)?;
    let binding = checkpoint_binding(task.space_id, task.number, caller);
    let after = match decode_keyset(
        &binding,
        options.cursor.as_deref(),
        TaskError::InvalidCursor,
    )? {
        Some(position) => match position.sort_key {
            SortKey::Integer(time) if valid_wire_time(time) => Some(time),
            _ => return Err(TaskError::InvalidCursor),
        },
        None => None,
    };
    let records = CheckpointRepository::builder()
        .connection(transaction)
        .build()
        .list(&task.id.to_string(), after, options.page_size + 1)
        .await?;
    let names = agent_names_for_caller(transaction, &[task.space_id], caller).await?;
    checkpoint_records(records, options.page_size, &binding, &names)
}

fn checkpoint_binding(space_id: Uuid, number: i64, caller: &Caller) -> CursorBinding {
    cursor_binding(format!("checkpoints:{space_id}:{number}"), 1, caller)
}

fn checkpoint_records(
    mut records: Vec<checkpoint::Model>,
    page_size: u64,
    binding: &CursorBinding,
    names: &HashMap<uuid::Uuid, String>,
) -> Result<Page<Checkpoint>, TaskError> {
    let has_more = records.len() as u64 > page_size;
    records.truncate(page_size as usize);
    let next_cursor = records.last().filter(|_| has_more).map(|checkpoint| {
        encode_keyset(
            binding,
            SortKey::Integer(wire_time(checkpoint.created_at)),
            checkpoint.id,
        )
    });
    Ok(Page::builder()
        .items(
            records
                .into_iter()
                .map(|row| named_checkpoint(names, row))
                .collect::<Result<Vec<_>, _>>()?,
        )
        .next_cursor(next_cursor)
        .build())
}

pub(super) fn named_checkpoint(
    names: &HashMap<Uuid, String>,
    row: checkpoint::Model,
) -> Result<Checkpoint, DbErr> {
    let name = agent_name(names, row.agent_id)?;
    Checkpoint::try_from((row, name))
}

pub(super) async fn filter_person_id(
    handle: OperationHandle<'_>,
    caller: &Caller,
    filters: &TaskFilters,
) -> Result<Option<Option<String>>, TaskError> {
    let Some(named) = filters.person.as_deref() else {
        return Ok(Some(None));
    };
    let (transaction, tenant) = (handle.transaction(), &caller.tenant_id);
    let person = match Reference::parse(named) {
        Reference::Id(_) => person_by_id(transaction, tenant, named).await,
        // Another UUID form names nothing, so it is never tried as a username.
        Reference::Name(name) if is_id_shaped(name) => return Ok(None),
        Reference::Name(name) => person_by_username(transaction, tenant, name).await,
    }
    .map_err(SpaceAccessError::from)?;
    Ok(person.map(|person| Some(person.id)))
}

pub(super) fn listing_filter<'a>(
    filters: &'a TaskFilters,
    (person_id, goal): (Option<&'a str>, Option<GoalFilter>),
    caller: &'a Caller,
    excluded: Option<&'a SelectStatement>,
) -> Result<TaskListFilter<'a>, TaskError> {
    let own_agent_id = (filters.own && caller.is_agent())
        .then(|| caller.agent())
        .transpose()?;
    Ok(TaskListFilter {
        person_id,
        agent: filters.agent.as_deref(),
        state: filters
            .claimable
            .then_some(TaskState::Planned)
            .or(filters.state)
            .map(TaskState::as_str),
        own_person_id: filters.own.then(|| caller.person_id()),
        own_agent_id,
        keyword: filters.keyword.as_ref().map(TaskKeyword::as_str),
        goal,
        excluded,
    })
}

async fn task_with(
    handle: OperationHandle<'_>,
    (state, caller): (&LibraryState, &Caller),
    task: task::Model,
    include: Option<TaskInclude>,
) -> Result<TaskRead, TaskError> {
    let transaction = handle.transaction();
    let (mut outline, mut preview, mut results) = (None, None, None);
    match include {
        Some(TaskInclude::Outline(options)) => {
            let largest = state.settings().core.pages.largest;
            let page = (options, largest);
            outline = Some(checkpoint_page(transaction, caller, &task, page).await?);
        }
        Some(TaskInclude::Preview(size)) => {
            let limit = state.settings().core.agents.checkpoint_preview;
            preview = Some(checkpoint_preview(transaction, caller, &task, (size, limit)).await?);
        }
        Some(TaskInclude::Results(options)) => {
            results = Some(result_page(handle, (state, caller), &task, options).await?);
        }
        None => {}
    }
    let db_now = live_database_now(transaction).await?;
    let mut read = full_task(
        (state, caller, ToolMarks::Skip),
        handle,
        task,
        outline,
        (state.now_millis()?, db_now, &state.settings().core.tasks),
    )
    .await?;
    read.rework = task_rework((state, caller), transaction, &read).await?;
    read.preview = preview;
    read.results = results;
    filter_task_files(
        (state, caller),
        handle,
        &read.space.id,
        &mut Vec::new(),
        read.results
            .iter_mut()
            .flat_map(|page| &mut page.items)
            .map(|version| &mut version.result),
    )
    .await?;
    let slots = read_slots(&mut read);
    add_agent_marks(state, transaction, &caller.tenant_id, slots).await?;
    Ok(read)
}

async fn task_rework(
    (state, caller): (&LibraryState, &Caller),
    tx: &DatabaseTransaction,
    read: &TaskRead,
) -> Result<Option<TaskRework>, TaskError> {
    let task = &read.task;
    let Some(agent) = task.agent_id.as_deref().filter(|_| {
        !caller.is_agent()
            && caller.channel == Some(ActorChannel::Web)
            && task.state == TaskState::Done
    }) else {
        return Ok(None);
    };
    let agent = require_stored_id(agent)?;
    let sponsor_can_rework =
        !task.person_former && sponsor_can_write(tx, &read.space.id, &task.person_id).await?;
    let sponsor = require_stored_id(&task.person_id)?;
    let agent_active = sponsor_can_rework
        && MemberRepository::builder()
            .connection(tx)
            .build()
            .by_agent(require_stored_id(&read.space.id)?, agent)
            .await?
            .is_some_and(|member| {
                member.state == "active"
                    && member.account_id == sponsor
                    && SpaceRole::try_from(member.role.as_str())
                        .is_ok_and(|role| WRITE_ROLES.contains(&role))
            })
        && state
            .agent_has_live_sign_in(tx, require_stored_id(&caller.tenant_id)?, agent)
            .await?;
    Ok(Some(
        TaskRework::builder()
            .agent_active(agent_active)
            .sponsor_can_rework(sponsor_can_rework)
            .build(),
    ))
}

// A call by task ID names no space, so a space the caller can't see answers as an unknown task.
fn unknown_task(error: SpaceAccessError) -> TaskError {
    match error {
        SpaceAccessError::NotFound => TaskError::NotFound,
        error => error.into(),
    }
}

// A task of another tenant answers as an unknown task, like an unreadable space.
fn unknown_task_access(error: TaskAccessError) -> TaskError {
    match error {
        TaskAccessError::NotFound => TaskError::NotFound,
        error => error.into(),
    }
}

fn namespace_task_position(
    options: &PageOptions,
    binding: &CursorBinding,
) -> Result<Option<NamespaceTaskAfter>, TaskError> {
    decode_keyset(binding, options.cursor.as_deref(), TaskError::InvalidCursor)?
        .map(|position| {
            let time = match position.sort_key {
                SortKey::Integer(time) if valid_wire_time(time) => stored_time(time).ok(),
                SortKey::Text(time) => time.parse().ok().and_then(super::stored::stored_micros),
                _ => None,
            };
            Ok(NamespaceTaskAfter {
                last_activity_at: time.ok_or(TaskError::InvalidCursor)?,
                id: position.id,
            })
        })
        .transpose()
}

pub(super) async fn namespace_task_spaces(
    state: &LibraryState,
    handle: OperationHandle<'_>,
    caller: &Caller,
    operation: &'static str,
    query: &NamespaceTaskQuery<'_>,
) -> Result<Vec<Uuid>, TaskError> {
    let candidates = TaskRepository::builder()
        .token_space(caller.token_space())
        .connection(handle.transaction())
        .build()
        .namespace_spaces(query)
        .await?;
    let mut allowed = Vec::new();
    // Host policy accepts one call target at a time.
    for id in candidates {
        if state
            .allow_caller_policy(
                handle.transaction(),
                &CallContext {
                    caller,
                    operation: operation.into(),
                    target: CallTarget::Space(&id.to_string()),
                    space: None,
                    person_add: None,
                    new_agent: false,
                    host_kind: None,
                },
            )
            .await?
            .is_ok()
        {
            allowed.push(id);
        }
    }
    Ok(allowed)
}

pub(super) async fn waiting_holding_for(
    handle: OperationHandle<'_>,
    records: &[task::Model],
    db_now: chrono::DateTime<chrono::Utc>,
) -> Result<HashMap<Uuid, space_person_request::Model>, TaskError> {
    let waiting_ids: Vec<_> = records
        .iter()
        .filter(|row| row.state == "waiting")
        .map(|row| row.id)
        .collect();
    if waiting_ids.is_empty() {
        return Ok(HashMap::new());
    }
    let reopened = super::goals::reopened_gates(
        handle.transaction(),
        super::goals::GateScope::Tasks(&waiting_ids),
        db_now,
    )
    .await?;
    let mut waiting_holding = HashMap::new();
    for row in PersonRequestRepository::builder()
        .connection(handle.transaction())
        .build()
        .effective_holding(&waiting_ids, db_now, &reopened)
        .await?
    {
        if let Some(task_id) = row.from_task_id {
            waiting_holding.entry(task_id).or_insert(row);
        }
    }
    Ok(waiting_holding)
}

pub(super) async fn open_requests_for_web_tasks(
    handle: OperationHandle<'_>,
    records: &[task::Model],
    db_now: chrono::DateTime<chrono::Utc>,
    prefer_reader: Option<Uuid>,
) -> Result<HashMap<Uuid, space_person_request::Model>, TaskError> {
    let open_ids: Vec<_> = records
        .iter()
        .filter(|row| {
            matches!(
                row.state.as_str(),
                "planned" | "working" | "waiting" | "failed"
            )
        })
        .map(|row| row.id)
        .collect();
    if open_ids.is_empty() {
        return Ok(HashMap::new());
    }
    let reopened = super::goals::reopened_gates(
        handle.transaction(),
        super::goals::GateScope::Tasks(&open_ids),
        db_now,
    )
    .await?;
    let rows = PersonRequestRepository::builder()
        .connection(handle.transaction())
        .build()
        .effective_open_for_tasks_with_waits_on(&open_ids, db_now, &reopened)
        .await?;
    let mut picked: HashMap<Uuid, space_person_request::Model> = HashMap::new();
    for row in rows {
        let Some(task_id) = row.from_task_id else {
            continue;
        };
        let replace = match picked.get(&task_id) {
            None => true,
            Some(current) => web_request_precedes(&row, current, prefer_reader),
        };
        if replace {
            picked.insert(task_id, row);
        }
    }
    Ok(picked)
}

fn web_request_precedes(
    candidate: &space_person_request::Model,
    current: &space_person_request::Model,
    prefer_reader: Option<Uuid>,
) -> bool {
    let is_mine = |row: &space_person_request::Model| {
        prefer_reader.is_some() && row.waits_on == prefer_reader
    };
    let key =
        |row: &space_person_request::Model| (!is_mine(row), !row.blocking, row.created_at, row.id);
    if is_mine(candidate) && is_mine(current) {
        return (candidate.created_at, candidate.id) < (current.created_at, current.id);
    }
    key(candidate) < key(current)
}

pub(super) async fn namespace_task_items(
    handle: OperationHandle<'_>,
    (state, caller): (&LibraryState, &Caller),
    records: Vec<task::Model>,
    (now, db_now, timers): (i64, chrono::DateTime<chrono::Utc>, &TaskSettings),
) -> Result<Vec<NamespaceTaskSummary>, TaskError> {
    if records.is_empty() {
        return Ok(Vec::new());
    }
    let mut ids: Vec<_> = records.iter().map(|row| row.space_id).collect();
    ids.sort_unstable();
    ids.dedup();
    let spaces: HashMap<_, _> = SpaceRepository::builder()
        .connection(handle.transaction())
        .build()
        .identities(&caller.tenant_id, &ids, handle.catalogs())
        .await?;
    let words = task_request_words((state, handle.transaction()), caller).await?;
    let parents = parents_for((state, Some(caller)), handle, &records).await?;
    let goals = goals_for(handle, &records).await?;
    let waiting_holding = waiting_holding_for(handle, &records, db_now).await?;
    let (names, former) = names_for_with_former(
        caller,
        handle,
        &records,
        waiting_holding
            .values()
            .filter_map(|row| row.waits_on.map(|id| id.to_string())),
    )
    .await?;
    let episodes = task_episodes(handle.transaction(), &records).await?;
    let mut blocked = blocked_flags((state, Some(caller)), handle.transaction(), &records).await?;
    let mut context = NamespaceTaskBuild {
        spaces,
        words,
        parents,
        goals,
        waiting_holding,
        names,
        former,
        episodes,
        empty: HoldEpisodes::default(),
        now,
        timers,
        settings: state.settings(),
    };
    records
        .into_iter()
        .map(|row| {
            let id = row.id;
            build_namespace_task_summary(row, &mut context, blocked.remove(&id))
        })
        .collect()
}

struct NamespaceTaskBuild<'a> {
    spaces: HashMap<Uuid, SpaceIdentity>,
    words: Option<ServerWordsInput>,
    parents: HashMap<Uuid, ParentTask>,
    goals: HashMap<Uuid, TaskGoal>,
    waiting_holding: HashMap<Uuid, space_person_request::Model>,
    names: HashMap<String, String>,
    former: HashSet<String>,
    episodes: HashMap<Uuid, HoldEpisodes>,
    empty: HoldEpisodes,
    now: i64,
    timers: &'a TaskSettings,
    settings: &'a LibrarySettings,
}

fn build_namespace_task_summary(
    row: task::Model,
    ctx: &mut NamespaceTaskBuild<'_>,
    blocked: Option<Vec<TaskFlag>>,
) -> Result<NamespaceTaskSummary, TaskError> {
    let id = row.id;
    let space = ctx
        .spaces
        .get(&row.space_id)
        .cloned()
        .ok_or_else(|| anyhow::anyhow!("Space has no current identity"))?;
    let pause = ctx.episodes.get(&row.space_id).unwrap_or(&ctx.empty);
    let (mut task, _) = named_task(
        row,
        &ctx.names,
        (ctx.now, pause, ctx.timers, ctx.settings),
        false,
        (&ctx.parents, &ctx.goals),
    )?;
    if let Some(request) = ctx.waiting_holding.remove(&id) {
        task.waiting_request = Some(waiting_request_record(
            request,
            (&ctx.names, &ctx.former),
            ctx.settings,
        )?);
    }
    if let (Some(words), Some(request)) = (&ctx.words, &mut task.waiting_request) {
        conceal_task_request(request, words, &space.slug);
    }
    task.flags.extend(blocked.into_iter().flatten());
    Ok(NamespaceTaskSummary {
        space,
        summary: TaskSummary::from(task),
    })
}

fn clean_checkpoint(
    input: NewCheckpoint,
    key: &str,
    sanitizer: &mut TextSanitizer,
    limits: &crate::TextSettings,
) -> Result<NewCheckpoint, TaskError> {
    let location = format!("{key}'s checkpoint");
    let input = NewCheckpoint {
        spend: None,
        headline: clean_task_text::<CheckpointHeadline>(
            input.headline.into(),
            &location,
            "headline",
            sanitizer,
            limits.title,
        )?,
        body: input
            .body
            .map(|body| {
                clean_task_text::<CheckpointBody>(
                    body.into(),
                    &location,
                    "body",
                    sanitizer,
                    usize::MAX,
                )
            })
            .transpose()?,
        steps: input.steps,
        result: input.result,
        used: Vec::new(),
    };
    if let Some(body) = &input.body {
        check_checkpoint_body_length(key, body.as_str(), limits.note)?;
    }
    Ok(input)
}

fn checkpoint_time(task: &task::Model, now: i64) -> Result<i64, TaskError> {
    let latest = task
        .latest_checkpoint_at
        .unwrap_or(task.last_activity_at)
        .max(task.last_activity_at);
    Ok(now.max(
        wire_time(latest)
            .checked_add(1)
            .ok_or_else(|| DbErr::Type("Checkpoint times exhausted".into()))?,
    ))
}

fn check_checkpoint_body_length(key: &str, body: &str, limit: usize) -> Result<(), TaskError> {
    let actual = body.chars().count();
    if actual > limit {
        return Err(TaskError::CheckpointTooLong {
            key: key.to_owned(),
            actual,
            limit,
        });
    }
    Ok(())
}

fn check_task_changes(task: &task::Model) -> Result<(), TaskError> {
    if !matches!(task.state.as_str(), "working" | "waiting") {
        return Err(TaskAccessError::StateInvalid(task.state.clone()).into());
    }
    Ok(())
}

pub(super) async fn settle_task_requests(
    write: &mut Write<'_>,
    caller: &Caller,
    task: task::Model,
    has_result: bool,
) -> Result<task::Model, TaskError> {
    if has_result {
        super::request_decide::stale_task_requests(write, caller, &task)
            .await
            .map_err(anyhow::Error::from)?;
    }
    if matches!(task.state.as_str(), "done" | "failed" | "canceled") {
        super::request_decide::withdraw_task_requests(
            write,
            (&caller.tenant_id, Some(caller.person_id())),
            &task,
        )
        .await
        .map_err(anyhow::Error::from)?;
    }
    TaskRepository::builder()
        .token_space(caller.token_space())
        .connection(write.transaction())
        .build()
        .by_id(&task.id.to_string())
        .await?
        .ok_or(TaskError::NotFound)
}

fn checkpoint_numbers(count: i64) -> Result<(i64, i64), DbErr> {
    let next = count
        .checked_add(1)
        .ok_or_else(|| DbErr::Type("Checkpoint count exhausted".into()))?;
    let chapter = next
        .checked_add(1)
        .ok_or_else(|| DbErr::Type("Checkpoint chapters exhausted".into()))?;
    Ok((next, chapter))
}
