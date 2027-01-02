use std::collections::BTreeMap;

use lorebay_http::ApiTime;
use lorebay_messages::{Message, Value as MessageValue, message};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use thiserror::Error;
use typed_builder::TypedBuilder;
use utoipa::ToSchema;
use uuid::Uuid;

use super::TaskState;
use super::comments::PersonRef;
use super::person_request_apply::StepUpWait;
use super::task_result_sections::DecisionInput;
use crate::{CallerError, RequestRead, SpaceAccessError, TenantError, messages};

pub(in crate::domain) use ack::not_me_ack;
pub use ack::{GoalAcknowledgement, ack_goal};
pub use bearings::{
    GoalBearings, GoalDeadEnds, GoalDoneCondition, get_goal_bearings, get_goal_dead_ends,
    get_goal_done_condition,
};
pub use block::{GoalAnswer, GoalBlock, answer_goal, block_goal};
pub(in crate::domain) use change::Draft;
pub(crate) use change::authorize_owner_repeat;
pub(in crate::domain) use change::named_check;
pub(in crate::domain) use change::resolve_check_id;
pub(in crate::domain) use change::text_words as gate_wording;
pub use change::{change_goal, change_goal_gates};
pub(crate) use confirm::authorize_decision_repeat;
pub use confirm::{ConfirmGoalOutcome, GoalConfirm, GoalNotYetAnswer, confirm_goal, not_yet_goal};
pub(in crate::domain) use confirmation::AchievementValues;
pub use confirmation::{achievement_head, achievement_label};
pub(in crate::domain) use confirmation::{
    refresh_goal_request, refresh_goal_request_for_removed_file,
};
pub use decide::{GoalApproval, GoalDecline, approve_goal, decline_goal};
pub(crate) use departure::{
    goal_successor, pass_ineligible_goals, pass_ineligible_goals_with_targets,
    preview_passing_goals, preview_passing_goals_with_targets,
};
pub use edit_review::{EditReview, GoalEditReviewInput, GoalEdits, review_goal_edits};
pub use findings::{
    GoalFileCommit, add_finding, goal_check_id, read_finding, read_finding_or_store,
    start_finding_file,
};
pub(in crate::domain) use findings::{
    complete_goal_file, complete_goal_file_fenced, preflight_goal_file_report, read_finding_in_tx,
    refuse_goal_store_if_pending,
};
pub use finish::{drop_goal, reopen_goal};
pub use health_job::{CHANGE_GOAL_HEALTH_LEASE, ChangeGoalHealthJob, change_goal_health};
pub(in crate::domain) use not_me::not_me_goal;
pub(in crate::domain) use not_me_change::{
    not_me_goal_change, record_reopened_stale, reopen_goal_change,
};
pub(in crate::domain) use not_me_proposal::not_me_goal_proposal;
pub(in crate::domain) use offer::not_me_offer;
pub(crate) use offer::offer_goals_in;
pub use offer::{GoalAccept, GoalOffer, accept_goal, offer_goal};
pub(in crate::domain) use plan::{
    current_plan_pursuer, current_plan_pursuers, left_out_drop_agent, not_in_plan_flag,
};
pub use plan::{read_plan_revision, revise_plan};
pub(in crate::domain) use proposal::{detail as goal_proposal_detail, proposed_refusal};
pub use propose::{
    ProposedGoal, ProposedGoalBudget, ProposedGoalCheck, ProposedGoalGate, TextInput,
    TextInputPart, propose_goal,
};
pub(crate) use propose_change::authorize_change_proposal_repeat;
pub use propose_change::{
    ProposedGoalChange, ProposedGoalCheckChange, ProposedGoalFields, propose_goal_change,
};
pub use pursuit::{
    BoundGoal, PursuitTarget, bind_goal, pursue_goal, read_bound_goal, read_pursuit, release_goal,
};
pub(in crate::domain) use pursuit::{
    Pursuit, end_departed_pursuits, enter as enter_goal_pursuit, latest_pursuit,
    lock_and_authorize_goal, named_agents, refresh_goals, refresh_request_goals,
    refresh_task_goals,
};
pub use read::{get_goal, get_goal_by_id, list_goals, list_namespace_goals};
pub(in crate::domain) use requests::reopen as reopen_goal_request;
pub(in crate::domain) use rounds::{
    UsedResults, lookup_used_tasks, mark_used_results, validate_used_results,
};
pub use rounds::{add_round, read_round};
pub(super) use spend::AMOUNT_PRECISION;
pub use spend::{RecordedSpendReport, SpendInput, add_spend_report, read_spend_report};
pub(in crate::domain) use spend::{SpendSource, finish_task_spend, record_task_spend};
pub use spend_words::amount as spend_amount;
pub use verifying::join_goal;
pub(super) use words::{
    goal_achieved_reason, goal_dropped_reason, goal_returned_reason, plan_dropped_reason,
};
pub use write::set_goal;

pub(in crate::domain) use check_state::{finding_reading, state_words};
pub(in crate::domain) use plan::compute_diff;
pub(in crate::domain) use read::{check_counts, current_checks, summaries_with_updates};
pub(in crate::domain) use revise::revise as revise_goal_request;
pub(in crate::domain) use words::target as check_target;

mod ack;
mod bearings;
mod block;
mod cache;
mod change;
pub(in crate::domain) use change::{draft_at, require_state as require_goal_state};
mod outline;
pub use outline::{
    GoalOutline, GoalOutlineChapter, GoalOutlineContent, GoalOutlineHeader, GoalOutlineInput,
    GoalOutlineObject, GoalOutlineRound, GoalOutlineTasks, GoalOutlineText, GoalOutlineTextChapter,
    GoalOutlineTextInput, get_goal_outline, read_goal_outline_text,
};
mod gates;
pub(in crate::domain) use gates::{
    GateScope, approval_gate, approval_goal, gate_recipient, lock_gate_approval_tasks,
    project_reopened_gates, reopened_gates, reopened_gates_for_rows, request_picks,
    stale_reopened_gate,
};
mod chapters;
mod history;
mod offer;
pub use history::{
    GoalChapterEvent, GoalChapterHeading, GoalHistory, GoalHistoryChapter, GoalHistoryInput,
    get_goal_history,
};
mod change_proposal;
pub(in crate::domain) use change_proposal::drop_line;
mod check_state;
mod confirm;
mod confirmation;
pub(in crate::domain) use confirmation::is_standing_setter;
mod decide;
mod departure;
mod difference;
pub(in crate::domain) use difference::named_lines;
mod draft_serde;
mod edit_review;
mod findings;
mod finish;
mod health;
mod health_inputs;
mod health_job;
mod health_reads;
mod input;
mod not_me;
mod not_me_change;
mod not_me_proposal;
mod periods;
pub(in crate::domain) use periods::hold_after_close;
mod plan;
mod plan_input;
mod proposal;
mod propose;
mod propose_change;
mod pursuit;
mod read;
mod requests;
mod reversing;
mod revise;
mod rounds;
mod standing_reads;
pub use standing_reads::{GoalStanding, GoalStandingCurrent, GoalStandingPeriod};
mod standing;
pub use standing::{GoalStandingInput, make_goal_standing};
mod spend;
mod spend_words;
mod update_reads;
mod verifying;
mod words;
pub(in crate::domain) use update_reads::{load as load_goal_updates, missed_update_notes};
pub(in crate::domain) use words::collect_text_ids;
mod update_notice;
mod update_types;
mod updates;
pub(in crate::domain) use update_notice::goal_updates_due_in;
pub use update_notice::{GoalUpdateDue, goal_updates_due};
pub use update_types::*;
pub use updates::{add_goal_update, read_goal_update};
mod write;

/// The goal returned by a successful set operation.
pub type GoalWrite = Goal;

/// The space containing a goal.
#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct GoalSpace {
    /// The stable identifier of this record.
    #[schema(value_type = String, format = "uuid")]
    pub id: Uuid,
    /// The current path segment of the containing space.
    pub slug: String,
}

/// Attributed words in reading order.
#[derive(Clone, Debug, Deserialize, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct GoalText {
    /// Quoted and inferred passages in their original reading order.
    pub parts: Vec<GoalTextPart>,
}

/// A budget with the person's words.
#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct GoalBudget {
    /// A finite numeric amount in the accompanying unit.
    pub amount: f64,
    /// The unit in which this amount or measurement is expressed, at most 32 characters by default; a server may set another.
    pub unit: String,
    /// The human-readable statement accompanying this record.
    pub words: GoalText,
}

/// A measured target and its baseline.
#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct GoalTarget {
    /// The current display name, or the name of the measured quantity.
    pub name: String,
    /// The unit in which this amount or measurement is expressed, at most 32 characters by default; a server may set another.
    pub unit: String,
    /// Whether a measurement passes at or above, or at or below, the target.
    pub direction: GoalDirection,
    /// The finite starting measurement in the target's unit.
    pub baseline: f64,
    /// The finite numeric threshold and its measurement details, or null.
    pub target: f64,
}

/// An ask-first gate and the person who decides it.
#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct GoalGate {
    /// The stable identifier of this record.
    #[schema(value_type = String, format = "uuid")]
    pub id: Uuid,
    /// The words describing what this check or gate requires.
    pub wording: GoalText,
    /// The person the gate names.
    pub person: PersonRef,
    /// Who decides while the named person can't, or null.
    #[schema(required = true)]
    pub in_place: Option<GoalInPlace>,
    /// Newest approved asks first, capped and filled only by `get_goal`.
    #[builder(default = Vec::new())]
    pub approvals: Vec<RequestRead<GoalGateApproval>>,
    /// Approved asks omitted by the cap; zero outside `get_goal`.
    #[builder(default = 0)]
    pub approvals_more: usize,
}

/// One approved ask under this gate; it authorizes only that ask's action.
#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct GoalGateApproval {
    /// The approved request's ID and key.
    pub request: GoalRequest,
    /// The action the person approved.
    pub action: String,
    /// The values shown with the action when approved.
    pub values: Vec<crate::ApprovalValue>,
    /// The deciding person, retaining their name after departure.
    pub approver: PersonRef,
    /// When the person approved, in RFC 3339 UTC.
    pub when: ApiTime,
    /// The channel on which the approval was recorded.
    pub channel: String,
}

/// Who made this terms version and how.
#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct GoalMade {
    /// The person who supplied or recorded these words or figures.
    pub by: PersonRef,
    /// When the described action occurred, in RFC 3339 UTC.
    pub at: ApiTime,
    /// The channel on which the version was made: web, cli, or chat.
    pub channel: String,
    /// The relayer and quoted reply, or null for a direct action.
    #[schema(required = true)]
    pub relayed: Option<GoalRelayed>,
    /// The attribution of edits before approval, or null.
    #[schema(required = true)]
    pub edited: Option<String>,
    pub taken_back: Option<GoalTakenBack>,
}

/// A reply quoted by its relayer.
#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct GoalRelayed {
    /// The agent who relayed the owner's words.
    pub by: GoalAgent,
    /// The reply quoted by the relaying person.
    pub reply: String,
}

/// The versioned terms of a goal.
#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct GoalTerms {
    /// The terms version, numbered from one.
    pub version: i64,
    /// The outcome the person wants to achieve, at most 2,000 characters by default; a server may set another.
    pub outcome: GoalText,
    /// Limits on how to pursue the outcome, or null when omitted.
    #[schema(required = true)]
    pub constraints: Option<GoalText>,
    /// The checks in their terms order.
    pub checks: Vec<GoalCheck>,
    /// The finite goal's calendar deadline in YYYY-MM-DD.
    #[schema(required = true)]
    pub deadline: Option<String>,
    /// The repeating period of a standing goal, or null for a finite goal.
    #[schema(required = true)]
    pub period: Option<String>,
    /// The update interval; weekly when omitted at creation.
    pub cadence: String,
    /// The allowed amount with its unit and attributed words, or null.
    #[schema(required = true)]
    pub budget: Option<GoalBudget>,
    /// Ask-first conditions and their deciding people.
    pub gates: Vec<GoalGate>,
    /// Who made this terms version, when, and through which channel.
    pub made: GoalMade,
}

/// A check at the selected terms version.
#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct GoalCheck {
    /// The stable identifier of this record.
    #[schema(value_type = String, format = "uuid")]
    pub id: Uuid,
    /// The space-local G key or goal-local C key.
    pub key: String,
    /// The words describing what this check or gate requires.
    pub wording: GoalText,
    /// The terms version at which these check requirements were last set.
    pub wording_version: i64,
    /// The required evidence; null asks for a link or a note.
    #[schema(required = true)]
    pub evidence_needed: Option<GoalText>,
    /// The contract kind of this record.
    pub kind: GoalCheckKind,
    /// The finite numeric threshold and its measurement details, or null.
    #[schema(required = true)]
    pub target: Option<GoalTarget>,
    /// A judgment check's named decider, or null on other checks.
    #[schema(required = true)]
    pub decider: Option<GoalDecider>,
    /// The lifecycle or evidence state of this record.
    pub state: String,
    /// The check's state in words; Not checked before any finding.
    pub state_line: String,
    /// The ID of the finding in `findings` that sets `state`; null when not checked.
    #[schema(value_type = Option<String>, format = "uuid", required = true)]
    pub state_finding: Option<Uuid>,
    /// The pass cleared by a requirements change, or null.
    #[schema(required = true)]
    pub reset: Option<String>,
    /// The check's recent evidence, newest first, then the finding that sets its state when older.
    pub findings: Vec<GoalFinding>,
}

/// Evidence recorded against one wording version.
#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct GoalFinding {
    /// The stable identifier of this record.
    #[schema(value_type = String, format = "uuid")]
    pub id: Uuid,
    /// The stable identifier of the goal this finding concerns.
    #[schema(value_type = String, format = "uuid")]
    pub goal: Uuid,
    /// The stable identifier of the check this finding concerns.
    #[schema(value_type = String, format = "uuid")]
    pub check: Uuid,
    /// The terms version at which these check requirements were last set.
    pub wording_version: i64,
    /// The attributed author of the finding, with its sponsor where applicable.
    pub source: GoalFindingSource,
    /// Whether the finding was independent when recorded.
    pub independent: bool,
    /// The finding's pass or failure.
    pub verdict: String,
    /// A measured value and whether it meets the target, or null.
    #[schema(required = true)]
    pub reading: Option<GoalReading>,
    /// Whether this finding counts toward the check's current state.
    pub sets_state: bool,
    /// The attached link, note or file and its attribution, or null.
    #[schema(required = true)]
    pub evidence: Option<GoalEvidence>,
    /// When this evidence was recorded, in RFC 3339 UTC.
    pub recorded_at: ApiTime,
    /// The display line, or the line for the whole run when this ends a run of failures.
    pub words: String,
}

/// A judgment check's named decider.
#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct GoalDecider {
    /// The stable identifier of the named person.
    #[schema(value_type = String, format = "uuid")]
    pub id: Uuid,
    /// The named person's current display name.
    pub name: String,
    /// Who decides while the named person can't, or null.
    #[schema(required = true)]
    pub in_place: Option<GoalInPlace>,
}

/// Who decides a judgment check or gate in its named person's place.
#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct GoalInPlace {
    /// The person deciding now.
    pub by: PersonRef,
    /// Who decides and why.
    pub words: String,
}

/// What one author records on a check: a verdict, or a reading on a target check.
#[derive(Clone, Debug, Default, Deserialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct NewFinding {
    /// A pass or a fail, on a pass/fail or judgment check.
    #[builder(default = None)]
    pub verdict: Option<GoalVerdict>,
    /// A measurement, on a target check.
    #[builder(default = None)]
    pub reading: Option<NewGoalReading>,
    /// An `http` or `https` link of at most 2,048 bytes by default; a server may set another.
    #[builder(default = None)]
    pub evidence: Option<String>,
    /// From a person only; at most 2,000 characters by default, and a server may set another.
    #[builder(default = None)]
    pub note: Option<String>,
    /// The terms version the author read; required from a person.
    #[builder(default = None)]
    pub wording_version: Option<i64>,
}

/// A measurement in the check's own unit.
#[derive(Clone, Debug, Deserialize, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
#[serde(deny_unknown_fields)]
pub struct NewGoalReading {
    /// A finite number.
    #[builder(default = None)]
    pub value: Option<f64>,
    /// The check's unit, at most 32 characters by default; a server may set another; nothing is converted.
    #[builder(default = None)]
    pub unit: Option<String>,
}

/// A recorded finding with its check as it stands now.
#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct RecordedFinding {
    /// The namespace ID, included on file-attached finding responses so slug callers can keep it.
    #[schema(value_type = Option<String>, format = "uuid")]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[builder(default = None)]
    pub namespace_id: Option<Uuid>,
    /// The space ID, included on file-attached finding responses so slug callers can keep it.
    #[schema(value_type = Option<String>, format = "uuid")]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[builder(default = None)]
    pub space_id: Option<Uuid>,
    /// The finding as recorded.
    pub finding: GoalFinding,
    /// The check as it stands now.
    pub check: GoalCheck,
    /// What the finding means, in a sentence for this caller.
    pub say: String,
    /// The next step for the current pursuer, when a suggestion needs reading back.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[builder(default = None)]
    pub next: Option<String>,
}

/// One round recorded by the agent pursuing a goal.
#[derive(Clone, Debug, Default, Deserialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct NewRound {
    /// Optional cumulative spending on this goal.
    #[builder(default = None)]
    #[serde(default)]
    pub spend: Option<SpendInput>,
    /// One line on what this round did, at most 200 characters by default; a server may set another.
    pub headline: String,
    /// Optional one-line read-back of the goal's plan after a handover.
    #[builder(default = None)]
    #[serde(default)]
    pub plan_read_back: Option<String>,
    /// Decisions made during this round.
    #[builder(default = Vec::new())]
    #[serde(default)]
    pub decisions: Vec<DecisionInput>,
    /// Facts or evidence found during this round.
    #[builder(default = Vec::new())]
    #[serde(default)]
    pub found: Vec<NewRoundFound>,
    /// Findings on the goal's checks recorded in this round.
    #[builder(default = Vec::new())]
    #[serde(default)]
    pub findings: Vec<NewRoundFinding>,
    /// Planned tasks' results used during this round.
    #[builder(default = Vec::new())]
    #[serde(default)]
    pub used: Vec<NewRoundUsed>,
    /// Goal suggestions read back in one line during this round.
    #[builder(default = Vec::new())]
    #[serde(default)]
    pub read_backs: Vec<NewRoundReadBack>,
}

/// One suggestion read-back inside a round.
#[derive(Clone, Debug, Default, Deserialize, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
#[serde(deny_unknown_fields)]
pub struct NewRoundReadBack {
    /// Suggestion key or ID (MCP takes the suggestion ID).
    pub suggestion: String,
    /// One-line restatement of what the suggestion asks for.
    #[serde(rename = "as")]
    pub as_line: String,
}

/// Something found during a round, with an optional evidence link.
#[derive(Clone, Debug, Default, Deserialize, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct NewRoundFound {
    /// What was found.
    pub words: String,
    /// Optional `http` or `https` link of at most 2,048 bytes by default; a server may set another.
    #[builder(default = None)]
    #[serde(default)]
    pub evidence_link: Option<String>,
}

/// One check finding inside a round.
#[derive(Clone, Debug, Default, Deserialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct NewRoundFinding {
    /// Check key or ID on the goal.
    pub check: String,
    /// Finding details for the check.
    #[serde(flatten)]
    pub finding: NewFinding,
}

/// One planned task result version used during a round or checkpoint.
#[derive(Clone, Debug, Default, Deserialize, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct NewRoundUsed {
    /// Task key or public task ID.
    pub task: String,
    /// Result version number, 1 or more.
    pub version: i64,
}

/// The recorded round and any findings it recorded.
#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct RecordedRound {
    /// The stable identifier of this record.
    #[schema(value_type = String, format = "uuid")]
    pub id: Uuid,
    /// The round number, from 1 within its goal.
    pub number: i64,
    /// Each finding recorded in this round, in input order.
    pub findings: Vec<RecordedFinding>,
    /// The next step for the current pursuer, when a suggestion needs reading back.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[builder(default = None)]
    pub next: Option<String>,
}

/// A full plan revision submitted by the pursuing agent.
#[derive(Clone, Debug, Default, Deserialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct NewPlanRevision {
    /// The current plan revision number, or 0 for a first plan.
    pub base: i64,
    /// One line on why this plan was made or changed.
    pub reason: String,
    /// Optional round cap, 1 or more.
    #[builder(default = None)]
    #[serde(default)]
    pub round_cap: Option<i64>,
    /// Ordered milestones, up to 50 unless the server sets a lower number.
    #[builder(default = Vec::new())]
    #[serde(default)]
    pub milestones: Vec<NewPlanMilestone>,
    /// Ordered plan items, up to 200 unless the server sets a lower number.
    #[builder(default = Vec::new())]
    #[serde(default)]
    pub items: Vec<NewPlanItem>,
    /// Picked-up goal suggestion this revision addresses.
    #[builder(default = None)]
    #[serde(default)]
    pub addresses: Option<String>,
}

/// One milestone in a plan revision.
#[derive(Clone, Debug, Default, Deserialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct NewPlanMilestone {
    /// An existing `M<n>` milestone key, or omitted for a new milestone.
    #[builder(default = None)]
    #[serde(default)]
    pub key: Option<String>,
    /// One-line name of the milestone.
    pub name: String,
    /// Checks in the goal's current terms this milestone groups.
    #[builder(default = Vec::new())]
    #[serde(default)]
    pub serves: Vec<String>,
}

/// One item in a plan revision, naming an existing task or creating a new Planned task.
#[derive(Clone, Debug, Default, Deserialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct NewPlanItem {
    /// Existing task key or ID under this goal; omit to create a new Planned task.
    #[builder(default = None)]
    #[serde(default)]
    pub task: Option<String>,
    /// One-line title for a new task; refused on an existing task.
    #[builder(default = None)]
    #[serde(default)]
    pub title: Option<String>,
    /// One-line brief, at most 4,000 characters by default; a server may set another.
    #[builder(default = None)]
    #[serde(default)]
    pub brief: Option<String>,
    /// Blockers on a new item, by task key/ID or `#<n>` for an earlier item.
    #[builder(default = Vec::new())]
    #[serde(default)]
    pub blocked_by: Vec<String>,
    /// Checks in the goal's current terms this item serves.
    #[builder(default = Vec::new())]
    #[serde(default)]
    pub serves: Vec<String>,
    /// Checks in the goal's current terms this item verifies.
    #[builder(default = Vec::new())]
    #[serde(default)]
    pub verifies: Vec<String>,
    /// Earlier task in this space that a new repair item follows up.
    #[builder(default = None)]
    #[serde(default)]
    pub follows_up: Option<String>,
    /// Active space member this item is for.
    #[builder(default = None)]
    #[serde(default, rename = "for")]
    pub for_person: Option<String>,
    /// Milestone key `M<n>` or `#<n>` in this revision's milestones.
    #[builder(default = None)]
    #[serde(default)]
    pub milestone: Option<String>,
}

/// A check reference inside a plan.
#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct GoalPlanCheckRef {
    /// The check's stable identifier.
    #[schema(value_type = String, format = "uuid")]
    pub id: Uuid,
    /// The goal-local C key.
    pub key: String,
}

/// A task summary inside a plan revision answer.
#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct GoalPlanTaskRef {
    /// The public task ID.
    pub task_id: String,
    /// The space-local T key.
    pub key: String,
    /// The task's short link.
    #[schema(required = true)]
    pub short_link: Option<String>,
    /// The task's title.
    pub title: String,
}

/// One milestone in a recorded goal plan.
#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct GoalPlanMilestone {
    /// The milestone number within the goal.
    pub number: i64,
    /// The milestone key, such as `M1`.
    pub key: String,
    /// The milestone's name.
    pub name: String,
    /// Checks grouped under this milestone.
    pub serves: Vec<GoalPlanCheckRef>,
}

/// One item in a recorded goal plan.
#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct GoalPlanItem {
    /// The public task ID.
    pub task_id: String,
    /// The space-local T key.
    pub key: String,
    /// The task's short link.
    #[schema(required = true)]
    pub short_link: Option<String>,
    /// The task's title.
    pub title: String,
    /// The task's brief, or the brief stored on the plan item.
    #[schema(required = true)]
    pub brief: Option<String>,
    /// Milestone key `M<n>` when grouped under one, or null.
    #[schema(required = true)]
    pub milestone: Option<String>,
    /// Who the plan item is for.
    #[serde(rename = "for")]
    pub for_person: PersonRef,
    /// Earlier task this repair item follows up, or null.
    #[schema(required = true)]
    pub follows_up: Option<GoalPlanTaskRef>,
    /// Origin text such as `from T-58`, or null.
    #[schema(required = true)]
    pub follows_up_words: Option<String>,
    /// The agent that planned this item.
    pub planned_by: GoalAgent,
    /// The person on whose behalf the planning agent acts.
    pub planned_by_sponsor: PersonRef,
    /// Attribution words such as `Planned by Quill`.
    pub planned_by_words: String,
    /// Checks this item serves.
    pub serves: Vec<GoalPlanCheckRef>,
    /// Checks this item verifies.
    pub verifies: Vec<GoalPlanCheckRef>,
    /// Whether this item counts as done in the plan.
    pub done: bool,
    /// The task's current state.
    pub state: TaskState,
    /// Display words for the item in the plan.
    pub words: String,
}

/// The current plan of a goal.
#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct GoalPlan {
    /// The stable identifier of this revision.
    #[schema(value_type = String, format = "uuid")]
    pub id: Uuid,
    /// The plan revision number, numbered from 1.
    pub number: i64,
    /// The base plan revision number this revision replaced.
    pub base: i64,
    /// Why this plan revision was made.
    pub reason: String,
    /// The stated round cap, or null when omitted.
    #[schema(required = true)]
    pub round_cap: Option<i64>,
    /// Milestones in revision order.
    pub milestones: Vec<GoalPlanMilestone>,
    /// Items in revision order.
    pub items: Vec<GoalPlanItem>,
    /// Count of items currently done.
    pub done_count: usize,
    /// Total count of items in this revision.
    pub total_count: usize,
    /// Count of items added since rev 1.
    pub discovered_count: usize,
    /// Progress line such as `Plan rev 4 · 8 of 14 items done · 5 discovered since rev 1`.
    pub progress_words: String,
}

/// Difference between a plan revision and its base.
#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct PlanRevisionDiff {
    /// Items added relative to the base revision.
    pub added: usize,
    /// Items moved across milestones or order relative to the base revision.
    pub moved: usize,
    /// Items dropped from the base revision.
    pub dropped: usize,
    /// Summary words such as `+1 · 1 moved · 1 dropped`.
    pub words: String,
}

/// The answer to `revise_plan`.
#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct RecordedPlanRevision {
    /// The recorded plan revision.
    pub plan: GoalPlan,
    /// Tasks newly created in this revision.
    pub created: Vec<GoalPlanTaskRef>,
    /// Planned tasks canceled by dropping them in this revision.
    pub canceled: Vec<GoalPlanTaskRef>,
    /// Working or waiting tasks left out and flagged in this revision.
    pub flagged: Vec<GoalPlanTaskRef>,
    /// Difference against the base revision.
    pub diff: PlanRevisionDiff,
    /// Summary sentence for this revision.
    pub say: String,
    /// The next step for the current pursuer, when a suggestion needs reading back.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[builder(default = None)]
    pub next: Option<String>,
}

/// The answer to `pursue_goal`, carrying the goal, its plan and any handover instruction.
#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct PursuedGoal {
    /// A compact account of the goal as it stands.
    pub bearings: GoalBearings,
    /// The goal record as it stands now.
    #[serde(flatten)]
    pub goal: Goal,
    /// The goal's outline as it stands now, as `get_goal_outline` gives it.
    pub outline: GoalOutlineText,
    /// The goal's current plan, or null while none exists.
    #[schema(required = true)]
    pub plan: Option<GoalPlan>,
    /// Handover read-back instruction when taking over with a plan, or null.
    #[schema(required = true)]
    pub say: Option<String>,
}

/// A finding author and sponsor.
#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct GoalFindingSource {
    #[schema(required = true)]
    #[builder(default = None)]
    pub token: Option<PersonRef>,
    /// The person who supplied or recorded these words or figures.
    pub by: PersonRef,
    /// The agent's vendor mark.
    #[schema(required = true)]
    pub vendor: Option<String>,
    /// The person on whose behalf the agent acts.
    #[schema(required = true)]
    pub sponsor: Option<PersonRef>,
}

/// A measured value and whether it meets its target.
#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct GoalReading {
    /// The finite measured number in the accompanying unit.
    pub value: f64,
    /// The unit in which this amount or measurement is expressed, at most 32 characters by default; a server may set another.
    pub unit: String,
    /// Whether this reading meets the check's target.
    pub meets_target: bool,
}

/// A file attached as evidence when recording a finding on a check.
#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct AttachedFindingFile {
    /// Validated file name as requested.
    pub name: crate::AgentFileName,
    /// Declared byte size, up to the server's configured `largest_file`.
    pub size: u64,
}

/// Identifies the goal check a finding file is being attached to.
#[derive(Clone, Copy, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct FindingFileCheck<'a> {
    pub target: PursuitTarget<'a>,
    pub check: &'a str,
}

/// Finding input paired with a file being attached as evidence.
#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct AttachFindingInput {
    /// The finding fields (verdict or reading, optional link/note, wording version).
    pub finding: NewFinding,
    /// The attached file metadata.
    pub file: AttachedFindingFile,
}

/// What a finding start or repeat answers: the recorded finding or the open upload store.
#[derive(Clone, Debug)]
#[expect(
    clippy::large_enum_variant,
    reason = "RecordedFinding carries the check and findings inline alongside an open store"
)]
pub enum FindingStartResult {
    Finding(Box<RecordedFinding>),
    Store(crate::AgentFileStore),
}

/// An evidence file on a finding, with its tombstone line once removed.
#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct GoalEvidenceFile {
    /// The file's stable identifier.
    #[schema(value_type = String, format = "uuid")]
    pub id: Uuid,
    /// The file's key, such as `F-3`.
    pub key: String,
    /// The file's name under its check, kept for good.
    pub name: String,
    /// Its short link while live; null once removed.
    #[schema(required = true)]
    pub short_link: Option<String>,
    /// The tombstone line once removed; null while live.
    #[schema(required = true)]
    pub removed: Option<String>,
}

/// An evidence link, note or file with its attachment attribution.
#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct GoalEvidence {
    /// The attached evidence address, or null.
    #[schema(required = true)]
    pub link: Option<String>,
    /// The attached evidence note, or null.
    #[schema(required = true)]
    pub note: Option<String>,
    /// The attached evidence file, or null.
    #[schema(required = true)]
    pub file: Option<GoalEvidenceFile>,
    /// The person who supplied or recorded these words or figures.
    pub by: PersonRef,
    /// When the described action occurred, in RFC 3339 UTC.
    pub at: ApiTime,
}

/// Stored health and the rules explaining it.
#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct GoalHealth {
    /// The goal's health or its explanation; null before a health rule fires.
    #[schema(required = true)]
    pub health: Option<GoalHealthValue>,
    /// The recorded reason explaining this state or decision.
    pub reason: String,
    /// The pursuing agent's latest health statement, or null.
    #[schema(required = true)]
    pub stated: Option<String>,
    /// Other health rules that fired, with their reasons.
    pub fired: Vec<GoalHealthReason>,
    /// Health by update period, oldest first.
    pub history: Vec<GoalHealthPeriod>,
}

/// A fired health rule.
#[derive(Clone, Debug, Deserialize, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct GoalHealthReason {
    /// The goal's health or its explanation; null before a health rule fires.
    pub health: GoalHealthValue,
    /// The recorded reason explaining this state or decision.
    pub reason: String,
}

/// Health during an update period.
#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct GoalHealthPeriod {
    /// The repeating period of a standing goal, or null for a finite goal.
    pub period: String,
    /// The goal's health or its explanation; null before a health rule fires.
    #[schema(required = true)]
    pub health: Option<GoalHealthValue>,
    /// The recorded reason explaining this state or decision.
    pub reason: String,
}

/// The pursuing agent and sponsor.
#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct GoalPursuer {
    /// The agent participating in this activity.
    pub agent: GoalAgent,
    /// The person on whose behalf the agent acts.
    pub sponsor: PersonRef,
    /// When this pursuit or wait began, in RFC 3339 UTC.
    pub since: ApiTime,
    /// The human-readable statement accompanying this record.
    pub words: String,
    /// The agent's recorded goal mode, or null.
    #[schema(required = true)]
    pub goal_mode: Option<GoalMode>,
}

/// The end of the last pursuit of an active goal.
#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct GoalReleased {
    /// The agent that stopped.
    pub agent: PersonRef,
    /// The person on whose behalf the agent acted.
    pub sponsor: PersonRef,
    /// The human-readable statement accompanying this record.
    pub words: String,
    /// Why the agent stopped, on one line.
    pub reason: String,
    #[schema(required = true)]
    pub reason_code: Option<String>,
    #[schema(required = true)]
    pub reason_values: Option<serde_json::Value>,
    /// When the described action occurred, in RFC 3339 UTC.
    pub at: ApiTime,
}

/// An agent with its vendor.
#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct GoalAgent {
    /// The stable identifier of this record.
    #[schema(value_type = String, format = "uuid")]
    pub id: Uuid,
    /// The current display name, or the name of the measured quantity.
    pub name: String,
    /// The agent's vendor mark.
    pub vendor: String,
}

/// An agent that joined a goal to verify it.
#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct GoalVerifier {
    /// The verifying agent.
    pub agent: GoalAgent,
    /// The person on whose behalf the agent acts.
    pub sponsor: PersonRef,
    /// When the agent joined, in RFC 3339 UTC.
    pub since: ApiTime,
}

/// The agent's stated goal mode.
#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct GoalMode {
    /// The human-readable statement accompanying this record.
    pub words: String,
    /// When the described action occurred, in RFC 3339 UTC.
    pub at: ApiTime,
}

/// Reported spend and budget.
#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct GoalSpend {
    /// Reported total and budget in words.
    pub words: String,
    /// The allowed amount with its unit and attributed words, or null.
    #[schema(required = true)]
    pub budget: Option<GoalBudget>,
    /// The total reported amount in its unit, or null.
    #[schema(required = true)]
    pub total: Option<GoalAmount>,
    /// Reported amounts that use other units.
    pub other_units: Vec<GoalSpendWords>,
    /// The attributed figures underlying the reported spending.
    pub figures: Vec<GoalSpendFigure>,
    /// Whether the pursuer and agents on older Working tasks have fresh budget-unit reports; null without a budget.
    #[schema(required = true)]
    pub coverage: Option<bool>,
    /// Agents missing from coverage who previously reported in the budget unit, with their last figures.
    pub stopped: Vec<GoalStoppedSpend>,
    /// The stated spending bounds and how to stop, or null.
    #[schema(required = true)]
    pub bounds: Option<GoalSpendBounds>,
}

/// An amount in one unit.
#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct GoalAmount {
    /// A finite numeric amount in the accompanying unit.
    pub amount: f64,
    /// The unit in which this amount or measurement is expressed, at most 32 characters by default; a server may set another.
    pub unit: String,
}

/// An amount with its explanation.
#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct GoalSpendWords {
    /// A finite numeric amount in the accompanying unit.
    pub amount: f64,
    /// The unit in which this amount or measurement is expressed, at most 32 characters by default; a server may set another.
    pub unit: String,
    /// The human-readable statement accompanying this record.
    pub words: String,
}

/// An attributed spend figure.
#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct GoalSpendFigure {
    /// The amount, basis and age in words.
    pub words: String,
    /// The agent reporting its own cumulative spend.
    pub by: PersonRef,
    /// A finite numeric amount in the accompanying unit.
    pub amount: f64,
    /// The unit in which this amount or measurement is expressed, at most 32 characters by default; a server may set another.
    pub unit: String,
    /// The basis on which this figure was reported.
    pub basis: String,
    /// When this spending figure applies, in RFC 3339 UTC.
    pub as_of: ApiTime,
}

/// The last spend from a stopped agent.
#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct GoalStoppedSpend {
    /// The agent participating in this activity.
    pub agent: PersonRef,
    /// The person on whose behalf the agent acts.
    pub sponsor: PersonRef,
    /// The last spending figure before reporting stopped.
    pub last: GoalLastSpend,
    /// The human-readable statement accompanying this record.
    pub words: String,
}

/// The last reported amount.
#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct GoalLastSpend {
    /// A finite numeric amount in the accompanying unit.
    pub amount: f64,
    /// The unit in which this amount or measurement is expressed, at most 32 characters by default; a server may set another.
    pub unit: String,
    /// When this spending figure applies, in RFC 3339 UTC.
    pub as_of: ApiTime,
}

/// The stated spending bounds and stop route.
#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct GoalSpendBounds {
    /// A prompt for the sponsor to use in the agent's own chat, null for others.
    #[schema(required = true)]
    pub stop_prompt: Option<String>,
    /// The human-readable statement accompanying this record.
    pub words: String,
    /// The route through which the spending can be stopped.
    pub stop_route: String,
}

/// A request waiting on a person.
#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct GoalWaiting {
    /// The identity of a request open on this goal.
    pub request: GoalRequest,
    /// The contract kind of this record.
    pub kind: String,
    /// The person whose answer is awaited.
    pub waits_on: PersonRef,
    /// When this pursuit or wait began, in RFC 3339 UTC.
    pub since: ApiTime,
    /// What the person needs to supply for a blocked goal; null for other kinds.
    pub needs: Option<String>,
    /// A Seen label with the promised answer time.
    pub seen: Option<String>,
    /// The linked check's stable ID when this wait concerns a check; null otherwise.
    #[schema(value_type = Option<String>, format = "uuid", required = true)]
    pub check_id: Option<Uuid>,
}

/// A request identity.
#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct GoalRequest {
    /// The stable identifier of this record.
    #[schema(value_type = String, format = "uuid")]
    pub id: Uuid,
    /// The space-local G key or goal-local C key.
    pub key: String,
}

/// A pursuing agent's earliest qualifying follow-through action after Not yet.
#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct GoalNotYetAction {
    /// What kind of action occurred (`update`, `plan_revision`, or `finding`).
    pub kind: String,
    /// When that action was recorded, in RFC 3339 UTC.
    pub at: ApiTime,
    /// The pursuing agent that acted.
    pub by: GoalAgent,
}

/// The owner's dated reason for Not yet.
#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct GoalNotYet {
    /// The recorded reason explaining this state or decision.
    pub reason: String,
    /// When the described action occurred, in RFC 3339 UTC.
    pub at: ApiTime,
    /// The check this Not yet concerns, when specified; null otherwise.
    #[schema(value_type = Option<String>, format = "uuid", required = true)]
    pub check_id: Option<Uuid>,
    /// The pursuing agent's earliest report, plan revision, or finding after this Not yet; null if none yet.
    #[schema(required = true)]
    #[builder(default = None)]
    pub after_action: Option<GoalNotYetAction>,
    /// The answer in words, such as `Sam said not yet: 'the EU page isn't live' · Nov 30`.
    pub words: String,
}

/// Who finished a goal and why.
#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct GoalFinished {
    /// When the described action occurred, in RFC 3339 UTC.
    pub at: ApiTime,
    /// The person who supplied or recorded these words or figures.
    pub by: PersonRef,
    /// The recorded reason explaining this state or decision.
    #[schema(required = true)]
    pub reason: Option<String>,
    /// The pursuing agent released when confirming this goal as reached; null otherwise.
    #[schema(required = true)]
    #[builder(default = None)]
    pub released_agent: Option<GoalAgent>,
    /// The end in words, such as `Reached Nov 30 · confirmed by Sam`.
    pub words: String,
}

/// An ownership pass-on in the same membership change.
#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct GoalPassedOn {
    /// The person who now owns the goal.
    pub to: PersonRef,
    /// The person who previously owned the goal.
    pub from: PersonRef,
    /// The membership change that caused the ownership pass-on.
    pub cause: String,
    /// When the described action occurred, in RFC 3339 UTC.
    pub at: ApiTime,
    /// The human-readable statement accompanying this record.
    pub words: String,
}

/// Who proposed the goal, the words' version and where its owner decides it.
#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct GoalProposed {
    pub versions: Vec<i64>,
    pub by: GoalProposedBy,
    pub at: ApiTime,
    pub words: String,
    pub version: i64,
    pub request: GoalRequest,
    pub not_started: Option<String>,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct GoalProposedBy {
    pub agent: GoalAgent,
    pub person: PersonRef,
}

/// A goal with its current terms and ownership.
#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct Goal {
    /// The stable identifier of this record.
    #[schema(value_type = String, format = "uuid")]
    pub id: Uuid,
    /// The space-local G key or goal-local C key.
    pub key: String,
    /// The stable web address used to share this goal.
    pub short_link: String,
    /// The containing space, with its current slug.
    pub space: GoalSpace,
    /// The person's title, at most 200 characters by default; a server may set another.
    pub title: String,
    /// The lifecycle or evidence state of this record.
    pub state: GoalState,
    /// The contract kind of this record.
    pub kind: GoalKind,
    /// The accountable person, whose effective space role is Contributor or higher.
    pub owner: PersonRef,
    /// The selected version of the goal's attributed terms.
    pub terms: GoalTerms,
    /// The goal's health or its explanation; null before a health rule fires.
    pub health: GoalHealth,
    /// Independent passing checks out of the total, such as Checks 0 of 3.
    pub checks_passed: String,
    /// The agent holding the pursuit, or null while nobody pursues the goal.
    #[schema(required = true)]
    pub pursuer: Option<GoalPursuer>,
    /// Why the last agent stopped, while the goal is active and nobody pursues it, or null.
    #[schema(required = true)]
    pub released: Option<GoalReleased>,
    /// The verifying agents that can still write in the space, in the order they joined.
    pub verifiers: Vec<GoalVerifier>,
    /// The next update deadline, or null while none is set.
    #[schema(required = true)]
    pub next_update_due: Option<ApiTime>,
    /// Reported spending against the goal's budget.
    pub spend: GoalSpend,
    /// Period results and pace for a standing goal; null on finite goals.
    pub standing: Option<GoalStanding>,
    /// The proposal while the goal has not started, or null.
    pub proposed: Option<RequestRead<GoalProposed>>,
    /// Requests or tasks currently waiting on people.
    pub waiting: Vec<RequestRead<GoalWaiting>>,
    /// The count of proposed changes in words, or null.
    #[schema(required = true)]
    pub changes_waiting: Option<String>,
    /// The reader's confirmation label or the owner's dated Not yet, or null.
    #[schema(required = true)]
    pub confirmation: Option<GoalConfirmation>,
    /// When and by whom the goal was reached or dropped, or null.
    #[schema(required = true)]
    pub finished: Option<GoalFinished>,
    /// The last ownership pass-on, with its cause and explanation, or null.
    #[schema(required = true)]
    pub passed_on: Option<GoalPassedOn>,
    /// When the goal was set, in RFC 3339 UTC.
    pub created_at: ApiTime,
    /// When the goal was last written, in RFC 3339 UTC.
    pub updated_at: ApiTime,
    /// The revision raised by each write to the goal, its checks or findings.
    pub revision: i64,
    #[serde(skip)]
    #[schema(ignore)]
    #[builder(default = None)]
    pub raised_request: Option<Uuid>,
}

/// A goal in a space or namespace list.
#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct GoalSummary {
    /// The stable identifier of this record.
    #[schema(value_type = String, format = "uuid")]
    pub id: Uuid,
    /// The space-local G key or goal-local C key.
    pub key: String,
    /// The stable web address used to share this goal.
    pub short_link: String,
    /// The containing space, with its current slug.
    pub space: GoalSpace,
    /// The person's title, at most 200 characters by default; a server may set another.
    pub title: String,
    /// The lifecycle or evidence state of this record.
    pub state: GoalState,
    /// The contract kind of this record.
    pub kind: GoalKind,
    /// The finite goal's calendar deadline in YYYY-MM-DD, or null for a standing goal.
    #[schema(required = true)]
    pub deadline: Option<String>,
    /// The accountable person, whose effective space role is Contributor or higher.
    pub owner: PersonRef,
    /// The goal's health or its explanation; null before a health rule fires.
    pub health: GoalHealth,
    /// Independent passing checks out of the total, such as Checks 0 of 3.
    pub checks_passed: String,
    /// Each check's state in the goal's check order: passed, failed, claimed_pass or not_checked.
    pub check_states: Vec<String>,
    #[serde(skip)]
    #[schema(ignore)]
    #[builder(default = 0)]
    pub checks_passed_count: usize,
    #[serde(skip)]
    #[schema(ignore)]
    #[builder(default = 0)]
    pub checks_total_count: usize,
    /// Reported spending against the goal's budget.
    pub spend: GoalSpend,
    /// Period results and pace for a standing goal; null on finite goals.
    pub standing: Option<GoalStanding>,
    /// The agent holding the pursuit, or null while nobody pursues the goal.
    #[schema(required = true)]
    pub pursuer: Option<GoalPursuer>,
    /// How long ago the latest update was recorded, or null.
    #[schema(required = true)]
    pub update_age: Option<String>,
    /// Requests or tasks currently waiting on people.
    pub waiting: Vec<RequestRead<GoalWaiting>>,
    /// The reader's confirmation label or the owner's dated Not yet, or null.
    #[schema(required = true)]
    pub confirmation: Option<GoalConfirmation>,
    /// When and by whom the goal was reached or dropped, or null.
    #[schema(required = true)]
    pub finished: Option<GoalFinished>,
    /// The last ownership pass-on, with its cause and explanation, or null.
    #[schema(required = true)]
    pub passed_on: Option<GoalPassedOn>,
}

/// What the pursuing agent is doing now.
#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct GoalDoingNow {
    /// The short headline of this activity.
    pub headline: String,
    /// How long ago this activity occurred, in readable words.
    pub age: String,
}

/// Task counts and work awaiting a person.
#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct GoalWork {
    /// Counts of tasks serving this goal, grouped by state.
    pub counts: GoalWorkCounts,
    /// Questions on work serving this goal.
    pub questions: Vec<RequestRead<GoalWorkQuestion>>,
    /// Results of work serving this goal.
    pub results: Vec<GoalWorkResult>,
}

/// Counts of tasks serving a goal.
#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder, Default)]
#[builder(field_defaults(setter(into)))]
pub struct GoalWorkCounts {
    /// The number of tasks planned under the goal.
    pub planned: u64,
    /// The number of tasks currently being worked on.
    pub working: u64,
    /// Requests or tasks currently waiting on people.
    pub waiting: u64,
    /// The number of completed tasks.
    pub done: u64,
    /// The number of failed tasks.
    pub failed: u64,
    /// The number of canceled tasks.
    pub canceled: u64,
}

/// A question on work serving a goal.
#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct GoalWorkQuestion {
    /// The stable identifier of this record.
    #[schema(value_type = String, format = "uuid")]
    pub id: Uuid,
    /// The request's R key.
    pub key: String,
    /// The person's title, at most 200 characters by default; a server may set another.
    pub title: String,
    /// The request's short link; null where short links aren't released.
    pub short_link: Option<String>,
}

/// A result of work serving a goal.
#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct GoalWorkResult {
    /// The public task ID of this result's task.
    pub task_id: String,
    /// The task's T key.
    pub key: String,
    /// The task's short link.
    #[schema(required = true)]
    pub short_link: Option<String>,
    /// The person's title, at most 200 characters by default; a server may set another.
    pub title: String,
    /// The result's review state.
    pub review: String,
}

/// The prompt and connection needs for an unpursued goal.
#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct GoalNoAgent {
    /// The explanatory sentence shown while no agent works on the goal.
    pub line: String,
    /// Words and the short link for asking an agent to pursue the goal, or null.
    #[schema(required = true)]
    pub prompt: Option<GoalPrompt>,
    /// Whether the reader sponsors no active agent that can write in the space.
    pub needs_connect: bool,
    /// Explanations for the reader's read-only agents while none can write.
    pub read_only: Vec<String>,
}

/// Words for asking an agent to pursue the goal.
#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct GoalPrompt {
    /// The human-readable statement accompanying this record.
    pub words: String,
    /// The stable web address used to share this goal.
    pub short_link: String,
}

/// A page of goals and the empty-space guidance.
#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct GoalPage {
    /// The goals on this page, in the requested order.
    pub items: Vec<GoalSummary>,
    /// An opaque continuation for the same caller and filters, or null.
    #[schema(required = true)]
    pub next_cursor: Option<String>,
    /// No goals yet for an empty default list; otherwise null.
    #[schema(required = true)]
    pub empty: Option<String>,
    /// Whether this list offers its reader the action to set a goal.
    pub can_set: bool,
}

/// Terms for setting a finite or standing goal.
#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct NewGoal {
    /// A repeating day, week, two_weeks or month; the deadline must then be empty.
    #[builder(default = None)]
    pub period: Option<String>,
    /// The person's title, at most 200 characters by default; a server may set another.
    pub title: String,
    /// The outcome the person wants to achieve, at most 2,000 characters by default; a server may set another.
    pub outcome: String,
    /// Limits on how to pursue the outcome, or null when omitted.
    #[schema(required = true)]
    pub constraints: Option<String>,
    /// The checks in their terms order.
    pub checks: Vec<NewGoalCheck>,
    /// The deadline in YYYY-MM-DD, or empty when a repeating period is supplied.
    pub due: String,
    /// The update interval; weekly when omitted at creation.
    #[schema(required = true)]
    pub cadence: Option<String>,
    /// The allowed amount with its unit and attributed words, or null.
    #[schema(required = true)]
    pub budget: Option<NewGoalBudget>,
    /// Ask-first conditions and their deciding people.
    pub gates: Vec<NewGoalGate>,
    /// A non-Viewer person invited to own the goal; the caller owns it until acceptance.
    #[builder(default = None)]
    pub offer_to: Option<String>,
}

/// One check when setting a goal.
#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct NewGoalCheck {
    /// The words describing what this check or gate requires.
    #[schema(required = true)]
    pub wording: Option<String>,
    /// The required evidence; null asks for a link or a note.
    #[schema(required = true)]
    pub evidence_needed: Option<String>,
    /// The contract kind of this record.
    #[schema(required = true)]
    pub kind: Option<GoalCheckKind>,
    /// The finite numeric threshold and its measurement details, or null.
    #[schema(required = true)]
    pub target: Option<NewGoalTarget>,
    /// The judgment check's deciding person; defaults to the caller when setting it.
    #[schema(required = true)]
    pub decider: Option<String>,
}

/// A measured target in the requested unit.
#[derive(Clone, Debug, Deserialize, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
#[serde(deny_unknown_fields)]
pub struct NewGoalTarget {
    /// The current display name, or the name of the measured quantity.
    pub name: String,
    /// The unit in which this amount or measurement is expressed, at most 32 characters by default; a server may set another.
    pub unit: String,
    /// Whether a measurement passes at or above, or at or below, the target.
    pub direction: GoalDirection,
    /// The finite starting measurement in the target's unit.
    pub baseline: f64,
    /// The baseline's unit, defaulting to the target's unit.
    #[schema(required = true)]
    pub baseline_unit: Option<String>,
    /// The finite numeric threshold and its measurement details, or null.
    pub target: f64,
}

/// A budget amount and optional words.
#[derive(Clone, Debug, Deserialize, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
#[serde(deny_unknown_fields)]
pub struct NewGoalBudget {
    /// A finite numeric amount in the accompanying unit.
    pub amount: f64,
    /// The unit in which this amount or measurement is expressed, at most 32 characters by default; a server may set another.
    pub unit: String,
    /// The human-readable statement accompanying this record.
    #[schema(required = true)]
    pub words: Option<String>,
}

/// Words for a gate and its deciding person.
#[derive(Clone, Debug, Deserialize, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
#[serde(deny_unknown_fields)]
pub struct NewGoalGate {
    /// The words describing what this check or gate requires.
    pub wording: String,
    /// The active, non-Viewer person who decides this gate.
    pub person: String,
}

/// Filters and order for a goal list.
#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder, Default)]
#[builder(field_defaults(setter(into)))]
pub struct GoalQuery {
    /// The list view: active, waiting, mine, repeating, or finished.
    #[schema(required = true)]
    pub view: Option<String>,
    /// The lifecycle or evidence state of this record.
    #[schema(required = true)]
    pub state: Option<String>,
    /// The goal's health or its explanation; null before a health rule fires.
    #[schema(required = true)]
    pub health: Option<String>,
    /// The accountable person, whose effective space role is Contributor or higher.
    #[schema(required = true)]
    pub owner: Option<String>,
    /// The agent holding the pursuit, or null while nobody pursues the goal.
    #[schema(required = true)]
    pub pursuer: Option<String>,
    /// The ordering: health by default, or nearest deadline.
    #[schema(required = true)]
    pub order: Option<String>,
}

/// The goal record and the blocks on its read page.
#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct GoalRead {
    /// The goal record at the selected terms version.
    #[serde(flatten)]
    pub goal: Goal,
    /// The checks in their terms order.
    pub checks: Vec<GoalCheck>,
    /// Connection needs while nobody pursues this goal; null for a Viewer.
    #[schema(required = true)]
    pub no_agent: Option<GoalNoAgent>,
    /// The task counts, questions and results serving the goal.
    pub work: GoalWork,
    /// The latest progress update and its age, or null.
    #[schema(required = true)]
    pub latest_update: Option<GoalUpdate>,
    /// The pursuing agent's current work and its age, or null.
    #[schema(required = true)]
    pub doing_now: Option<GoalDoingNow>,
    /// Suggestions sent to the pursuing agent.
    pub suggestions: Vec<RequestRead<crate::Suggestion>>,
}

/// The attributed parts of a goal text field.
#[derive(Clone, Debug, Deserialize, Serialize, ToSchema)]
#[serde(untagged)]
pub enum GoalTextPart {
    Inferred {
        /// An agent's inference, distinguished from a person's quoted words.
        inferred: String,
    },
    Quoted {
        /// The words supplied by the attributed person.
        quoted: String,
        /// The author with their current display name.
        by: PersonRef,
    },
}

/// The reader's confirmation label or the owner's dated Not yet.
#[derive(Clone, Debug, Serialize, ToSchema)]
#[serde(untagged)]
pub enum GoalConfirmation {
    Label {
        /// The confirmation instruction for the current reader.
        label: String,
    },
    NotYet {
        /// The owner's reason and the time they answered Not yet.
        not_yet: GoalNotYet,
    },
}

/// The lifecycle states visible to a goal's readers.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum GoalState {
    Achieved,
    Active,
    Declined,
    Dropped,
    Proposed,
}

/// Whether a goal has a deadline or repeats by period.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum GoalKind {
    Finite,
    Standing,
}

/// The pass or failure an author records.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum GoalVerdict {
    Fail,
    Pass,
}

/// How the evidence for a check is evaluated.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum GoalCheckKind {
    Judgment,
    PassFail,
    Target,
}

/// Which side of the target threshold passes.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum GoalDirection {
    AtLeast,
    AtMost,
}

/// The stored health labels that rules can assign to a goal.
#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, PartialEq, Serialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum GoalHealthValue {
    AtRisk,
    BlockedGoal,
    OffTrack,
    OnTrack,
    Proposed,
    UpdateMissing,
}

/// A refusal of a goal operation.
#[derive(Debug, Error)]
pub enum GoalError {
    #[error(transparent)]
    Access(#[from] SpaceAccessError),
    #[error(transparent)]
    Caller(#[from] CallerError),
    #[error("{}", self.message().english())]
    ChangeStale { goal: String, current: i64 },
    #[error("{}", .0.english())]
    CheckChanged(Message),
    /// The checks changed since the preview; `preview` gives them as they stand.
    #[error("{}", self.message().english())]
    ChecksChanged {
        goal: String,
        preview: BTreeMap<String, Value>,
        effects: Vec<Message>,
    },
    #[error("{}", self.message().english())]
    ConfirmPreview {
        goal: String,
        preview: BTreeMap<String, Value>,
        effects: Vec<Message>,
    },
    #[error(transparent)]
    Database(#[from] sea_orm::DbErr),
    #[error("{0}")]
    DeciderNotAllowed(DeciderRefusal),
    #[error("{}", self.message().english())]
    DropPreview {
        goal: String,
        preview: Vec<Message>,
        effects: Box<DropEffects>,
        confirmation: String,
    },
    #[error("{}", self.message().english())]
    DropPreviewChanged {
        goal: String,
        preview: Vec<Message>,
        effects: Box<DropEffects>,
        confirmation: String,
    },
    #[error(transparent)]
    File(#[from] crate::AgentFileError),
    #[error("{}", .0.english())]
    GatesOwnerOnly(Message),
    #[error(transparent)]
    Internal(#[from] anyhow::Error),
    /// The person's own decision over a channel that isn't their browser; nothing was recorded.
    #[error("{}", .0.detail.english())]
    NeedsClick(Box<StepUpWait>),
    #[error("{}", .0.english())]
    NotDecider(Message),
    #[error("{}", self.message().english())]
    NotFound,
    #[error("{}", .0.english())]
    NotJoined(Message),
    #[error("{}", .0.english())]
    NotPursuer(Message),
    #[error("{}", .0.english())]
    NotReady(Message),
    #[error("{}", self.message().english())]
    NotTargetCheck { check: i64 },
    #[error("{}", .0.english())]
    OfferNotAllowed(Message),
    #[error("{}", self.message().english())]
    PlanChanged {
        goal: String,
        current: i64,
        given: i64,
    },
    #[error("{}", self.message().english())]
    ProposalVersionChanged {
        goal: String,
        current: i64,
        given: i64,
    },
    #[error("{}", .0.english())]
    Pursued(Message),
    #[error("{}", self.message().english())]
    ReadingUnit {
        check: i64,
        given: String,
        expected: String,
    },
    #[error("{}", .0.english())]
    RelayNotAllowed(Message),
    #[error("{}", .0.english())]
    RequestDecided(Message),
    #[error("{}", .0.english())]
    RequestStale(Message),
    #[error("{}", .0.english())]
    RequestWithdrawn(Message),
    #[error("{}", self.message().english())]
    RevisionChanged {
        goal: String,
        current: i64,
        given: i64,
    },
    #[error("{}", .0.english())]
    RoleHeld(Message),
    #[error("{}", .0.english())]
    RoleNotAllowed(Message),
    #[error("{source}")]
    RoundFinding {
        index: usize,
        #[source]
        source: Box<Self>,
    },
    #[error("{}", .0.english())]
    StateInvalid(Message),
    #[error("{}", detail.english())]
    StepUpRelay {
        request_id: Uuid,
        tool_name: String,
        detail: Message,
    },
    #[error(transparent)]
    Suggestion(#[from] Box<crate::SuggestionError>),
    #[error(transparent)]
    Tenant(#[from] TenantError),
    #[error("{}", self.message().english())]
    UnitMismatch {
        check: usize,
        given: String,
        expected: String,
    },
    #[error("{field}: {}", detail.english())]
    Validation { field: String, detail: Message },
    #[error("{}", self.message().english())]
    VersionChanged {
        goal: String,
        current: i64,
        given: i64,
    },
}

impl GoalError {
    /// The refusal's words; none for a failure that answers as a server error.
    pub fn message(&self) -> Message {
        if let Some(detail) = self.direct_detail() {
            return detail.clone();
        }
        if let Some(detail) = self.version_or_unit_message() {
            return detail;
        }
        let text = |s: &String| MessageValue::Text(s.clone());
        match self {
            Self::Access(error) => error.message(),
            Self::Caller(error) => error.message(),
            Self::ChecksChanged { goal, .. } => {
                message!(messages, "goal-check-changed-preview", goal = text(goal))
            }
            Self::ConfirmPreview { goal, .. } => confirm_preview_msg(goal),
            Self::Database(_) | Self::Internal(_) => Message::default(),
            Self::DeciderNotAllowed(refusal) => refusal.message(),
            Self::DropPreview { goal, .. } => drop_preview_msg(goal),
            Self::DropPreviewChanged { .. } => message!(messages, "core-preview-changed"),
            Self::File(error) => error.message(),
            Self::NeedsClick(wait) => wait.detail.clone(),
            Self::NotFound => message!(messages, "core-not-found-generic-record"),
            Self::ChangeStale { goal, current } => change_stale_message(goal, *current),
            Self::NotTargetCheck { check } => not_target_msg(*check),
            Self::RoundFinding { source, .. } => source.message(),
            Self::Suggestion(error) => error.message(),
            Self::Tenant(error) => error.message(),
            _ => Message::default(),
        }
    }

    fn direct_detail(&self) -> Option<&Message> {
        match self {
            Self::CheckChanged(detail)
            | Self::GatesOwnerOnly(detail)
            | Self::NotJoined(detail)
            | Self::NotPursuer(detail)
            | Self::NotReady(detail)
            | Self::Pursued(detail)
            | Self::RelayNotAllowed(detail)
            | Self::StepUpRelay { detail, .. }
            | Self::NotDecider(detail)
            | Self::OfferNotAllowed(detail)
            | Self::RequestDecided(detail)
            | Self::RequestStale(detail)
            | Self::RequestWithdrawn(detail)
            | Self::RoleHeld(detail)
            | Self::RoleNotAllowed(detail)
            | Self::StateInvalid(detail)
            | Self::Validation { detail, .. } => Some(detail),
            _ => None,
        }
    }

    fn version_or_unit_message(&self) -> Option<Message> {
        Some(match self {
            Self::PlanChanged {
                goal,
                current,
                given,
            } => plan_changed_msg(goal, *current, *given),
            Self::ReadingUnit {
                check,
                given,
                expected,
            } => reading_unit_msg(*check, given, expected),
            Self::UnitMismatch {
                check,
                given,
                expected,
            } => unit_mismatch_msg(*check, given, expected),
            Self::ProposalVersionChanged {
                goal,
                current,
                given,
            } => proposal_version_changed_msg(goal, *current, *given),
            Self::RevisionChanged {
                goal,
                current,
                given,
            } => revision_changed_msg(goal, *current, *given),
            Self::VersionChanged {
                goal,
                current,
                given,
            } => version_changed_msg(goal, *current, *given),
            _ => return None,
        })
    }
}

/// Why a named person cannot decide a check.
#[derive(Debug, Error)]
pub enum DeciderRefusal {
    #[error("{}", self.message().english())]
    Agent,
    #[error("{}", self.message().english())]
    NotMember { space: String },
    #[error("{}", self.message().english())]
    Viewer { space: String },
}

impl DeciderRefusal {
    /// The refusal's words.
    pub fn message(&self) -> Message {
        match self {
            Self::Agent => message!(messages, "goal-decider-not-allowed-agent"),
            Self::NotMember { space } => message!(
                messages,
                "goal-decider-not-allowed-not-member",
                space = MessageValue::Text(space.clone())
            ),
            Self::Viewer { space } => message!(
                messages,
                "goal-decider-not-allowed-viewer",
                space = MessageValue::Text(space.clone())
            ),
        }
    }
}

/// Changes to current terms; omitted fields preserve their values.
#[derive(Clone, Debug, Default, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct GoalChanges {
    /// The current terms version.
    pub version: i64,
    /// The replacement title.
    pub title: Option<String>,
    /// The replacement outcome.
    pub outcome: Option<String>,
    /// A deadline today or later in UTC.
    pub due: Option<String>,
    /// The replacement update interval.
    pub cadence: Option<String>,
    /// Omission preserves constraints; inner None clears them.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub constraints: Option<Option<String>>,
    /// Omission preserves the budget; inner None clears it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub budget: Option<Option<NewGoalBudget>>,
    /// Checks to add or edit.
    pub checks: Vec<GoalCheckChange>,
    /// Current check keys or IDs to remove.
    pub remove: Vec<String>,
}

/// An edit to a current check, or a new check without a reference.
#[derive(Clone, Debug, Default, Deserialize, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
#[serde(deny_unknown_fields)]
pub struct GoalCheckChange {
    /// A current check key or ID; omission adds a check.
    pub check: Option<String>,
    /// The replacement check words.
    pub wording: Option<String>,
    /// Omission preserves evidence wording; inner None clears it.
    #[serde(
        default,
        deserialize_with = "lorebay_http::present",
        skip_serializing_if = "Option::is_none"
    )]
    pub evidence_needed: Option<Option<String>>,
    /// The replacement evaluation kind.
    pub kind: Option<GoalCheckKind>,
    /// The complete replacement target.
    pub target: Option<NewGoalTarget>,
    /// The replacement judgment decider by ID or username.
    pub decider: Option<String>,
}

/// Gate changes resolved against the current terms before applying them.
#[derive(Clone, Debug, Default, Deserialize, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
#[serde(deny_unknown_fields)]
pub struct GoalGateChanges {
    /// A gate to append.
    pub add: Option<NewGoalGate>,
    /// A gate to edit in place.
    pub edit: Option<GoalGateEdit>,
    /// A gate ID or current one-based position to remove.
    pub remove: Option<String>,
}

/// An edit to one current ask-first gate.
#[derive(Clone, Debug, Default, Deserialize, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
#[serde(deny_unknown_fields)]
pub struct GoalGateEdit {
    /// The gate ID or current one-based position.
    pub gate: String,
    /// The replacement wording.
    pub wording: Option<String>,
    /// The replacement deciding person by ID or username.
    pub person: Option<String>,
}

/// Structured counts and pursuer name carried alongside drop preview lines.
#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, ToSchema)]
pub struct DropEffects {
    pub canceled_tasks: usize,
    pub told_tasks: usize,
    pub withdrawn_requests: usize,
    pub released_agent: Option<String>,
}

/// A reason and confirmation for dropping a goal.
#[derive(Clone, Debug, Default, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct GoalDrop {
    /// A one-line reason of at most 2,000 characters by default; a server may set another.
    pub reason: String,
    /// Confirms the preview and applies the drop.
    pub confirm: crate::RemovalConfirmation,
    /// The goal revision the caller read; a goal changed since is refused.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[builder(default = None)]
    pub revision: Option<i64>,
}

fn not_target_msg(check: i64) -> Message {
    message!(
        messages,
        "goal-not-target-check",
        check = MessageValue::Count(check)
    )
}

fn reading_unit_msg(check: i64, given: &str, expected: &str) -> Message {
    message!(
        messages,
        "goal-unit-mismatch-reading",
        check = MessageValue::Count(check),
        expected = MessageValue::Text(expected.to_owned()),
        given = MessageValue::Text(given.to_owned())
    )
}

fn unit_mismatch_msg(check: usize, given: &str, expected: &str) -> Message {
    message!(
        messages,
        "goal-unit-mismatch-baseline",
        check = MessageValue::Count(i64::try_from(check).unwrap_or(i64::MAX)),
        given = MessageValue::Text(given.to_owned()),
        expected = MessageValue::Text(expected.to_owned())
    )
}

fn version_changed_msg(goal: &str, current: i64, given: i64) -> Message {
    message!(
        messages,
        "goal-version-changed",
        goal = MessageValue::Text(goal.to_owned()),
        current = MessageValue::Count(current),
        given = MessageValue::Count(given)
    )
}

fn revision_changed_msg(goal: &str, current: i64, given: i64) -> Message {
    message!(
        messages,
        "goal-revision-changed",
        goal = MessageValue::Text(goal.to_owned()),
        current = MessageValue::Count(current),
        given = MessageValue::Count(given)
    )
}

fn plan_changed_msg(goal: &str, current: i64, given: i64) -> Message {
    message!(
        messages,
        "goal-plan-changed",
        goal = MessageValue::Text(goal.to_owned()),
        current = MessageValue::Count(current),
        given = MessageValue::Count(given)
    )
}

impl GoalHealthValue {
    pub(super) const fn as_str(self) -> &'static str {
        match self {
            Self::AtRisk => "at_risk",
            Self::BlockedGoal => "blocked_goal",
            Self::OffTrack => "off_track",
            Self::OnTrack => "on_track",
            Self::Proposed => "proposed",
            Self::UpdateMissing => "update_missing",
        }
    }
    pub(super) const fn severity(self) -> u8 {
        match self {
            Self::OffTrack => 5,
            Self::BlockedGoal => 4,
            Self::AtRisk => 3,
            Self::UpdateMissing => 2,
            Self::OnTrack => 1,
            Self::Proposed => 0,
        }
    }
}

fn proposal_version_changed_msg(goal: &str, current: i64, given: i64) -> Message {
    message!(
        messages,
        "goal-proposal-version-changed",
        goal = MessageValue::Text(goal.into()),
        current = MessageValue::Count(current),
        given = MessageValue::Count(given)
    )
}
fn confirm_preview_msg(goal: &str) -> Message {
    message!(
        messages,
        "core-validation-failed-goal-confirm-preview",
        goal = MessageValue::Text(goal.into())
    )
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct GoalTakenBack {
    pub words: String,
    pub canceled_tasks: Vec<GoalCanceledTask>,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct GoalCanceledTask {
    pub id: String,
    pub key: String,
}

fn change_stale_message(goal: &str, version: i64) -> Message {
    message!(
        messages,
        "goal-change-stale",
        goal = MessageValue::Text(goal.into()),
        version = MessageValue::Count(version)
    )
}

fn drop_preview_msg(goal: &str) -> Message {
    message!(
        messages,
        "core-validation-failed-goal-drop-preview",
        goal = MessageValue::Text(goal.into())
    )
}

impl GoalChanges {
    pub(super) fn has_changes(&self) -> bool {
        self.title.is_some()
            || self.outcome.is_some()
            || self.constraints.is_some()
            || self.due.is_some()
            || self.cadence.is_some()
            || self.budget.is_some()
            || !self.checks.is_empty()
            || !self.remove.is_empty()
    }
}
