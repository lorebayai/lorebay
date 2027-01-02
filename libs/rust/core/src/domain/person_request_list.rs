use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::future::Future;
use std::pin::Pin;
use std::slice;

use chrono::{DateTime, Utc};
use lorebay_http::ApiTime;
use lorebay_messages::{Message, Value as MessageValue, message};
use lorebay_storage::{ErasureCause, Scope, ScopeKind, covering_tombstones};
use lorebay_types::{CursorBinding, SortKey, sha256_hex};
use sea_orm::prelude::DateTimeWithTimeZone;
use sea_orm::{DatabaseTransaction, DbErr, TryIntoModel};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use tokio::task::spawn_blocking;
use typed_builder::TypedBuilder;
use utoipa::ToSchema;
use uuid::Uuid;

use super::agent_names::{
    agent_names_by_space, agent_names_for_reader, qualified_agent_name, qualifies_for_caller,
};
use super::agent_waiting_list::audience_refusal;
use super::change_reading::{drop_work_lines, read_change};
use super::control_knowledge::{
    EraseReceipt, EraseTarget, approved_erase_receipt, erase_entry_prompt, erase_target,
    erase_version,
};
use super::control_members::{
    LeaveProjectionData, leave_handoffs, load_leave_projection, pending_leave_words,
};
use super::decision_channel::DecisionChannel;
use super::goals::AchievementValues;
use super::id::encode_task_id;
use super::key::{ItemRef, KeyKind, format_key};
use super::knowledge::{policy_readable_entries, readable_entries, readable_entries_by_policy};
use super::knowledge_diff::{ProposalDifference, find_content_version, proposal_difference};
use super::knowledge_held_edit as held_edit;
use super::knowledge_proposals::{KnowledgeProposalEntryFile, review_entry_links};
use super::latest_results::allowed_space_files;
use super::live::{ReadRecord, allowed_records, readable_live_goals, readable_live_tasks};
use super::pagination::{cursor_binding, decode_keyset, encode_keyset};
use super::people::names_and_former;
use super::person_requests::{
    is_approved_archive, is_asking_agent, is_party, withhold_change_words,
};
use super::previews::{file_kind, readable_versions};
use super::request_arrivals_format::passed_reason_message;
use super::request_ask::{host_request_preview, request_check_id, stored_approval_file};
use super::request_decide::{
    decision_outcome, is_erased_question, live_database_now, own_words, relay_outcome,
};
use super::request_not_me::{
    apply_due_void, apply_offer_void_meta, close_void, closing_voids, not_me_command,
    reopened_proposal,
};
use super::request_reads::conceals_request_details;
use super::short_links::{LinkKind, request_short_link, short_link};
use super::space_access::{
    READ_ROLES, SpaceAccessError, SpaceRole, check_space, readable_space_roles,
};
use super::space_hold::EffectivePick;
use super::space_state::HeldRequest;
use super::spaces::SpaceIdentity;
use super::stored_reason::{
    DecodedText, HostWordsColumn, decode_approval_value_item, decode_host_target_parts,
    decode_option_item, decode_request_option,
};
use super::task_verdicts::{
    TaskVerdict, VerdictRelayContext, readable_duplicates, verdict_from_row,
};
use super::tasks::ParentTask;
use super::{
    ApprovalValue, DeclineReason, DuplicateEntryRef, GoalText, KnowledgeProposalVendor, Page,
    PageOptions, PersonRequestAction, PersonRequestError, PersonRequestFilters,
    PersonRequestStatus, TaskKeyword, agent_only,
};
use crate::domain::stored::{require_stored_id, stored_id, valid_wire_time, wire_time};
use crate::entity::{
    member, space_agent_approval, space_agent_file_version, space_goal, space_goal_pursuit,
    space_knowledge as entry, space_knowledge_proposal as proposal,
    space_knowledge_version as version, space_person_request,
    space_request_assignment as assignment, space_request_hold, space_request_relay as relay,
    space_task, space_task_result, space_task_verdict,
};
use crate::messages;
use crate::operation::{OperationAccess, boxed};
use crate::repository::pending_attachments;
use crate::repository::{
    AgentApprovalRepository, GoalPursuitRepository, GoalRepository, KnowledgeProposalRepository,
    KnowledgeRepository, KnowledgeVersionRepository, MemberRepository, OpenProposalMeta,
    PersonRequestAfter, PersonRequestListRequest, PersonRequestRepository,
    RequestAssignmentRepository, RequestHoldRepository, RequestRelayRepository, SpaceRepository,
    TaskRepository, TaskResultRepository, TaskVerdictRepository, WaitingRequestRepository,
};
use crate::{
    ActorChannel, AgentVendorMark, CallTarget, Caller, CallerPolicy, GoalTextPart, KindOperation,
    LibrarySettings, LibraryState, OperationHandle, RequestAudience, SpaceLimits, TargetKind,
    TenantKind, VendorStrength, WriteOperation,
};
use crate::{StoredReason, read_role};

#[derive(Clone, Debug, Serialize, ToSchema)]
#[serde(untagged)]
pub enum DecisionBound {
    Agent { agent: String, space: String },
    Empty {},
    Goal { goal: String },
    GoalRevision { goal: String, revision: i64 },
    GoalVersion { goal: String, version: i64 },
    Proposal { proposal: String, hash: String },
    ProposalId { proposal: String },
    Reading { preview: String, version: i64 },
    Task { task: String, version: i64 },
    Version { version: i64 },
}

#[derive(Clone, Debug, Serialize, ToSchema)]
#[serde(untagged)]
pub enum RequestWords {
    Achievement(AchievementWords),
    Approval(ApprovalWords),
    BlockedGoal {
        needs: String,
    },
    Ownership {
        goal: super::goals::GoalRequest,
        ask: String,
    },
    Proposal(ProposalWords),
    Question(QuestionWords),
    Result(ResultWords),
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct ProposalWords {
    #[builder(default = None)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub erased_at: Option<ApiTime>,
    pub proposals: Vec<ProposalWordItem>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct ProposalWordItem {
    pub id: String,
    pub target: ProposalWordTarget,
    pub difference: Vec<String>,
    /// Whether the Knowledge proposal deletes a Rule entry or removes its Rule mark.
    #[builder(default = None)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub removes_rule: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub goal: Option<Box<super::Goal>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub effects: Option<Vec<String>>,
    #[schema(required = true)]
    pub preview: Option<Box<super::GoalHealth>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rationale: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub base_version: Option<i64>,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct ProposalWordTarget {
    pub kind: String,
    pub id: String,
    pub key: String,
    #[schema(required = true)]
    pub short_link: Option<String>,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct AchievementWords {
    pub checks: Vec<AchievementCheck>,
}

impl AchievementWords {
    /// The checks' wordings as one text, `; ` between checks.
    pub fn wordings(&self) -> String {
        let worded = |check: &AchievementCheck| {
            let parts = check.wording.parts.iter().map(|part| match part {
                GoalTextPart::Inferred { inferred } => inferred.as_str(),
                GoalTextPart::Quoted { quoted, .. } => quoted.as_str(),
            });
            parts.collect::<String>()
        };
        let checks = self.checks.iter().map(worded);
        checks.collect::<Vec<_>>().join("; ")
    }
}

/// One check as the owner confirms it.
#[derive(Clone, Debug, Deserialize, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct AchievementCheck {
    pub key: String,
    pub wording: GoalText,
    /// What the passing finding attached, a line each.
    pub evidence: Vec<String>,
    /// Who the passing finding came from.
    pub source: String,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct ResultWords {
    pub version: i64,
    pub headline: String,
}

#[derive(Clone, Debug, Serialize, ToSchema)]
#[serde(untagged)]
pub enum DecisionRequiredParts {
    Name(String),
    OneOf { one_of: Vec<String> },
}

impl DecisionRequiredParts {
    pub(crate) fn parts(&self) -> &[String] {
        match self {
            Self::Name(name) => slice::from_ref(name),
            Self::OneOf { one_of } => one_of,
        }
    }
}

#[derive(Clone, Debug, Default, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct LeaveHandoffs {
    #[builder(default = BTreeMap::new())]
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub goals: BTreeMap<String, String>,
    #[builder(default = None)]
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    pub requests: Option<String>,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct ApprovalFileRef {
    pub id: String,
    pub version_id: String,
    pub version_number: i64,
    pub name: String,
    #[builder(default = None)]
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    pub size_bytes: Option<i64>,
    #[builder(default = None)]
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    pub file_kind: Option<String>,
}

/// A rendered approval row, carrying catalog metadata when the Host supplied coded text.
#[derive(Clone, Debug, Deserialize, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct ApprovalValueView {
    pub name: String,
    #[builder(default = None)]
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    pub name_code: Option<String>,
    #[builder(default = None)]
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    pub name_values: Option<Map<String, Value>>,
    pub value: String,
    #[builder(default = None)]
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    pub value_code: Option<String>,
    #[builder(default = None)]
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    pub value_values: Option<Map<String, Value>>,
}

impl From<ApprovalValue> for ApprovalValueView {
    fn from(item: ApprovalValue) -> Self {
        Self {
            name: item.name,
            name_code: None,
            name_values: None,
            value: item.value,
            value_code: None,
            value_values: None,
        }
    }
}

/// A rendered `if_no_answer` block, carrying catalog metadata when the Host supplied coded text.
#[derive(Clone, Debug, Deserialize, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct RequestIfNoAnswer {
    pub text: String,
    #[builder(default = None)]
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    pub text_code: Option<String>,
    #[builder(default = None)]
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    pub text_values: Option<Map<String, Value>>,
    pub by: ApiTime,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct ApprovalWords {
    #[builder(default = None)]
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    pub gate: Option<String>,
    #[builder(default = None)]
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    pub gate_wording: Option<String>,
    pub action: String,
    #[builder(default = None)]
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    pub action_code: Option<String>,
    #[builder(default = None)]
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    pub action_values: Option<Map<String, Value>>,
    pub values: Vec<ApprovalValueView>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub meanwhile: Option<String>,
    #[builder(default = None)]
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    pub meanwhile_code: Option<String>,
    #[builder(default = None)]
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    pub meanwhile_values: Option<Map<String, Value>>,
    #[builder(default = None)]
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    pub file: Option<ApprovalFileRef>,
    #[builder(default = None)]
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    pub leave_handoffs: Option<LeaveHandoffs>,
    /// The server worded `action` and `values` for a change it makes itself, not the asker.
    #[builder(default = false)]
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub server_worded: bool,
    /// Lorebay or its host performs an action itself when this approval is granted.
    #[builder(default = false)]
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub server_acted: bool,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct QuestionWords {
    pub question: String,
    #[builder(default = None)]
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    pub question_code: Option<String>,
    #[builder(default = None)]
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    pub question_values: Option<Map<String, Value>>,
    pub options: Vec<RequestOption>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub why: Option<String>,
    #[builder(default = None)]
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    pub why_code: Option<String>,
    #[builder(default = None)]
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    pub why_values: Option<Map<String, Value>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub meanwhile: Option<String>,
    #[builder(default = None)]
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    pub meanwhile_code: Option<String>,
    #[builder(default = None)]
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    pub meanwhile_values: Option<Map<String, Value>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub if_no_answer: Option<RequestIfNoAnswer>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub take_option_id: Option<String>,
}

#[derive(Clone, Debug, Deserialize, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct RequestOption {
    pub id: String,
    pub label: String,
    #[builder(default = None)]
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    pub label_code: Option<String>,
    #[builder(default = None)]
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    pub label_values: Option<Map<String, Value>>,
    pub recommended: bool,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct RequestResolution {
    /// None where a server approved the request itself.
    #[schema(required = true)]
    pub by: Option<PersonRequestPerson>,
    pub resolved_at: ApiTime,
    pub channel: String,
    /// Null, with no values, where `channel` names none.
    #[schema(required = true)]
    pub channel_code: Option<String>,
    pub channel_values: Map<String, Value>,
    pub decision: String,
    pub outcome: String,
    #[builder(default = None)]
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    pub outcome_code: Option<String>,
    #[builder(default = None)]
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    pub outcome_values: Option<Map<String, Value>>,
    /// The outcome only names the decision.
    #[builder(default = None)]
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    pub outcome_bare: Option<bool>,
    /// The outcome already says who took the decision back.
    #[builder(default = None)]
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    pub outcome_names_take_back: Option<bool>,
    /// The visible detail that follows a result decline in the receipt.
    #[builder(default = None)]
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    pub result_decline_detail: Option<String>,
    /// The approval dropped its goal.
    #[builder(default = None)]
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    pub drops_goal: Option<bool>,
    /// The owner edited the goal proposal or change before approving it.
    #[builder(default = None)]
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    pub edited: Option<bool>,
    pub version: i64,
    pub bound: DecisionBound,
    #[schema(required = true)]
    pub relay: Option<RequestRelay>,
    #[schema(required = true)]
    pub not_me: Option<super::NotMe>,
}

#[derive(Clone, Debug, Serialize, ToSchema)]
pub struct RequestRelay {
    pub agent: PersonRequestPerson,
    pub sponsor: PersonRequestPerson,
    pub vendor: crate::RelayVendor,
    pub sign_in: RelaySignInRef,
    pub quote: Option<String>,
    /// The Question option the agent mapped the words to.
    #[schema(required = true)]
    pub mapped_option: Option<RelayOption>,
    #[schema(required = true)]
    pub attribution: Option<String>,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct ProposalRelay {
    pub channel: String,
    pub channel_code: String,
    pub channel_values: Map<String, Value>,
    pub relay: RequestRelay,
    #[builder(default = None)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub not_me: Option<super::NotMe>,
    #[builder(default = None)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub not_me_command: Option<String>,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct RelayOption {
    pub id: String,
    pub label: String,
    #[builder(default = None)]
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    pub label_code: Option<String>,
    #[builder(default = None)]
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    pub label_values: Option<Map<String, Value>>,
}

#[derive(Clone, Debug, Serialize, ToSchema)]
pub struct RelaySignInRef {
    pub id: String,
    pub tool: RelayTool,
}

#[derive(Clone, Debug, Serialize, ToSchema)]
pub struct RelayTool {
    pub name: String,
    #[schema(required = true)]
    pub version: Option<String>,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct RequestHold {
    pub id: String,
    pub kind: String,
    /// The option of a held pick.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub option: Option<HeldOption>,
    /// The decision a held Not me voids.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub decision: Option<String>,
    pub deadline: ApiTime,
    pub server_time: ApiTime,
    pub state: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub beaten_by: Option<RequestBeaten>,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct HeldOption {
    pub id: String,
    pub label: String,
    #[builder(default = None)]
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    pub label_code: Option<String>,
    #[builder(default = None)]
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    pub label_values: Option<Map<String, Value>>,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct RequestBeaten {
    pub by: PersonRequestPerson,
    pub channel: String,
    #[schema(required = true)]
    pub channel_code: Option<String>,
    pub channel_values: Map<String, Value>,
    pub at: ApiTime,
}

#[derive(Clone, Debug, Serialize, TypedBuilder, ToSchema)]
#[builder(field_defaults(setter(into)))]
pub struct RequestDecision {
    pub operation: String,
    pub label: String,
    pub required_parts: Vec<DecisionRequiredParts>,
    pub bound: DecisionBound,
    pub requires_step_up: bool,
    pub channel_limit: String,
}

#[derive(Clone, Debug, Serialize, TypedBuilder, ToSchema)]
#[builder(field_defaults(setter(into)))]
pub struct RequestReceipts {
    #[schema(required = true)]
    pub picked_up_at: Option<ApiTime>,
    #[schema(required = true)]
    pub addressed: Option<Value>,
}

#[derive(Clone, Debug, Serialize, TypedBuilder, ToSchema)]
#[builder(field_defaults(setter(into)))]
pub struct RequestHeldUp {
    pub id: String,
    pub key: String,
    #[schema(required = true)]
    pub short_link: Option<String>,
}

#[derive(Clone, Debug, Serialize, TypedBuilder, ToSchema)]
#[builder(field_defaults(setter(into)))]
pub struct RequestAcknowledgement {
    pub by: ApiTime,
    pub relayed: bool,
    #[schema(required = true)]
    pub not_me: Option<Value>,
}

#[derive(Clone, Copy, Debug, Serialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum RequestHandOffKind {
    HandOff,
    PassedOn,
    Reassigned,
}

#[derive(Clone, Debug, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct RequestHandOff {
    pub kind: RequestHandOffKind,
    pub from: Option<PersonRequestPerson>,
    pub to: Option<PersonRequestPerson>,
    pub by: Option<PersonRequestPerson>,
    pub reason: String,
    #[builder(default = None)]
    pub reason_code: Option<String>,
    #[builder(default = None)]
    pub reason_values: Option<Value>,
    pub at: i64,
    pub not_me: Option<Value>,
}

#[derive(Clone, Debug, Serialize, TypedBuilder, ToSchema)]
#[builder(field_defaults(setter(into)))]
pub struct RequestFold {
    pub id: String,
    pub count: i64,
}

#[derive(Clone, Debug, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct PersonRequestEntry {
    pub kind: String,
    pub id: String,
    pub key: Option<String>,
    pub short_link: Option<String>,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub path: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub title: String,
    #[builder(default = None)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title_code: Option<String>,
    #[builder(default = None)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title_values: Option<Map<String, Value>>,
    pub version: Option<i64>,
}

#[derive(Clone, Debug, Serialize, TypedBuilder, ToSchema)]
#[builder(field_defaults(setter(into)))]
pub struct PersonRequestPerson {
    pub id: String,
    pub name: String,
    /// Present only when the person has left or was removed from the tenant.
    #[builder(default = false)]
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub former: bool,
}

#[derive(Clone, Debug, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct RequestAssignment {
    pub from: Option<PersonRequestPerson>,
    pub to: Option<PersonRequestPerson>,
    pub by: Option<PersonRequestPerson>,
    pub cause: String,
    pub reason: Option<String>,
    pub at: i64,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum ProposalEditState {
    Edited,
    #[default]
    Unchanged,
}

impl ProposalEditState {
    pub const fn is_edited(self) -> bool {
        matches!(self, Self::Edited)
    }

    pub const fn is_unchanged(&self) -> bool {
        matches!(self, Self::Unchanged)
    }
}

pub(super) fn proposal_difference_for(
    details: &PersonRequestListItem,
    proposal_id: &str,
) -> Vec<String> {
    match &details.words {
        Some(RequestWords::Proposal(words)) => words
            .proposals
            .iter()
            .find(|item| item.id == proposal_id)
            .map(|item| item.difference.clone())
            .unwrap_or_default(),
        _ => Vec::new(),
    }
}

impl Serialize for ProposalEditState {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_bool(self.is_edited())
    }
}

/// Who erased a proposal's words and when; a restored backup may not retain that person.
#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct KnowledgeProposalErasure {
    pub line: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub by: Option<PersonRequestPerson>,
    pub at: ApiTime,
}

impl KnowledgeProposalErasure {
    /// A read's replacement for the erased words, including after a backup restore.
    pub fn words(&self) -> Message {
        let date = self.at.0.format("%b %-d").to_string();
        match &self.by {
            Some(by) => message!(
                messages,
                "knowledge-proposal-erased",
                person = MessageValue::Text(by.name.clone()),
                date = MessageValue::Text(date)
            ),
            None => message!(
                messages,
                "knowledge-proposal-erased-unknown",
                date = MessageValue::Text(date)
            ),
        }
    }
}

#[derive(Clone, Debug, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
#[expect(
    clippy::struct_excessive_bools,
    reason = "each flag is an independent field of the answer"
)]
pub struct KnowledgeProposal {
    #[builder(default = None)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub relayed: Option<ProposalRelay>,
    /// The recorded channel for a decision made directly.
    #[builder(default = None)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub channel: Option<String>,
    #[builder(default = None)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub channel_code: Option<String>,
    #[builder(default = Map::new())]
    #[serde(skip_serializing_if = "Map::is_empty")]
    pub channel_values: Map<String, Value>,
    #[builder(default = None)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub erased: Option<KnowledgeProposalErasure>,
    #[builder(default = None)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub taken_back_by: Option<String>,
    pub id: String,
    pub action: PersonRequestAction,
    pub status: PersonRequestStatus,
    pub target: PersonRequestEntry,
    pub revision: i64,
    pub hash: String,
    pub requested_by: String,
    pub requester_agent_id: Option<String>,
    pub requester_agent_name: Option<String>,
    pub reviser_agent_id: Option<String>,
    pub reviser_agent_name: Option<String>,
    pub revised_by: Option<String>,
    pub revised_at: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub outdated: Option<bool>,
    pub new_path: Option<String>,
    pub new_name: Option<String>,
    pub proposed_title: String,
    pub clear_name: bool,
    pub new_summary: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub new_content: Option<String>,
    pub rule_change: bool,
    #[builder(default = None)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub viewed: Option<bool>,
    pub new_rule: Option<bool>,
    pub base_version: Option<i64>,
    pub rationale: Option<String>,
    pub base_path: Option<String>,
    pub base_name: Option<String>,
    pub base_name_explicit: bool,
    pub decided_by: Option<String>,
    /// Present only when the decider has left or was removed from the tenant.
    #[builder(default = false)]
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub decided_by_former: bool,
    pub decided_at: Option<i64>,
    #[builder(default = None)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub approval_mark: Option<String>,
    #[builder(default = ProposalEditState::Unchanged)]
    #[serde(skip_serializing_if = "ProposalEditState::is_unchanged")]
    pub edited: ProposalEditState,
    pub reject_reason: Option<String>,
    pub decline_reason: Option<DeclineReason>,
    pub decline_duplicate_of: Option<DuplicateEntryRef>,
    pub decisions: Vec<RequestDecision>,
    pub created_at: i64,
    /// The files the change attaches and removes, as this reader may see them.
    #[builder(default = Vec::new())]
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub attached: Vec<KnowledgeProposalEntryFile>,
    #[builder(default = Vec::new())]
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub removed: Vec<KnowledgeProposalEntryFile>,
}

#[derive(Clone, Copy, Debug, Serialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum RequestState {
    Open,
    Resolved,
    Stale,
    Withdrawn,
}

#[derive(Clone, Debug, Serialize, ToSchema)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum RequestAsker {
    Agent {
        id: String,
        name: String,
        sponsor: PersonRequestPerson,
        #[serde(skip_serializing_if = "Option::is_none")]
        #[schema(nullable = false)]
        vendor: Option<KnowledgeProposalVendor>,
    },
    Person {
        id: String,
        name: String,
        #[serde(skip_serializing_if = "std::ops::Not::not")]
        former: bool,
    },
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct TakenBackRequestDecision {
    #[schema(value_type = String)]
    pub id: Uuid,
    pub outcome: String,
    #[builder(default = None)]
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    pub outcome_code: Option<String>,
    #[builder(default = None)]
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    pub outcome_values: Option<Map<String, Value>>,
    pub voided_by: PersonRequestPerson,
}

#[derive(Clone, Debug, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct PersonRequestListItem {
    #[builder(default = Vec::new())]
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub taken_back_decisions: Vec<TakenBackRequestDecision>,
    pub cause: Option<String>,
    pub reason: Option<String>,
    pub reason_code: Option<String>,
    pub reason_values: Option<serde_json::Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub agent_join: Option<crate::AgentAdmission>,
    pub decisions: Vec<RequestDecision>,
    #[builder(default = None)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub deciders: Option<Vec<PersonRequestPerson>>,
    pub words: Option<RequestWords>,
    /// Whether the operator erased this Question's prompt or an option label, independent of state.
    #[builder(default = false)]
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub words_removed: bool,
    /// Says why nothing is left to change, to the parties of a request still open.
    #[builder(default = None)]
    pub already_holds: Option<String>,
    #[builder(default = None)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub already_holds_code: Option<String>,
    #[builder(default = None)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub already_holds_values: Option<Map<String, Value>>,
    pub resolution: Option<RequestResolution>,
    pub receipts: Option<RequestReceipts>,
    pub hold: Option<RequestHold>,
    pub kind: String,
    pub verb: String,
    pub space: Option<SpaceIdentity>,
    pub blocking: bool,
    pub holds_up: Vec<RequestHeldUp>,
    pub due: Option<ApiTime>,
    pub acknowledged: Option<RequestAcknowledgement>,
    pub hand_offs: Vec<RequestHandOff>,
    pub held_space_detail: Option<String>,
    pub fold: Option<RequestFold>,
    pub agent_open_count: Option<i64>,
    pub check_id: Option<Uuid>,
    pub task: Option<RequestTaskRef>,
    /// The title of the source task when the reader may open it.
    #[serde(skip)]
    #[builder(default = None)]
    pub source_task_title: Option<String>,
    /// Whether the request's target task was deleted.
    #[serde(skip)]
    #[builder(default = false)]
    pub source_task_deleted: bool,
    pub id: String,
    pub key: Option<String>,
    pub short_link: Option<String>,
    pub status: PersonRequestStatus,
    pub state: RequestState,
    pub asker: RequestAsker,
    pub asked_at: ApiTime,
    pub requested_by: String,
    pub requester_agent_id: Option<String>,
    pub requester_agent_name: Option<String>,
    pub waits_on: Option<PersonRequestPerson>,
    pub target: Option<PersonRequestEntry>,
    pub proposals: Vec<KnowledgeProposal>,
    pub assignments: Vec<RequestAssignment>,
    pub created_at: i64,
    /// Who last opened it, which no answer gives.
    #[serde(skip)]
    #[builder(default = None)]
    pub(super) opened_by: Option<Uuid>,
    /// An Achievement request's title as it prints, which its words don't hold.
    #[serde(skip)]
    #[builder(default = None)]
    pub(super) achievement_title: Option<String>,
    /// Set on a goal decision, true for a change; `kind` names both `proposal`.
    #[serde(skip)]
    #[builder(default = None)]
    pub(super) goal_change: Option<bool>,
    /// Projected decision or stale time, used when a caller still holds the pre-projection row.
    #[serde(skip)]
    #[builder(default = None)]
    pub(super) decided_at: Option<i64>,
}

#[derive(Clone, Debug, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct RequestTaskRef {
    pub task_id: String,
    pub key: String,
    pub short_link: Option<String>,
    pub state: String,
}

pub async fn list_person_requests(
    state: &LibraryState,
    caller: &Caller,
    space: &str,
    options: PageOptions,
    filters: PersonRequestFilters,
) -> Result<Page<PersonRequestListItem>, PersonRequestError> {
    options.validate(state.settings().core.pages.largest)?;
    TaskKeyword::check_length(filters.keyword.as_ref(), state.settings().core.texts.search)
        .map_err(PersonRequestError::KeywordTooLong)?;
    state
        .run_read(
            caller,
            "list_requests",
            CallTarget::Space(space),
            async |handle| request_page(state, handle, caller, space, (options, &filters)).await,
        )
        .await
}

async fn request_page(
    state: &LibraryState,
    handle: OperationHandle<'_>,
    caller: &Caller,
    space: &str,
    (options, filters): (PageOptions, &PersonRequestFilters),
) -> Result<Page<PersonRequestListItem>, PersonRequestError> {
    let keyword = filters.keyword.as_ref().map(TaskKeyword::as_str);
    let space = check_space(OperationAccess::Read(handle), caller, space, READ_ROLES).await?;
    let space_id = space.space.id.to_string();
    let binding = request_list_binding(&space_id, filters, caller)?;
    let (audience, after) = request_list_position(
        (handle, state),
        caller,
        (&space_id, filters),
        &binding,
        options.cursor.as_deref(),
    )
    .await?;
    let now = live_database_now(handle.transaction()).await?;
    let reopened = super::goals::reopened_gates(
        handle.transaction(),
        super::goals::GateScope::Space(space.space.id),
        now,
    )
    .await?;
    let mut rows = PersonRequestRepository::builder()
        .token_space(caller.token_space())
        .connection(handle.transaction())
        .build()
        .list(PersonRequestListRequest {
            space: &space_id,
            now,
            status: if audience == RequestAudience::SharedChannel {
                Some("pending")
            } else {
                filters.status.map(PersonRequestStatus::as_str)
            },
            keyword,
            after,
            limit: options.page_size + 1,
            reopened_gates: &reopened,
        })
        .await?;
    let more = rows.len() > options.page_size as usize;
    rows.truncate(options.page_size as usize);
    let next_cursor = rows
        .last()
        .filter(|_| more)
        .map(|row| request_cursor(&binding, row, audience))
        .transpose()?;
    let projection = (RequestProjectionMode::Summary, now);
    let items = project_requests_at(
        (handle, state),
        &caller.tenant_id,
        Some(caller),
        &rows,
        projection,
    )
    .await?;
    Ok(Page { items, next_cursor })
}

fn request_list_binding(
    space_id: &str,
    filters: &PersonRequestFilters,
    caller: &Caller,
) -> Result<CursorBinding, PersonRequestError> {
    let keyword = filters.keyword.as_ref().map(TaskKeyword::as_str);
    let scope =
        serde_json::to_string(&(space_id, filters.status, keyword)).map_err(anyhow::Error::from)?;
    // Version 3 binds to the space ID so a rename keeps cursors working.
    Ok(cursor_binding(
        format!("requests:{}", sha256_hex(&scope)),
        3,
        caller,
    ))
}

async fn request_list_position(
    (handle, state): (OperationHandle<'_>, &LibraryState),
    caller: &Caller,
    (space, filters): (&str, &PersonRequestFilters),
    binding: &CursorBinding,
    cursor: Option<&str>,
) -> Result<(RequestAudience, Option<PersonRequestAfter>), PersonRequestError> {
    let tx = handle.transaction();
    let audience = if conceals_request_details(state, tx, caller)
        .await
        .map_err(audience_refusal)?
    {
        RequestAudience::SharedChannel
    } else {
        RequestAudience::Direct
    };
    if audience == RequestAudience::SharedChannel
        && (filters.keyword.is_some() || filters.status.is_some())
    {
        return Err(PersonRequestError::Validation {
            field: if filters.keyword.is_some() {
                "keyword"
            } else {
                "status"
            },
            detail: agent_only("Shared-channel sign-ins cannot select concealed request details."),
        });
    }
    let Some(position) = decode_keyset(binding, cursor, PersonRequestError::InvalidCursor)? else {
        return Ok((audience, None));
    };
    if audience == RequestAudience::SharedChannel {
        if position.sort_key != SortKey::Integer(0) {
            return Err(PersonRequestError::InvalidCursor);
        }
        let row = PersonRequestRepository::builder()
            .token_space(caller.token_space())
            .connection(tx)
            .build()
            .read(space, ItemRef::Id(&position.id.to_string()))
            .await?
            .ok_or(PersonRequestError::InvalidCursor)?;
        return Ok((
            audience,
            Some(PersonRequestAfter {
                created_at: wire_time(row.created_at),
                number: row.number.ok_or(PersonRequestError::InvalidCursor)?,
            }),
        ));
    }
    let SortKey::Text(value) = position.sort_key else {
        return Err(PersonRequestError::InvalidCursor);
    };
    let after = serde_json::from_str::<PersonRequestAfter>(&value)
        .ok()
        .filter(|value| value.number > 0 && valid_wire_time(value.created_at))
        .map(Some)
        .ok_or(PersonRequestError::InvalidCursor)?;
    Ok((audience, after))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum RequestProjectionMode<'a> {
    /// A waiting arrival projected only while the agent still holds an active membership.
    ActiveAgentSummary,
    /// A list read as the agent's sponsor, for this agent.
    AgentSummary(&'a Caller),
    Full,
    /// Single-request reads that show the caller's own unapproved edit of a Rule change.
    FullWithHeldEdits,
    Inbox,
    Summary,
}

impl<'a> RequestProjectionMode<'a> {
    /// Whose eyes the rows are read with.
    fn reader(self, caller: Option<&'a Caller>) -> Option<&'a Caller> {
        match self {
            Self::AgentSummary(agent) => Some(agent),
            Self::ActiveAgentSummary
            | Self::Full
            | Self::FullWithHeldEdits
            | Self::Inbox
            | Self::Summary => caller,
        }
    }
}

pub(super) async fn project_requests(
    (handle, state): (OperationHandle<'_>, &LibraryState),
    tenant: &str,
    caller: Option<&Caller>,
    rows: &[space_person_request::Model],
    mode: RequestProjectionMode<'_>,
) -> Result<Vec<PersonRequestListItem>, PersonRequestError> {
    let now = live_database_now(handle.transaction()).await?;
    // Boxed, or a knowledge write served over HTTP overflows a debug build's 2 MiB stack.
    boxed(|| project_requests_at((handle, state), tenant, caller, rows, (mode, now))).await
}

pub(super) async fn project_requests_at(
    (handle, state): (OperationHandle<'_>, &LibraryState),
    tenant: &str,
    caller: Option<&Caller>,
    rows: &[space_person_request::Model],
    (mode, now): (RequestProjectionMode<'_>, DateTime<Utc>),
) -> Result<Vec<PersonRequestListItem>, PersonRequestError> {
    if rows.is_empty() {
        return Ok(Vec::new());
    }
    project_nonempty_requests((handle, state), tenant, caller, rows, (mode, now)).await
}

async fn project_nonempty_requests(
    (handle, state): (OperationHandle<'_>, &LibraryState),
    tenant: &str,
    caller: Option<&Caller>,
    rows: &[space_person_request::Model],
    (mode, now): (RequestProjectionMode<'_>, DateTime<Utc>),
) -> Result<Vec<PersonRequestListItem>, PersonRequestError> {
    let (reader, ids): (_, Vec<_>) = (mode.reader(caller), rows.iter().map(|r| r.id).collect());
    let (holds, picks) = project_picks(handle.transaction(), &ids, now).await?;
    let rows = &computed_requests(handle.transaction(), rows, &holds, &picks).await?;
    let history_ctx = (mode, reader, tenant);
    let mut history =
        projection_history((handle, state), history_ctx, rows, (&ids, &holds, &picks)).await?;
    let (verdicts, results, decline_tasks) = result_verdicts((handle, state), caller, rows).await?;
    let (relays, not_me) = projection_relays(
        (handle, state),
        tenant,
        reader,
        (rows, &holds, mode),
        &history.children,
    )
    .await?;
    let rosters = decider_rosters(handle.transaction(), tenant, reader, rows, mode).await?;
    let (goals, goal_pursuits) = goals_and_pursuits(handle, rows, &relays).await?;
    let mut people = projection_people(rows, &history, &goals);
    extend_projection_people(&mut people, rows, (&holds, &verdicts, &relays, &rosters));
    let (names, former) = names_and_former(handle.transaction(), tenant, &people).await?;
    let ctx = (tenant, caller, reader);
    let tail_refs = (
        &relays,
        history.children.as_slice(),
        &mut history.linkable_entries,
    );
    let tail = load_projection_tail((handle, state), ctx, rows, tail_refs, (mode, now)).await?;
    let data = ProjectionData {
        relays: &relays,
        not_me: &not_me,
        settings: state.settings(),
        holds: &holds,
        picks: &picks,
        now,
        history: &history,
        rosters: &rosters,
        erase_targets: &tail.erase,
        names: &names,
        former: &former,
        viewed: &tail.viewed,
        roles: &tail.roles,
        spaces: &tail.spaces,
        private: &tail.private,
        attached: &tail.attached,
        tasks: &tail.tasks,
        goals: &goals,
        goal_pursuits: &goal_pursuits,
        results: &results,
        verdicts: &verdicts,
        decline_tasks: &decline_tasks,
        extras: &tail.extras,
        approval_files: &tail.approval_files,
        caller,
        mode,
    };
    project_and_read_changes((handle, state), reader, &data.into_projection(), rows).await
}

type ChildProposalList = [(proposal::Model, Option<entry::Model>)];

struct ProjectionTail {
    spaces: HashMap<Uuid, SpaceIdentity>,
    private: HashSet<Uuid>,
    roles: HashMap<Uuid, Option<SpaceRole>>,
    tasks: HashMap<Uuid, space_task::Model>,
    attached: HashMap<Uuid, Vec<Uuid>>,
    extras: RequestExtras,
    erase: EraseTargets,
    viewed: HashMap<Uuid, String>,
    approval_files: HashMap<Uuid, ApprovalFileRef>,
}

async fn load_approval_files(
    (tx, state): (&DatabaseTransaction, &LibraryState),
    (tenant, reader): (&str, Option<&Caller>),
    rows: &[space_person_request::Model],
) -> Result<HashMap<Uuid, ApprovalFileRef>, PersonRequestError> {
    let (Some(reader), Some(tenant_id)) = (reader, stored_id(tenant)) else {
        return Ok(HashMap::new());
    };
    let refs: Vec<(Uuid, Uuid, Uuid)> = rows
        .iter()
        .filter_map(|row| {
            stored_approval_file(row).map(|(file_id, version_id)| (row.id, file_id, version_id))
        })
        .collect();
    if refs.is_empty() {
        return Ok(HashMap::new());
    }
    let version_ids: Vec<Uuid> = refs.iter().map(|(_, _, version_id)| *version_id).collect();
    let by_version =
        readable_approval_versions((tx, state), reader, (tenant_id, &version_ids)).await?;
    Ok(refs
        .into_iter()
        .filter_map(|(request_id, file_id, version_id)| {
            let (version, name) = by_version.get(&version_id)?;
            if version.file_id != file_id {
                return None;
            }
            Some((
                request_id,
                ApprovalFileRef {
                    id: file_id.to_string(),
                    version_id: version.id.to_string(),
                    version_number: version.version_number.unwrap_or(1),
                    file_kind: file_kind(name).map(|kind| kind.as_str().to_owned()),
                    size_bytes: version.size,
                    name: name.clone(),
                },
            ))
        })
        .collect())
}

async fn readable_approval_versions(
    (tx, state): (&DatabaseTransaction, &LibraryState),
    reader: &Caller,
    (tenant_id, version_ids): (Uuid, &[Uuid]),
) -> Result<HashMap<Uuid, (space_agent_file_version::Model, String)>, PersonRequestError> {
    let fut: Pin<Box<dyn Future<Output = _> + Send>> = Box::pin(readable_versions(
        (tx, state),
        reader,
        "list_requests",
        (tenant_id, version_ids),
    ));
    let readable = fut
        .await
        .map_err(|error| anyhow::anyhow!(error.to_string()))?;
    let pairs: Vec<(String, String)> = readable
        .iter()
        .map(|(version, _)| (version.space_id.to_string(), version.file_id.to_string()))
        .collect();
    let allowed_fut: Pin<Box<dyn Future<Output = _> + Send>> = Box::pin(allowed_space_files(
        state,
        tx,
        reader,
        pairs
            .iter()
            .map(|(space, file)| (space.as_str(), file.as_str())),
    ));
    let (allowed_spaces, allowed_files) = allowed_fut
        .await
        .map_err(|error| anyhow::anyhow!(error.to_string()))?;
    Ok(readable
        .into_iter()
        .filter(|(version, _)| {
            allowed_spaces.contains(&version.space_id.to_string())
                && allowed_files.contains(&version.file_id.to_string())
        })
        .map(|(version, name)| (version.id, (version, name)))
        .collect())
}

async fn load_projection_tail(
    (handle, state): (OperationHandle<'_>, &LibraryState),
    ctx: (&str, Option<&Caller>, Option<&Caller>),
    rows: &[space_person_request::Model],
    (relays, children, linkable_entries): (
        &HashMap<Uuid, relay::Model>,
        &ChildProposalList,
        &mut HashSet<Uuid>,
    ),
    (mode, now): (RequestProjectionMode<'_>, DateTime<Utc>),
) -> Result<ProjectionTail, PersonRequestError> {
    let ((spaces, private), roles, tasks, attached) =
        projection_context(handle, ctx.1, rows, mode).await?;
    let extras = load_request_extras((handle, state), ctx, (rows, relays), (mode, now)).await?;
    let erase =
        load_erase_targets((handle, state), ctx, (rows, mode, &roles), linkable_entries).await?;
    let viewed = load_viewed_proposals(handle.transaction(), ctx.0, ctx.2, children).await?;
    let approval_files =
        load_approval_files((handle.transaction(), state), (ctx.0, ctx.2), rows).await?;
    Ok(ProjectionTail {
        spaces,
        private,
        roles,
        tasks,
        attached,
        extras,
        erase,
        viewed,
        approval_files,
    })
}

async fn load_viewed_proposals(
    tx: &DatabaseTransaction,
    tenant: &str,
    reader: Option<&Caller>,
    children: &[(proposal::Model, Option<entry::Model>)],
) -> Result<HashMap<Uuid, String>, DbErr> {
    let Some(person_reader) = reader.filter(|caller| !caller.is_agent()) else {
        return Ok(HashMap::new());
    };
    if children.is_empty() {
        return Ok(HashMap::new());
    }
    let (Some(tenant_uuid), Some(person_uuid)) =
        (stored_id(tenant), stored_id(person_reader.person_id()))
    else {
        return Ok(HashMap::new());
    };
    let proposal_ids: Vec<Uuid> = children.iter().map(|(child, _)| child.id).collect();
    crate::repository::KnowledgeProposalViewRepository::builder()
        .connection(tx)
        .build()
        .viewed_for(tenant_uuid, person_uuid, &proposal_ids)
        .await
}

async fn project_and_read_changes(
    (handle, state): (OperationHandle<'_>, &LibraryState),
    reader: Option<&Caller>,
    projection: &RequestProjection<'_>,
    rows: &[space_person_request::Model],
) -> Result<Vec<PersonRequestListItem>, PersonRequestError> {
    // Boxed for the same stack: this layer is on that write's path.
    let parents = boxed(|| project_parents((handle, state), reader, projection, rows));
    let mut items = parents.await?;
    // Per row: each change reads its own effects, and few are pending at once.
    for row in rows.iter().filter(|row| projection.reads_change(row)) {
        let Some(item) = items.iter_mut().find(|item| item.id == row.id.to_string()) else {
            continue;
        };
        if let Some(reader) = reader {
            boxed(|| read_change((handle, state), reader, row, item)).await?;
        }
    }
    Ok(items)
}

struct ProjectionData<'a> {
    relays: &'a HashMap<Uuid, relay::Model>,
    not_me: &'a HashMap<super::DecisionTarget, super::NotMeRead>,
    settings: &'a LibrarySettings,
    holds: &'a [space_request_hold::Model],
    picks: &'a HashMap<Uuid, EffectivePick>,
    now: DateTime<Utc>,
    history: &'a RequestHistory,
    rosters: &'a HashMap<Uuid, Vec<member::Model>>,
    erase_targets: &'a EraseTargets,
    names: &'a HashMap<String, String>,
    former: &'a HashSet<String>,
    viewed: &'a HashMap<Uuid, String>,
    roles: &'a HashMap<Uuid, Option<SpaceRole>>,
    spaces: &'a HashMap<Uuid, SpaceIdentity>,
    private: &'a HashSet<Uuid>,
    attached: &'a HashMap<Uuid, Vec<Uuid>>,
    tasks: &'a HashMap<Uuid, space_task::Model>,
    goals: &'a HashMap<Uuid, space_goal::Model>,
    goal_pursuits: &'a HashMap<Uuid, Vec<space_goal_pursuit::Model>>,
    results: &'a HashMap<Uuid, space_task_result::Model>,
    verdicts: &'a HashMap<Uuid, space_task_verdict::Model>,
    decline_tasks: &'a HashMap<Uuid, ParentTask>,
    extras: &'a RequestExtras,
    approval_files: &'a HashMap<Uuid, ApprovalFileRef>,
    caller: Option<&'a Caller>,
    mode: RequestProjectionMode<'a>,
}

impl<'a> ProjectionData<'a> {
    fn into_projection(self) -> RequestProjection<'a> {
        RequestProjection {
            erased: &self.extras.5,
            relays: self.relays,
            not_me: self.not_me,
            settings: self.settings,
            holds: self.holds,
            picks: self.picks,
            now: self.now,
            approvals: &self.history.approvals,
            rosters: self.rosters,
            agents: &self.extras.0,
            bare_agents: &self.extras.1,
            vendor_marks: &self.extras.2,
            children: &self.history.children,
            versions: &self.history.versions,
            differences: &self.history.differences,
            duplicates: &self.history.duplicates,
            linkable_entries: &self.history.linkable_entries,
            erase_targets: self.erase_targets,
            assignments: &self.history.assignments,
            names: self.names,
            former: self.former,
            viewed: self.viewed,
            roles: self.roles,
            spaces: self.spaces,
            private: self.private,
            attached: self.attached,
            tasks: self.tasks,
            goals: self.goals,
            goal_pursuits: self.goal_pursuits,
            results: self.results,
            verdicts: self.verdicts,
            decline_tasks: self.decline_tasks,
            agent_counts: &self.extras.3,
            approval_files: self.approval_files,
            caller: self.caller,
            mode: self.mode,
            leave_projection: &self.extras.4,
            viewer_joins: &self.extras.6,
        }
    }
}

fn apply_held_edits(
    mode: RequestProjectionMode<'_>,
    reader: Option<&Caller>,
    children: &mut [(proposal::Model, Option<entry::Model>)],
) {
    if mode != RequestProjectionMode::FullWithHeldEdits {
        return;
    }
    for (child, entry) in children {
        if let Cow::Owned(overlaid) = held_edit::seen(child, reader, entry.as_ref()) {
            *child = overlaid;
        }
    }
}

fn project_parent_row(
    projection: &RequestProjection<'_>,
    row: &space_person_request::Model,
    (readable, readable_goals, browser_title): (&HashSet<Uuid>, &HashSet<Uuid>, bool),
) -> Result<PersonRequestListItem, PersonRequestError> {
    let mut read = row.clone();
    let as_reader = projection.mode.reader(projection.caller);
    withhold_change_words(&mut read, as_reader.is_some_and(|r| is_party(r, row)));
    let mut item = projection.parent(&read, readable_goals)?;
    projection.word_change(&mut item, row)?;
    let title = projection.source_task_title(row, readable);
    if let (Some(task), Some(target)) = (&item.task, &mut item.target)
        && target.kind == "task"
        && target.id == task.task_id
    {
        target.title = title.clone().unwrap_or_else(|| task.key.clone());
    }
    if let Some(id) = row.goal_id
        && !readable_goals.contains(&id)
        && let Some(target) = &mut item.target
        && target.kind == "goal"
        && let Some(key) = &target.key
    {
        target.title.clone_from(key);
        item.achievement_title = (row.kind == "achievement")
            .then_some(row.prompt.as_ref())
            .flatten()
            .map(|label| format!("{key}: {label}"));
    }
    if browser_title {
        item.source_task_title = title;
    }
    item.source_task_deleted =
        row.from_task_deleted && row.host_kind.is_none() && request_targets_task(&row.kind);
    Ok(item)
}

async fn project_parents(
    (handle, state): (OperationHandle<'_>, &LibraryState),
    reader: Option<&Caller>,
    projection: &RequestProjection<'_>,
    rows: &[space_person_request::Model],
) -> Result<Vec<PersonRequestListItem>, PersonRequestError> {
    let candidates = projection
        .tasks
        .values()
        .filter(|task| projection.can_read_space(task.space_id))
        .cloned()
        .collect::<Vec<_>>();
    let readable = readable_live_tasks(state, handle.transaction(), reader, &candidates).await?;
    let goals = projection
        .goals
        .values()
        .filter(|goal| projection.can_read_space(goal.space_id));
    let readable_goals =
        readable_live_goals(state.caller_policy(), handle.transaction(), reader, goals).await?;
    let browser_title = reader.is_some_and(|reader| {
        matches!(
            projection.mode,
            RequestProjectionMode::Inbox
                | RequestProjectionMode::Full
                | RequestProjectionMode::FullWithHeldEdits
        ) && !reader.is_agent()
            && reader.channel == Some(ActorChannel::Web)
    });
    let active_only = matches!(projection.mode, RequestProjectionMode::ActiveAgentSummary);
    rows.iter()
        .filter(|row| {
            !active_only
                || row
                    .space_id
                    .is_some_and(|id| projection.spaces.contains_key(&id))
        })
        .map(|row| project_parent_row(projection, row, (&readable, &readable_goals, browser_title)))
        .collect()
}

type ComparedProposals = (
    Vec<(proposal::Model, Option<entry::Model>)>,
    Vec<version::Model>,
    HashMap<Uuid, ProposalDifference>,
);

/// The proposals and versions given, with what each proposal changes in its entry.
async fn compare_proposals(
    (handle, state): (OperationHandle<'_>, &LibraryState),
    (reader, tenant): (Option<&Caller>, &str),
    (children, versions): (
        Vec<(proposal::Model, Option<entry::Model>)>,
        Vec<version::Model>,
    ),
) -> Result<ComparedProposals, PersonRequestError> {
    if children.is_empty() {
        return Ok((children, versions, HashMap::new()));
    }
    let files = super::knowledge_files::review_files(
        (handle.transaction(), state.settings(), reader),
        require_stored_id(tenant)?,
        children.iter().map(|(child, _)| child),
        &versions,
    )
    .await?;
    let limits: SpaceLimits = state.settings().core.spaces;
    // Comparing long texts takes CPU for longer than an async worker may be held.
    let compared = spawn_blocking(move || {
        let differences = children
            .iter()
            .filter_map(|(child, entry)| {
                let compared = (versions.as_slice(), limits, &files);
                let difference = proposal_difference(child, entry.as_ref()?, compared);
                Some((child.id, difference))
            })
            .collect();
        (children, versions, differences)
    })
    .await
    .map_err(anyhow::Error::from)?;
    Ok(compared)
}

type RelayedRequests = (
    HashMap<Uuid, relay::Model>,
    HashMap<super::DecisionTarget, super::NotMeRead>,
);
type ProposalRows = [(proposal::Model, Option<entry::Model>)];

#[derive(Clone, Debug, Default, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(super) struct RequestAgentNames {
    by_space: HashMap<(Uuid, Uuid), String>,
    any_space: HashMap<Uuid, String>,
}

impl RequestAgentNames {
    pub(super) fn get(&self, space: Option<Uuid>, agent: Uuid) -> Option<&String> {
        space
            .and_then(|space| self.by_space.get(&(space, agent)))
            .or_else(|| self.any_space.get(&agent))
    }

    fn require(&self, space: Option<Uuid>, agent: Uuid) -> Result<String, DbErr> {
        self.get(space, agent)
            .cloned()
            .ok_or_else(|| DbErr::Type("Missing agent membership display name".into()))
    }
}

type RequestExtras = (
    RequestAgentNames,
    RequestAgentNames,
    HashMap<Uuid, AgentVendorMark>,
    HashMap<(Uuid, Uuid), i64>,
    LeaveProjectionData,
    HashMap<Uuid, DateTimeWithTimeZone>,
    HashSet<Uuid>,
);

fn is_erase_knowledge(state: &LibraryState, row: &space_person_request::Model) -> bool {
    row.operation.as_deref().is_some_and(|operation| {
        state
            .settings()
            .control_operations
            .get(operation)
            .is_some_and(|control| control.operation() == WriteOperation::EraseKnowledge)
    })
}

async fn allowed_erase_spaces(
    tx: &DatabaseTransaction,
    space_ids: &[Uuid],
    reader: Option<&Caller>,
    reader_roles: Option<&HashMap<Uuid, Option<SpaceRole>>>,
) -> Result<HashSet<Uuid>, PersonRequestError> {
    Ok(match (reader, reader_roles) {
        (Some(_), Some(roles)) => space_ids
            .iter()
            .copied()
            .filter(|space| {
                roles
                    .get(space)
                    .and_then(Option::as_ref)
                    .is_some_and(|role| READ_ROLES.contains(role))
            })
            .collect(),
        (Some(reader), None) => readable_space_roles(tx, reader, space_ids)
            .await?
            .into_iter()
            .filter(|(_, role)| READ_ROLES.contains(role))
            .map(|(space, _)| space)
            .collect(),
        (None, _) => space_ids.iter().copied().collect(),
    })
}

#[derive(Clone, Debug, Default, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct EraseTargets {
    live: HashMap<Uuid, entry::Model>,
    proposals: HashMap<Uuid, EraseReceipt>,
    approved: HashMap<Uuid, EraseReceipt>,
}

impl EraseTargets {
    fn title(&self, request_id: Uuid, version: Option<i64>) -> String {
        self.approved
            .get(&request_id)
            .or_else(|| self.proposals.get(&request_id))
            .map(EraseReceipt::title)
            .or_else(|| {
                self.live.get(&request_id).map(|entry| {
                    EraseReceipt::from_entry(entry)
                        .with_version(version)
                        .title()
                })
            })
            .unwrap_or_else(erase_entry_prompt)
    }
}

fn erase_target_ids(
    state: &LibraryState,
    rows: &[space_person_request::Model],
) -> Vec<(Uuid, Uuid, EraseTarget)> {
    rows.iter()
        .filter(|row| is_erase_knowledge(state, row))
        .filter_map(|row| Some((row.id, row.space_id?, erase_target(row)?)))
        .collect()
}

async fn load_erase_targets(
    (handle, state): (OperationHandle<'_>, &LibraryState),
    (tenant, _, reader): (&str, Option<&Caller>, Option<&Caller>),
    (rows, mode, roles): (
        &[space_person_request::Model],
        RequestProjectionMode<'_>,
        &HashMap<Uuid, Option<SpaceRole>>,
    ),
    linkable_entries: &mut HashSet<Uuid>,
) -> Result<EraseTargets, PersonRequestError> {
    let reader_roles = (!matches!(mode, RequestProjectionMode::AgentSummary(_))).then_some(roles);
    let candidates = erase_target_ids(state, rows);
    if candidates.is_empty() {
        return Ok(EraseTargets::default());
    }
    let tx = handle.transaction();
    let spaces = erase_target_spaces(&candidates);
    let allowed = allowed_erase_spaces(tx, &spaces, reader, reader_roles).await?;
    let targets = readable_erase_targets(
        tx,
        (state.caller_policy(), reader),
        (require_stored_id(tenant)?, &allowed),
        rows,
        &candidates,
    )
    .await?;
    if state
        .settings()
        .released
        .contains(crate::SHORT_LINKS_SURFACE)
    {
        linkable_entries.extend(
            targets
                .live
                .values()
                .filter(|entry| entry.deleted_at.is_none())
                .map(|entry| entry.id),
        );
    }
    Ok(targets)
}

fn erase_target_spaces(candidates: &[(Uuid, Uuid, EraseTarget)]) -> Vec<Uuid> {
    candidates
        .iter()
        .map(|(_, space, _)| *space)
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect()
}

pub(super) async fn erase_request_titles(
    tx: &DatabaseTransaction,
    (policy, caller): (&dyn CallerPolicy, &Caller),
    tenant_id: Uuid,
    rows: &[space_person_request::Model],
) -> anyhow::Result<HashMap<Uuid, String>> {
    let candidates: Vec<_> = rows
        .iter()
        .filter_map(|row| Some((row.id, row.space_id?, erase_target(row)?)))
        .collect();
    if candidates.is_empty() {
        return Ok(HashMap::new());
    }
    let spaces = erase_target_spaces(&candidates);
    let allowed = allowed_erase_spaces(tx, &spaces, Some(caller), None).await?;
    let targets = readable_erase_targets(
        tx,
        (policy, Some(caller)),
        (tenant_id, &allowed),
        rows,
        &candidates,
    )
    .await?;
    let versions: HashMap<Uuid, i64> = rows
        .iter()
        .filter_map(|row| Some((row.id, erase_version(row)?)))
        .collect();
    Ok(candidates
        .into_iter()
        .map(|(request, _, _)| {
            (
                request,
                targets.title(request, versions.get(&request).copied()),
            )
        })
        .collect())
}

async fn readable_erase_targets(
    tx: &DatabaseTransaction,
    (policy, reader): (&dyn CallerPolicy, Option<&Caller>),
    (tenant_id, allowed_spaces): (Uuid, &HashSet<Uuid>),
    rows: &[space_person_request::Model],
    candidates: &[(Uuid, Uuid, EraseTarget)],
) -> anyhow::Result<EraseTargets> {
    if allowed_spaces.is_empty() {
        return Ok(EraseTargets::default());
    }
    let allowed_space_ids: Vec<Uuid> = allowed_spaces.iter().copied().collect();
    let entry_ids: Vec<Uuid> = candidates
        .iter()
        .filter(|(_, space, _)| allowed_spaces.contains(space))
        .filter_map(|(_, _, target)| match target {
            EraseTarget::Entry(id) => Some(*id),
            EraseTarget::Proposal(_) => None,
        })
        .collect();
    let loaded = KnowledgeRepository::builder()
        .connection(tx)
        .build()
        .published_in_spaces_by_ids(tenant_id, &allowed_space_ids, &entry_ids)
        .await?;
    let readable: HashMap<Uuid, entry::Model> =
        readable_entries_by_policy(policy, tx, reader, loaded)
            .await?
            .into_iter()
            .map(|entry| (entry.id, entry))
            .collect();
    let mapped: HashMap<Uuid, entry::Model> = candidates
        .iter()
        .filter_map(|(request, space, target)| {
            let EraseTarget::Entry(entry_id) = target else {
                return None;
            };
            let entry = readable.get(entry_id)?;
            (entry.space_id == *space).then(|| (*request, entry.clone()))
        })
        .collect();
    let proposal_candidates: Vec<_> = candidates
        .iter()
        .filter(|(_, space, _)| allowed_spaces.contains(space))
        .filter_map(|(request, space, target)| match target {
            EraseTarget::Proposal(id) => Some((*request, *space, *id)),
            EraseTarget::Entry(_) => None,
        })
        .collect();
    let proposals = readable_erase_proposals(
        tx,
        (policy, reader),
        (tenant_id, allowed_spaces),
        &proposal_candidates,
    )
    .await?;
    let approved = match reader {
        Some(reader) => readable_erase_receipts(tx, (policy, reader), rows, allowed_spaces).await?,
        None => HashMap::new(),
    };
    Ok(EraseTargets {
        live: mapped,
        proposals,
        approved,
    })
}

async fn readable_erase_proposals(
    tx: &DatabaseTransaction,
    (policy, reader): (&dyn CallerPolicy, Option<&Caller>),
    (tenant_id, allowed_spaces): (Uuid, &HashSet<Uuid>),
    candidates: &[(Uuid, Uuid, Uuid)],
) -> anyhow::Result<HashMap<Uuid, EraseReceipt>> {
    if candidates.is_empty() {
        return Ok(HashMap::new());
    }
    let proposal_ids: Vec<Uuid> = candidates.iter().map(|(_, _, id)| *id).collect();
    let children: HashMap<Uuid, proposal::Model> = KnowledgeProposalRepository::builder()
        .connection(tx)
        .build()
        .by_ids(&proposal_ids)
        .await?
        .into_iter()
        .filter(|child| {
            child.tenant_id == tenant_id
                && allowed_spaces.contains(&child.space_id)
                && child.erased_at.is_none()
        })
        .map(|child| (child.id, child))
        .collect();
    if children.is_empty() {
        return Ok(HashMap::new());
    }
    let entry_ids: Vec<Uuid> = children
        .values()
        .map(|child| child.knowledge_id)
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    let loaded = KnowledgeRepository::builder()
        .connection(tx)
        .build()
        .by_ids(&entry_ids)
        .await?
        .into_iter()
        .filter(|entry| entry.tenant_id == tenant_id && allowed_spaces.contains(&entry.space_id))
        .collect();
    let readable: HashMap<Uuid, entry::Model> = policy_readable_entries(policy, tx, reader, loaded)
        .await?
        .into_iter()
        .map(|entry| (entry.id, entry))
        .collect();
    Ok(candidates
        .iter()
        .filter_map(|(request, space, proposal_id)| {
            let child = children.get(proposal_id)?;
            let entry = readable.get(&child.knowledge_id)?;
            (child.space_id == *space && entry.space_id == *space)
                .then(|| (*request, EraseReceipt::from_proposal(child, entry)))
        })
        .collect())
}

async fn readable_erase_receipts(
    tx: &DatabaseTransaction,
    (policy, reader): (&dyn CallerPolicy, &Caller),
    rows: &[space_person_request::Model],
    allowed_spaces: &HashSet<Uuid>,
) -> anyhow::Result<HashMap<Uuid, EraseReceipt>> {
    let (receipts, records): (Vec<_>, Vec<_>) = rows
        .iter()
        .filter_map(|row| {
            let space_id = row.space_id.filter(|id| allowed_spaces.contains(id))?;
            let receipt = approved_erase_receipt(row)?;
            let id = receipt.entry_id;
            let record = ReadRecord {
                tenant_id: row.tenant_id,
                space_id,
                id,
                target_id: id.to_string(),
            };
            Some(((row.id, receipt), record))
        })
        .unzip();
    if records.is_empty() {
        return Ok(HashMap::new());
    }
    // The saved receipt describes a completed erase, so the entry's tombstone is expected.
    let allowed = allowed_records(
        policy,
        tx,
        reader,
        ("get_knowledge", TargetKind::KnowledgeEntry),
        &records,
    )
    .await?;
    Ok(receipts
        .into_iter()
        .filter(|(_, receipt)| allowed.contains(&receipt.entry_id))
        .collect())
}

async fn erased_requests(
    tx: &DatabaseTransaction,
    rows: &[space_person_request::Model],
) -> Result<HashMap<Uuid, DateTimeWithTimeZone>, PersonRequestError> {
    let erased = covering_tombstones(
        tx,
        &rows
            .iter()
            .filter(|row| row.kind == "knowledge")
            .map(|row| Scope {
                kind: ScopeKind::Record,
                id: row.id,
            })
            .collect::<Vec<_>>(),
    )
    .await
    .map_err(anyhow::Error::from)?
    .into_iter()
    .filter(|tombstone| tombstone.cause == ErasureCause::Erasure)
    .map(|tombstone| (tombstone.scope.id, tombstone.created_at))
    .collect::<HashMap<_, _>>();
    Ok(erased)
}

async fn load_request_extras(
    (handle, state): (OperationHandle<'_>, &LibraryState),
    (tenant, caller, reader): (&str, Option<&Caller>, Option<&Caller>),
    (rows, relays): (&[space_person_request::Model], &HashMap<Uuid, relay::Model>),
    (mode, now): (RequestProjectionMode<'_>, DateTime<Utc>),
) -> Result<RequestExtras, PersonRequestError> {
    let agent_counts = request_agent_counts(handle, caller, rows, (mode, now)).await?;
    let agents = request_agents(handle, tenant, reader, (rows, relays)).await?;
    let bare_agents = bare_request_agents(handle, tenant, reader, (relays, rows, &agents)).await?;
    let vendor_marks = asker_vendor_marks(handle, state, tenant, rows, now).await?;
    let leave_projection =
        load_leave_projection(handle.transaction(), tenant, reader, rows).await?;
    let erased = erased_requests(handle.transaction(), rows).await?;
    let viewer_joins = viewer_sponsored_joins(handle.transaction(), tenant, rows).await?;
    Ok((
        agents,
        bare_agents,
        vendor_marks,
        agent_counts,
        leave_projection,
        erased,
        viewer_joins,
    ))
}

async fn viewer_sponsored_joins(
    transaction: &DatabaseTransaction,
    tenant: &str,
    rows: &[space_person_request::Model],
) -> Result<HashSet<Uuid>, PersonRequestError> {
    let joins: Vec<_> = rows
        .iter()
        .filter(|row| row.kind == "agent_join" && row.status == "pending")
        .filter_map(|row| Some((row.id, (row.space_id?, row.requested_by))))
        .collect();
    let spaces: BTreeSet<_> = joins.iter().map(|(_, (space, _))| *space).collect();
    let sponsors: BTreeSet<_> = joins.iter().map(|(_, (_, sponsor))| *sponsor).collect();
    let viewers: HashSet<_> = MemberRepository::builder()
        .connection(transaction)
        .build()
        .people_in_spaces(
            require_stored_id(tenant)?,
            &spaces.into_iter().collect::<Vec<_>>(),
            &sponsors.into_iter().collect::<Vec<_>>(),
        )
        .await?
        .into_iter()
        .filter(|member| member.state == "active" && member.role == SpaceRole::Viewer.as_str())
        .map(|member| (member.space_id, member.account_id))
        .collect();
    Ok(joins
        .into_iter()
        .filter_map(|(id, held)| viewers.contains(&held).then_some(id))
        .collect())
}

/// A Viewer's agent only reads, whatever role its join request carries.
pub(super) async fn sponsor_only_views(
    transaction: &DatabaseTransaction,
    row: &space_person_request::Model,
) -> Result<bool, SpaceAccessError> {
    let Some(space) = row.space_id else {
        return Ok(false);
    };
    let sponsor = row.requested_by.to_string();
    let role = read_role(transaction, &sponsor, &space.to_string()).await?;
    Ok(role == Some(SpaceRole::Viewer))
}

pub(super) fn show_viewer_role(values: &mut [ApprovalValueView]) {
    for value in values.iter_mut().filter(|value| value.name == "Role") {
        value.value = SpaceRole::Viewer.label().into();
        value.value_code = None;
        value.value_values = None;
    }
}

type ProjectionExtension<'a> = (
    &'a [space_request_hold::Model],
    &'a HashMap<Uuid, space_task_verdict::Model>,
    &'a HashMap<Uuid, relay::Model>,
    &'a HashMap<Uuid, Vec<member::Model>>,
);

fn extend_projection_people(
    people: &mut Vec<String>,
    rows: &[space_person_request::Model],
    (holds, verdicts, relays, rosters): ProjectionExtension<'_>,
) {
    people.extend(
        rows.iter()
            .filter_map(|row| row.decided_by)
            .chain(holds.iter().filter_map(|hold| hold.beaten_by))
            .chain(verdicts.values().map(|verdict| verdict.decided_by))
            .map(|id| id.to_string()),
    );
    people.extend(
        relays
            .values()
            .flat_map(|relay| [Some(relay.person_id), relay.voided_by])
            .flatten()
            .chain(rosters.values().flatten().map(|member| member.account_id))
            .map(|id| id.to_string()),
    );
}

async fn projection_relays(
    (handle, state): (OperationHandle<'_>, &LibraryState),
    tenant: &str,
    reader: Option<&Caller>,
    (rows, holds, mode): (
        &[space_person_request::Model],
        &[space_request_hold::Model],
        RequestProjectionMode<'_>,
    ),
    children: &ProposalRows,
) -> Result<RelayedRequests, PersonRequestError> {
    let child_decisions = children.iter().filter_map(|(child, _)| {
        child.decision_id.filter(|_| {
            child.erased_at.is_none() && child.decided_channel.as_deref() == Some("relay")
        })
    });
    let relay_ids = rows
        .iter()
        .filter(|row| row.decided_channel.as_deref() == Some("relay"))
        .filter_map(|row| row.decision_id)
        .chain(rows.iter().filter_map(|row| row.acknowledged_decision_id))
        .chain(holds.iter().filter_map(|hold| {
            hold.decision_id.filter(|_| {
                hold.kind == "not_me" || hold.beaten_channel.as_deref() == Some("relay")
            })
        }))
        .chain(child_decisions)
        .collect::<BTreeSet<_>>();
    let repository = RequestRelayRepository::builder()
        .token_space(reader.and_then(Caller::token_space))
        .connection(handle.transaction())
        .build();
    let tenant = stored_id(tenant).ok_or(PersonRequestError::NotFound)?;
    let mut history = repository
        .by_ids(tenant, &relay_ids.into_iter().collect::<Vec<_>>())
        .await?;
    let requests: Vec<_> = rows
        .iter()
        .filter(|row| match mode {
            RequestProjectionMode::Full
            | RequestProjectionMode::FullWithHeldEdits
            | RequestProjectionMode::Inbox => true,
            RequestProjectionMode::Summary | RequestProjectionMode::AgentSummary(_) => {
                row.kind == "knowledge"
            }
            RequestProjectionMode::ActiveAgentSummary => false,
        })
        .map(|row| row.id)
        .collect();
    history.extend(repository.voided_for_requests(tenant, &requests).await?);
    let relays: HashMap<_, _> = history.into_iter().map(|relay| (relay.id, relay)).collect();
    let not_me = if let Some(reader) = reader.filter(|reader| !reader.is_agent()) {
        let token_space = reader.token_space();
        let reader = stored_id(reader.person_id()).ok_or(PersonRequestError::NotFound)?;
        let targets = relay_not_me_targets(rows, children, &relays, reader);
        super::read_not_me_states_within(
            handle.transaction(),
            (tenant, reader, token_space),
            &targets,
            state.settings(),
        )
        .await?
    } else {
        HashMap::new()
    };
    Ok((relays, not_me))
}

fn relay_not_me_targets(
    rows: &[space_person_request::Model],
    children: &ProposalRows,
    relays: &HashMap<Uuid, relay::Model>,
    reader: Uuid,
) -> Vec<super::DecisionTarget> {
    let parents = rows.iter().flat_map(|row| {
        row.decision_id
            .filter(|_| row.status == "resolved")
            .into_iter()
            .chain(row.acknowledged_decision_id)
            .filter_map(move |id| {
                let relay = relays.get(&id)?;
                (relay.request_id == Some(row.id) && relay.person_id == reader)
                    .then_some((row.id, relay.id))
            })
    });
    let children = children.iter().filter_map(|(child, _)| {
        let relay = proposal_relay_row(child, relays)?;
        (relay.person_id == reader).then_some((child.request_id, relay.id))
    });
    parents
        .chain(children)
        .collect::<BTreeSet<_>>()
        .into_iter()
        .map(|(request_id, decision_id)| super::DecisionTarget::Request {
            request_id,
            decision_id,
        })
        .collect()
}

fn proposal_relay_row<'a>(
    child: &proposal::Model,
    relays: &'a HashMap<Uuid, relay::Model>,
) -> Option<&'a relay::Model> {
    let relay = relays.get(&child.decision_id?)?;
    (child.erased_at.is_none()
        && child.decided_channel.as_deref() == Some("relay")
        && relay.proposal_id == Some(child.id)
        && relay.request_id == Some(child.request_id)
        && relay.voided_at.is_none())
    .then_some(relay)
}

fn direct_proposal_channel(child: &proposal::Model) -> Option<DecisionChannel> {
    let channel = child.decided_channel.as_deref()?;
    matches!(channel, "web" | "cli" | "step_up").then(|| {
        DecisionChannel::stored(
            Some(channel),
            child.decided_device.as_deref(),
            child.decided_tool.as_deref(),
        )
    })
}

pub(super) async fn project_picks(
    tx: &DatabaseTransaction,
    ids: &[Uuid],
    now: DateTime<Utc>,
) -> Result<(Vec<space_request_hold::Model>, HashMap<Uuid, EffectivePick>), DbErr> {
    let repo = RequestHoldRepository::builder().connection(tx).build();
    let holds = repo.for_requests(ids).await?;
    let picks: HashMap<_, _> = repo
        .resolve(
            holds
                .iter()
                .filter(|hold| hold.state == "held")
                .cloned()
                .collect(),
            now,
        )
        .await?
        .into_iter()
        .map(|pick| (pick.hold.id, pick.effective))
        .collect();
    Ok((holds, picks))
}

pub(super) fn expired_voids<'a>(
    holds: &'a [space_request_hold::Model],
    picks: &'a HashMap<Uuid, EffectivePick>,
) -> impl Iterator<Item = (Uuid, Uuid)> + 'a {
    holds.iter().filter_map(|hold| {
        (hold.kind == "not_me" && picks.get(&hold.id)?.expired_at().is_some())
            .then_some((hold.decision_id?, hold.holder_person_id))
    })
}

async fn asker_vendor_marks(
    handle: OperationHandle<'_>,
    state: &LibraryState,
    tenant: &str,
    rows: &[space_person_request::Model],
    now: DateTime<Utc>,
) -> Result<HashMap<Uuid, AgentVendorMark>, PersonRequestError> {
    let agent_ids: Vec<Uuid> = rows
        .iter()
        .filter_map(|row| row.requester_agent_id)
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    if agent_ids.is_empty() {
        return Ok(HashMap::new());
    }
    Ok(state
        .agent_vendor_marks(
            handle.transaction(),
            super::stored::require_stored_id(tenant)?,
            &agent_ids,
            now,
        )
        .await?)
}

async fn bare_request_agents(
    handle: OperationHandle<'_>,
    tenant: &str,
    reader: Option<&Caller>,
    (relays, rows, agents): (
        &HashMap<Uuid, relay::Model>,
        &[space_person_request::Model],
        &RequestAgentNames,
    ),
) -> Result<RequestAgentNames, PersonRequestError> {
    if reader.is_some_and(qualifies_for_caller) && !relays.is_empty() {
        request_agents(handle, tenant, None, (rows, relays)).await
    } else {
        Ok(agents.clone())
    }
}

pub(super) async fn request_agents(
    handle: OperationHandle<'_>,
    tenant: &str,
    reader: Option<&Caller>,
    (rows, relays): (&[space_person_request::Model], &HashMap<Uuid, relay::Model>),
) -> Result<RequestAgentNames, PersonRequestError> {
    let tx = handle.transaction();
    let agent_spaces: Vec<Uuid> = rows
        .iter()
        .filter_map(|row| row.space_id)
        .chain(relays.values().map(|relay| relay.space_id))
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    let by_space = agent_names_by_space(tx, tenant, &agent_spaces, reader).await?;
    let any_space = if rows
        .iter()
        .any(|row| row.space_id.is_none() && row.requester_agent_id.is_some())
    {
        let spaces: Vec<Uuid> = SpaceRepository::builder()
            .connection(tx)
            .build()
            .in_tenant(tenant)
            .await?
            .into_iter()
            .map(|space| space.id)
            .collect();
        agent_names_for_reader(tx, &spaces, reader).await?
    } else {
        HashMap::new()
    };
    Ok(RequestAgentNames {
        by_space,
        any_space,
    })
}

fn projection_people(
    rows: &[space_person_request::Model],
    history: &RequestHistory,
    goals: &HashMap<Uuid, space_goal::Model>,
) -> Vec<String> {
    let mut people = Vec::new();
    for row in rows {
        people.extend([Some(row.requested_by), row.waits_on, row.decided_by]);
        if row.kind == "ownership" {
            people.push(
                row.goal_id
                    .and_then(|id| goals.get(&id))
                    .map(|goal| goal.owner_person_id),
            );
        }
        people.push(
            row.values
                .as_ref()
                .and_then(|v| v["previous_owner"].as_str())
                .and_then(stored_id),
        );
    }
    for (child, _) in &history.children {
        people.extend([
            Some(child.requested_by),
            child.revised_by,
            child.decided_by,
            child.erased_by,
        ]);
    }
    for assignment in &history.assignments {
        people.extend([
            assignment.from_person_id,
            assignment.to_person_id,
            assignment.by_person_id,
        ]);
    }
    people.extend(history.approvals.iter().map(|row| Some(row.person_id)));
    people
        .into_iter()
        .flatten()
        .map(|id| id.to_string())
        .collect()
}

type ReasonFields = (Option<String>, Option<String>, Option<Value>);

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct RequestProjection<'a> {
    erased: &'a HashMap<Uuid, DateTimeWithTimeZone>,
    relays: &'a HashMap<Uuid, relay::Model>,
    not_me: &'a HashMap<super::DecisionTarget, super::NotMeRead>,
    settings: &'a LibrarySettings,
    holds: &'a [space_request_hold::Model],
    picks: &'a HashMap<Uuid, EffectivePick>,
    now: DateTime<Utc>,
    approvals: &'a [space_agent_approval::Model],
    rosters: &'a HashMap<Uuid, Vec<member::Model>>,
    agents: &'a RequestAgentNames,
    bare_agents: &'a RequestAgentNames,
    vendor_marks: &'a HashMap<Uuid, AgentVendorMark>,
    children: &'a [(proposal::Model, Option<entry::Model>)],
    versions: &'a [version::Model],
    differences: &'a HashMap<Uuid, ProposalDifference>,
    duplicates: &'a [entry::Model],
    linkable_entries: &'a HashSet<Uuid>,
    erase_targets: &'a EraseTargets,
    assignments: &'a [assignment::Model],
    names: &'a HashMap<String, String>,
    former: &'a HashSet<String>,
    viewed: &'a HashMap<Uuid, String>,
    roles: &'a HashMap<Uuid, Option<SpaceRole>>,
    spaces: &'a HashMap<Uuid, SpaceIdentity>,
    private: &'a HashSet<Uuid>,
    attached: &'a HashMap<Uuid, Vec<Uuid>>,
    tasks: &'a HashMap<Uuid, space_task::Model>,
    goals: &'a HashMap<Uuid, space_goal::Model>,
    goal_pursuits: &'a HashMap<Uuid, Vec<space_goal_pursuit::Model>>,
    results: &'a HashMap<Uuid, space_task_result::Model>,
    verdicts: &'a HashMap<Uuid, space_task_verdict::Model>,
    decline_tasks: &'a HashMap<Uuid, ParentTask>,
    agent_counts: &'a HashMap<(Uuid, Uuid), i64>,
    approval_files: &'a HashMap<Uuid, ApprovalFileRef>,
    caller: Option<&'a Caller>,
    mode: RequestProjectionMode<'a>,
    leave_projection: &'a LeaveProjectionData,
    viewer_joins: &'a HashSet<Uuid>,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(super) struct OwnershipAsk<'a> {
    pub offerer: &'a str,
    pub goal_key: &'a str,
    #[builder(default = None)]
    pub title: Option<&'a str>,
    #[builder(default = None)]
    pub owner: Option<&'a str>,
    #[builder(default = None)]
    pub recipient: Option<&'a str>,
    #[builder(default = false)]
    pub withdrawn: bool,
}

pub(super) fn compose_ownership_ask(ask: OwnershipAsk<'_>) -> Message {
    let withdrawn = ask.withdrawn || ask.recipient.is_none();
    match (ask.title, ask.owner) {
        (Some(title), Some(owner)) if !withdrawn => message!(
            messages,
            "goal-offer-words",
            offerer = MessageValue::Text(ask.offerer.to_owned()),
            goal = MessageValue::Text(ask.goal_key.to_owned()),
            title = MessageValue::Text(title.to_owned()),
            owner = MessageValue::Text(owner.to_owned()),
            recipient = MessageValue::Text(ask.recipient.unwrap_or_default().to_owned())
        ),
        (Some(title), Some(owner)) => message!(
            messages,
            "goal-offer-withdrawn-words",
            offerer = MessageValue::Text(ask.offerer.to_owned()),
            goal = MessageValue::Text(ask.goal_key.to_owned()),
            title = MessageValue::Text(title.to_owned()),
            owner = MessageValue::Text(owner.to_owned())
        ),
        _ if !withdrawn => message!(
            messages,
            "goal-offer-words-hidden",
            offerer = MessageValue::Text(ask.offerer.to_owned()),
            goal = MessageValue::Text(ask.goal_key.to_owned())
        ),
        _ => message!(
            messages,
            "goal-offer-withdrawn-words-hidden",
            offerer = MessageValue::Text(ask.offerer.to_owned()),
            goal = MessageValue::Text(ask.goal_key.to_owned())
        ),
    }
}

pub(super) fn request_reason(
    row: &space_person_request::Model,
    name: impl FnOnce(Uuid) -> anyhow::Result<String>,
) -> anyhow::Result<Option<StoredReason>> {
    if row.reason.is_some()
        || row.reason_code.is_some()
        || row.status != "withdrawn"
        || row.cause.as_deref() != Some("not_me")
    {
        return Ok(StoredReason::request(row));
    }
    let holder = row
        .decided_by
        .ok_or_else(|| anyhow::anyhow!("Not me withdrawal is missing its decider"))?;
    Ok(Some(StoredReason::coded(
        "request_withdrawn.not_me",
        message!(
            messages,
            "request-withdrawn-not-me",
            name = MessageValue::Text(name(holder)?)
        ),
    )))
}

pub(super) fn relay_voider(
    relay: &relay::Model,
    holds: &[space_request_hold::Model],
    picks: &HashMap<Uuid, EffectivePick>,
) -> Option<Uuid> {
    relay.voided_by.or_else(|| {
        expired_voids(holds, picks).find_map(|(decision, by)| (decision == relay.id).then_some(by))
    })
}

pub(super) fn taken_back_decisions(
    row: &space_person_request::Model,
    relays: &HashMap<Uuid, relay::Model>,
    (holds, picks): (&[space_request_hold::Model], &HashMap<Uuid, EffectivePick>),
    proposal: Option<Uuid>,
    (catalogs, person): (
        &lorebay_messages::Catalogs,
        impl Fn(Uuid) -> Option<PersonRequestPerson>,
    ),
) -> Vec<TakenBackRequestDecision> {
    let mut decisions: Vec<_> = relays
        .values()
        .filter_map(|relay| {
            if relay.request_id != Some(row.id)
                || relay.tenant_id != row.tenant_id
                || proposal.is_some_and(|id| relay.proposal_id != Some(id))
            {
                return None;
            }
            let by = person(relay_voider(relay, holds, picks)?)?;
            let option = (relay.operation == "answer_request")
                .then_some(relay.mapped_option_id)
                .flatten()
                .and_then(|id| decode_request_option(row, &id.to_string(), catalogs));
            Some((
                relay.created_at,
                TakenBackRequestDecision {
                    id: relay.id,
                    outcome: relay_outcome(row, relay, catalogs),
                    outcome_code: option.as_ref().and_then(|decoded| decoded.code.clone()),
                    outcome_values: option.and_then(|decoded| decoded.values),
                    voided_by: by,
                },
            ))
        })
        .collect();
    decisions.sort_unstable_by_key(|(at, decision)| (*at, decision.id));
    decisions
        .into_iter()
        .map(|(_, decision)| decision)
        .collect()
}

impl RequestProjection<'_> {
    fn effective_reason(
        &self,
        row: &space_person_request::Model,
    ) -> Result<ReasonFields, PersonRequestError> {
        let reason = request_reason(row, |holder| {
            person_name(self.names, holder).map_err(Into::into)
        })?;
        let (_, code, values) = reason
            .as_ref()
            .map(StoredReason::columns)
            .unwrap_or_default();
        let words = reason.map(|reason| reason.message(&self.settings.catalogs).english());
        Ok((words, code, values))
    }

    fn parent(
        &self,
        row: &space_person_request::Model,
        readable_goals: &HashSet<Uuid>,
    ) -> Result<PersonRequestListItem, PersonRequestError> {
        let proposals = self.proposals(row)?;
        let history = self.history(row)?;
        let may_decide = self.may_decide_join(self.join_admission(row).as_ref());
        let deciders = self.deciders_for(row)?;
        let (reason, reason_code, reason_values) = self.effective_reason(row)?;
        Ok(PersonRequestListItem {
            taken_back_decisions: self.taken_back_decisions(row),
            cause: row.cause.clone(),
            reason,
            reason_code,
            reason_values,
            agent_join: self.join_admission(row),
            decisions: self.parent_decisions(row, may_decide, &proposals, deciders.as_deref()),
            deciders,
            words: self.request_words(row, readable_goals)?,
            words_removed: is_erased_question(row),
            already_holds: None,
            already_holds_code: None,
            already_holds_values: None,
            resolution: self.resolution(row, &proposals)?,
            receipts: Some(request_receipts(row)),
            hold: self.hold(row)?,
            kind: request_wire_kind(row).into(),
            verb: request_wire_verb(&row.kind).into(),
            space: self.space_identity(row)?,
            blocking: request_blocking(row),
            holds_up: self.holds_up(row),
            due: request_due(row),
            acknowledged: self.acknowledgement(row),
            hand_offs: hand_offs(&history),
            held_space_detail: self.held_space_detail(row),
            fold: None,
            agent_open_count: self.agent_open_count(row),
            check_id: request_check_id(row),
            task: self.task(row),
            source_task_title: None,
            source_task_deleted: false,
            id: row.id.to_string(),
            key: row.number.map(|n| format_key(KeyKind::Request, n)),
            short_link: request_short_link(self.settings, &row.link_token),
            status: PersonRequestStatus::try_from(row.status.as_str())?,
            state: request_state(row)?,
            asker: self.asker(row)?,
            asked_at: ApiTime(row.created_at.with_timezone(&Utc)),
            requested_by: person_name(self.names, row.requested_by)?,
            requester_agent_id: row.requester_agent_id.map(|id| id.to_string()),
            requester_agent_name: row
                .requester_agent_id
                .and_then(|id| self.agents.get(row.space_id, id).cloned()),
            waits_on: row.waits_on.map(|id| self.marked_person(id)).transpose()?,
            target: self.target(row, &proposals),
            proposals,
            assignments: history,
            created_at: wire_time(row.created_at),
            opened_by: row.opened_by,
            achievement_title: self.achievement_title(row),
            goal_change: matches!(row.kind.as_str(), "goal_proposal" | "goal_change")
                .then(|| row.kind == "goal_change"),
            decided_at: row.decided_at.map(wire_time),
        })
    }

    fn taken_back_decisions(
        &self,
        row: &space_person_request::Model,
    ) -> Vec<TakenBackRequestDecision> {
        if row.kind == "knowledge" {
            return Vec::new();
        }
        taken_back_decisions(
            row,
            self.relays,
            (self.holds, self.picks),
            None,
            (&self.settings.catalogs, |id| self.marked_person(id).ok()),
        )
    }

    fn marked_person(&self, id: Uuid) -> Result<PersonRequestPerson, PersonRequestError> {
        let mut person = person(self.names, id)?;
        person.former = self.former.contains(&person.id);
        Ok(person)
    }

    fn may_decide_join(&self, admission: Option<&crate::AgentAdmission>) -> bool {
        admission.is_some_and(|join| {
            self.caller.is_some_and(|caller| {
                !caller.is_agent() && join.waiting_on.iter().any(|id| id == caller.person_id())
            })
        })
    }

    fn asker(&self, row: &space_person_request::Model) -> Result<RequestAsker, PersonRequestError> {
        Ok(match row.requester_agent_id {
            Some(id) => {
                let name = self.agents.get(row.space_id, id);
                RequestAsker::Agent {
                    id: id.to_string(),
                    name: name.cloned().unwrap_or_default(),
                    sponsor: self.marked_person(row.requested_by)?,
                    vendor: name
                        .and_then(|_| self.vendor_marks.get(&id))
                        .map(KnowledgeProposalVendor::from),
                }
            }
            None => RequestAsker::Person {
                id: row.requested_by.to_string(),
                name: person_name(self.names, row.requested_by)?,
                former: self.former.contains(&row.requested_by.to_string()),
            },
        })
    }

    fn can_read_space(&self, id: Uuid) -> bool {
        self.roles.get(&id).is_some_and(Option::is_some)
    }

    fn held_space_detail(&self, row: &space_person_request::Model) -> Option<String> {
        if row.status != "pending" {
            return None;
        }
        self.held_spaces(row)
            .find_map(|(id, hold)| self.can_read_space(id).then(|| hold.sentence.clone()))
    }

    fn held_spaces(
        &self,
        row: &space_person_request::Model,
    ) -> impl Iterator<Item = (Uuid, &crate::SpaceHold)> {
        let passing = row.space_id.filter(|id| {
            HeldRequest::of_row(self.settings, row)
                .is_some_and(|request| request.passes(self.private.contains(id)))
        });
        row.space_id
            .into_iter()
            .chain(self.attached.get(&row.id).into_iter().flatten().copied())
            .filter(move |id| Some(*id) != passing)
            .filter_map(|id| Some((id, self.spaces.get(&id)?.hold.as_ref()?)))
    }

    fn space_identity(
        &self,
        row: &space_person_request::Model,
    ) -> Result<Option<SpaceIdentity>, PersonRequestError> {
        row.space_id
            .filter(|_| !self.archive_receipt_only(row))
            .map(|id| {
                let mut space = self
                    .spaces
                    .get(&id)
                    .cloned()
                    .ok_or(PersonRequestError::NotFound)?;
                if self.caller.is_some() && !self.can_read_space(id) {
                    space.hold = None;
                }
                Ok(space)
            })
            .transpose()
    }

    fn archive_receipt_only(&self, row: &space_person_request::Model) -> bool {
        is_approved_archive(row)
            && row.space_id.is_some_and(|id| !self.can_read_space(id))
            && self
                .caller
                .is_some_and(|caller| is_asking_agent(caller, row))
    }

    fn holds_up(&self, row: &space_person_request::Model) -> Vec<RequestHeldUp> {
        if !row.blocking || row.status != "pending" {
            return Vec::new();
        }
        if let Some(goal) = self.goal(row) {
            return vec![RequestHeldUp {
                id: goal.id.to_string(),
                key: format_key(KeyKind::Goal, goal.number),
                short_link: super::short_links::short_link(
                    self.settings,
                    super::short_links::LinkKind::Goal,
                    &goal.link_token,
                ),
            }];
        }
        self.task(row)
            .map(|task| RequestHeldUp {
                id: task.task_id,
                key: task.key,
                short_link: task.short_link,
            })
            .into_iter()
            .collect()
    }

    fn task_finished(&self, row: &space_person_request::Model) -> bool {
        row.from_task_deleted
            || row
                .from_task_id
                .and_then(|id| self.tasks.get(&id))
                .is_some_and(|task| task.state == "done")
    }

    fn task(&self, row: &space_person_request::Model) -> Option<RequestTaskRef> {
        row.from_task_id
            .and_then(|id| self.tasks.get(&id))
            .map(|task| RequestTaskRef {
                task_id: encode_task_id(task.random_id),
                key: format_key(KeyKind::Task, task.number),
                short_link: super::short_links::short_link(
                    self.settings,
                    super::short_links::LinkKind::Task,
                    &task.link_token,
                ),
                state: task.state.clone(),
            })
    }

    fn source_task_title(
        &self,
        row: &space_person_request::Model,
        readable: &HashSet<Uuid>,
    ) -> Option<String> {
        let task = self.tasks.get(&row.from_task_id?)?;
        (!row.from_task_deleted
            && row.space_id == Some(task.space_id)
            && readable.contains(&task.id))
        .then(|| task.title.clone())
    }

    fn deciders_for(
        &self,
        row: &space_person_request::Model,
    ) -> Result<Option<Vec<PersonRequestPerson>>, PersonRequestError> {
        if !matches!(
            self.mode,
            RequestProjectionMode::Full | RequestProjectionMode::FullWithHeldEdits
        ) || is_erased_question(row)
            || self.held_spaces(row).next().is_some()
        {
            return Ok(None);
        }
        let Some(caller) = self.caller.filter(|caller| !caller.is_agent()) else {
            return Ok(None);
        };
        let Some(space_id) = row.space_id else {
            return Ok(None);
        };
        let is_waiter = row.waits_on == stored_id(caller.person_id());
        let is_lead = self
            .roles
            .get(&space_id)
            .copied()
            .flatten()
            .is_some_and(|role| matches!(role, SpaceRole::Owner | SpaceRole::Admin));
        if !is_waiter && !is_lead {
            return Ok(None);
        }
        let roster = self.rosters.get(&space_id).map_or(&[][..], Vec::as_slice);
        let approvals: Vec<_> = self
            .approvals
            .iter()
            .filter(|approval| approval.request_id == row.id)
            .cloned()
            .collect();
        let ids = super::request_hand_off::request_deciders(
            row,
            caller.tenant_kind,
            roster,
            &approvals,
            self.has_rule_change(row),
        );
        if ids.is_empty() {
            return Ok(None);
        }
        let mut people = ids
            .into_iter()
            .map(|id| person(self.names, id))
            .collect::<Result<Vec<_>, _>>()?;
        people.sort_by(|a, b| (&a.name, &a.id).cmp(&(&b.name, &b.id)));
        Ok(Some(people))
    }

    fn has_rule_change(&self, row: &space_person_request::Model) -> bool {
        if row.kind != "knowledge" {
            return false;
        }
        let voided: BTreeSet<_> = self
            .holds
            .iter()
            .filter(|hold| {
                hold.request_id == row.id && hold.state == "held" && hold.kind == "not_me"
            })
            .filter_map(|hold| hold.decision_id)
            .collect();
        self.children.iter().any(|(child, entry)| {
            child.request_id == row.id
                && (child.status == "pending"
                    || child.decision_id.is_some_and(|id| voided.contains(&id)))
                && entry
                    .as_ref()
                    .is_some_and(|entry| super::knowledge_rules::is_rule_change(entry, child))
        })
    }

    fn parent_decisions(
        &self,
        row: &space_person_request::Model,
        may_decide: bool,
        proposals: &[KnowledgeProposal],
        deciders: Option<&[PersonRequestPerson]>,
    ) -> Vec<RequestDecision> {
        if row.status != "pending"
            || is_erased_question(row)
            || self.held_spaces(row).next().is_some()
        {
            return Vec::new();
        }
        let mut decisions = if row.kind == "goal_proposal" || row.kind == "goal_change" {
            self.goal_proposal_decisions(row)
        } else if row.kind == "ownership" {
            self.ownership_decisions(row)
        } else if row.kind == "blocked_goal" {
            self.blocked_goal_decisions(row)
        } else if row.kind == "achievement" {
            self.achievement_decisions(row)
        } else if row.kind == "result" {
            self.result_decisions(row)
        } else if row.kind == "knowledge" {
            pending_decisions(proposals)
        } else if may_decide {
            [
                agent_join_decision(row, "ok_agent", "Approve"),
                agent_join_decision(row, "decline_agent", "Decline"),
            ]
            .to_vec()
        } else if let Some(caller) = self.caller
            && !caller.is_agent()
            && row.waits_on.map(|id| id.to_string()).as_deref() == Some(caller.person_id())
            && row.space_id.is_none_or(|space_id| {
                self.roles
                    .get(&space_id)
                    .copied()
                    .flatten()
                    .is_some_and(|role| role != SpaceRole::Viewer)
            })
        {
            self.decider_decisions(row)
        } else {
            Vec::new()
        };
        if deciders.is_some() {
            self.append_move_decisions(&mut decisions, row);
        }
        decisions
    }

    fn blocked_goal_decisions(&self, row: &space_person_request::Model) -> Vec<RequestDecision> {
        if row.waits_on.map(|id| id.to_string()).as_deref() == self.caller.map(Caller::person_id) {
            [
                ("ack_goal", "Acknowledge", "by"),
                ("answer_goal", "Answer", "answer"),
            ]
            .into_iter()
            .map(|(operation, label, part)| {
                result_decision(
                    operation,
                    label,
                    vec![DecisionRequiredParts::Name(part.into())],
                    DecisionBound::Goal {
                        goal: row.goal_id.map(|id| id.to_string()).unwrap_or_default(),
                    },
                )
            })
            .collect()
        } else {
            Vec::new()
        }
    }

    fn append_move_decisions(
        &self,
        decisions: &mut Vec<RequestDecision>,
        row: &space_person_request::Model,
    ) {
        let reader_id = self.caller.and_then(|c| stored_id(c.person_id()));
        if row.waits_on.is_some() && row.waits_on == reader_id {
            decisions.push(move_decision("hand_off_request", "Hand off"));
        }
        if row
            .space_id
            .and_then(|id| self.roles.get(&id).copied().flatten())
            .is_some_and(|role| matches!(role, SpaceRole::Owner | SpaceRole::Admin))
        {
            decisions.push(move_decision("reassign_request", "Reassign"));
        }
    }

    fn ownership_decisions(&self, row: &space_person_request::Model) -> Vec<RequestDecision> {
        if self
            .caller
            .is_none_or(|caller| caller.is_agent() || stored_id(caller.person_id()) != row.waits_on)
        {
            return Vec::new();
        }
        [("accept_goal", "Accept"), ("decline_goal", "Decline")]
            .into_iter()
            .map(|(operation, label)| {
                result_decision(
                    operation,
                    label,
                    Vec::new(),
                    DecisionBound::Goal {
                        goal: row.goal_id.map(|id| id.to_string()).unwrap_or_default(),
                    },
                )
            })
            .collect()
    }

    fn decider_decisions(&self, row: &space_person_request::Model) -> Vec<RequestDecision> {
        if let Some(kind) = row
            .host_kind
            .as_deref()
            .and_then(|name| self.settings.request_kinds.get(name))
        {
            let preview = (row.kind == "approval")
                .then(|| host_request_preview(row))
                .flatten();
            return kind
                .decisions()
                .into_iter()
                .map(|decision| {
                    let mut built = request_decision(
                        decision.operation.as_str(),
                        &decision.label.english(),
                        row.target_version,
                    );
                    if decision.operation == KindOperation::Approve
                        && let Some(preview) = preview.clone()
                    {
                        built.bound = DecisionBound::Reading {
                            preview,
                            version: row.target_version,
                        };
                    }
                    RequestDecision {
                        required_parts: decision.required_parts,
                        ..built
                    }
                })
                .collect();
        }
        match row.kind.as_str() {
            "question" if self.task_finished(row) => vec![
                request_decision_for(row, "answer_request", "Answer"),
                request_decision_for(row, "decline_request", "Dismiss"),
            ],
            "question" => vec![request_decision_for(row, "answer_request", "Answer")],
            "approval" => {
                let mut approve =
                    request_decision("approve_request", "Approve", row.target_version);
                if super::step_ups::approval_requires_step_up(self.settings, row) {
                    approve.requires_step_up = true;
                }
                if row
                    .operation
                    .as_deref()
                    .and_then(|name| self.settings.control_operations.get(name))
                    .is_some_and(|control| control.step_up_page_only())
                {
                    approve.channel_limit = "step_up_page".into();
                }
                vec![
                    approve,
                    request_decision("decline_request", "Decline", row.target_version),
                ]
            }
            _ => Vec::new(),
        }
    }

    /// Only the goal's owner confirms it or answers Not yet.
    fn goal_proposal_decisions(&self, row: &space_person_request::Model) -> Vec<RequestDecision> {
        if self.caller.is_none_or(|caller| {
            caller.is_agent()
                || self
                    .goal(row)
                    .is_none_or(|goal| goal.owner_person_id.to_string() != caller.person_id())
                || Some(caller.person_id()) != row.waits_on.map(|id| id.to_string()).as_deref()
        }) {
            return Vec::new();
        }
        [
            RequestDecision {
                requires_step_up: row
                    .values
                    .as_ref()
                    .is_some_and(|v| v["requires_step_up"] == true),
                ..result_decision(
                    "approve_goal",
                    "Approve",
                    Vec::new(),
                    goal_version_bound(row),
                )
            },
            result_decision(
                "decline_goal",
                if row.reverses_decision.is_some() {
                    "Dismiss"
                } else {
                    "Decline"
                },
                Vec::new(),
                goal_version_bound(row),
            ),
        ]
        .to_vec()
    }

    fn achievement_decisions(&self, row: &space_person_request::Model) -> Vec<RequestDecision> {
        let owns = self
            .goal(row)
            .zip(self.caller.filter(|caller| !caller.is_agent()))
            .is_some_and(|(goal, caller)| goal.owner_person_id.to_string() == caller.person_id());
        if !owns {
            return Vec::new();
        }
        let claimed = AchievementValues::read(row).is_ok_and(|values| values.claimed > 0);
        let passes = claimed.then(|| DecisionRequiredParts::Name("passes".into()));
        let confirm = result_decision(
            "confirm_goal",
            "Confirm",
            passes.into_iter().collect(),
            achievement_bound(row, "confirm_goal"),
        );
        let not_yet = result_decision(
            "not_yet_goal",
            "Not yet",
            vec![DecisionRequiredParts::Name("reason".into())],
            achievement_bound(row, "not_yet_goal"),
        );
        vec![
            RequestDecision {
                requires_step_up: claimed,
                ..confirm
            },
            not_yet,
        ]
    }

    fn goal(&self, row: &space_person_request::Model) -> Option<&space_goal::Model> {
        row.goal_id.and_then(|id| self.goals.get(&id))
    }

    fn achievement_title(&self, row: &space_person_request::Model) -> Option<String> {
        if row.kind != "achievement" {
            return None;
        }
        let goal = self.goal(row)?;
        let key = format_key(KeyKind::Goal, goal.number);
        let label = row.prompt.as_deref()?;
        Some(format!("{key} {}: {label}", goal.title))
    }

    fn target(
        &self,
        row: &space_person_request::Model,
        proposals: &[KnowledgeProposal],
    ) -> Option<PersonRequestEntry> {
        if let Some(goal) = self.goal(row) {
            return Some(PersonRequestEntry {
                kind: "goal".into(),
                id: goal.id.to_string(),
                key: Some(format_key(KeyKind::Goal, goal.number)),
                short_link: None,
                path: String::new(),
                title: goal.title.clone(),
                title_code: None,
                title_values: None,
                version: Some(row.target_version),
            });
        }
        if row.host_kind.is_some() {
            return row
                .host_target
                .as_ref()
                .and_then(|value| decode_host_target_parts(value, &self.settings.catalogs))
                .map(|(kind, id, title)| PersonRequestEntry {
                    kind,
                    id,
                    key: None,
                    short_link: None,
                    path: String::new(),
                    title: title.text,
                    title_code: title.code,
                    title_values: title.values,
                    version: Some(1),
                });
        }
        if row.operation.is_some() {
            return self.erase_targets.live.get(&row.id).map_or_else(
                || self.control_target(row),
                |entry| {
                    let mut target = proposal_target(entry, self.settings, self.linkable_entries);
                    target.version = Some(row.target_version);
                    Some(target)
                },
            );
        }
        if row.kind == "agent_join" {
            return self.agent_join_target(row);
        }
        self.task_or_proposal_target(row, proposals)
    }

    fn agent_join_target(&self, row: &space_person_request::Model) -> Option<PersonRequestEntry> {
        row.requester_agent_id.map(|id| PersonRequestEntry {
            kind: "agent".into(),
            id: id.to_string(),
            key: None,
            short_link: None,
            path: String::new(),
            title: self
                .agents
                .get(row.space_id, id)
                .cloned()
                .unwrap_or_default(),
            title_code: None,
            title_values: None,
            version: Some(1),
        })
    }

    fn task_or_proposal_target(
        &self,
        row: &space_person_request::Model,
        proposals: &[KnowledgeProposal],
    ) -> Option<PersonRequestEntry> {
        if request_targets_task(&row.kind) {
            row.from_task_id
                .and_then(|id| self.tasks.get(&id))
                .map(|task| PersonRequestEntry {
                    kind: "task".into(),
                    id: encode_task_id(task.random_id),
                    key: Some(format_key(KeyKind::Task, task.number)),
                    short_link: super::short_links::short_link(
                        self.settings,
                        super::short_links::LinkKind::Task,
                        &task.link_token,
                    ),
                    title: task.title.clone(),
                    title_code: None,
                    title_values: None,
                    version: Some(if row.kind == "result" && row.status == "stale" {
                        row.target_version.max(task.result_version)
                    } else {
                        row.target_version
                    }),
                    path: String::new(),
                })
        } else {
            (proposals.len() == 1).then(|| proposals[0].target.clone())
        }
    }

    // A control Approval's target is the record its change is on.
    fn control_target(&self, row: &space_person_request::Model) -> Option<PersonRequestEntry> {
        if row.operation.is_some() && row.details.is_some() && erase_target(row).is_none() {
            return None;
        }
        let space = self.spaces.get(&row.space_id?)?;
        Some(PersonRequestEntry {
            kind: "space".into(),
            id: space.id.clone(),
            key: None,
            short_link: None,
            path: String::new(),
            title: if self.archive_receipt_only(row) {
                String::new()
            } else {
                space.name.clone()
            },
            title_code: None,
            title_values: None,
            version: Some(1),
        })
    }

    fn agent_open_count(&self, row: &space_person_request::Model) -> Option<i64> {
        let caller = self.caller?;
        row.requester_agent_id
            .as_ref()
            .filter(|_| {
                !caller.is_agent()
                    && row.status == "pending"
                    && row.waits_on.map(|id| id.to_string()).as_deref() == Some(caller.person_id())
            })
            .and_then(|agent| self.agent_counts.get(&(row.requested_by, *agent)).copied())
            .filter(|count| *count > i64::from(self.settings.core.requests.collapse_after))
    }

    fn resolution_outcome_words(
        &self,
        row: &space_person_request::Model,
        resolution_relay: Option<&RequestRelay>,
        knowledge: Option<(&'static str, String, bool)>,
        web: bool,
    ) -> Result<(String, bool, bool, Option<String>), PersonRequestError> {
        let catalogs = &self.settings.catalogs;
        if let Some(verdict) = self.resolution_verdict(row, resolution_relay)? {
            let detail = web.then(|| verdict.decline_detail()).flatten();
            return Ok((verdict.words, false, verdict.voided_by.is_some(), detail));
        }
        let (outcome, bare) = knowledge.map_or_else(
            || {
                (
                    decision_outcome(row, catalogs),
                    web && own_words(row, catalogs).is_none(),
                )
            },
            |(_, outcome, bare)| (outcome, bare),
        );
        let (outcome, bare, names_take_back, detail) =
            self.knowledge_resolution_words(row, (outcome, bare));
        Ok((outcome, bare, names_take_back, detail))
    }

    fn resolution(
        &self,
        row: &space_person_request::Model,
        proposals: &[KnowledgeProposal],
    ) -> Result<Option<RequestResolution>, PersonRequestError> {
        let knowledge = knowledge_resolution(row, self.children, proposals);
        let Some(decision) = row
            .resolution_decision
            .as_deref()
            .or(knowledge.as_ref().map(|(decision, _, _)| *decision))
            .filter(|_| row.status == "resolved")
        else {
            return Ok(None);
        };
        let at = row
            .decided_at
            .ok_or_else(|| anyhow::anyhow!("Resolved request has no time"))?;
        let relay = self.resolution_relay_row(row);
        let resolution_relay = relay.map(|relay| self.relay(row, relay)).transpose()?;
        let reader = self.mode.reader(self.caller);
        let web = reader.is_some_and(|r| !r.is_agent() && r.channel == Some(ActorChannel::Web));
        let (outcome, bare, names_take_back, detail) =
            self.resolution_outcome_words(row, resolution_relay.as_ref(), knowledge, web)?;
        let (outcome_code, outcome_values) =
            resolution_outcome_code(row, resolution_relay.as_ref(), &self.settings.catalogs);
        let channel = self.resolution_channel(row)?;
        Ok(Some(RequestResolution {
            by: row
                .decided_by
                .map(|by| self.marked_person(by))
                .transpose()?,
            resolved_at: ApiTime(at.with_timezone(&Utc)),
            channel: channel
                .as_ref()
                .map(|channel| channel.message().english())
                .unwrap_or_default(),
            channel_code: channel.as_ref().map(|channel| channel.code().to_owned()),
            channel_values: channel
                .as_ref()
                .map(DecisionChannel::values)
                .unwrap_or_default(),
            decision: decision.to_owned(),
            outcome,
            outcome_code,
            outcome_values,
            outcome_bare: web.then_some(bare),
            outcome_names_take_back: web.then_some(names_take_back),
            result_decline_detail: detail,
            drops_goal: drops_goal(row, decision),
            edited: goal_edited(row, decision),
            version: row.target_version,
            bound: self.resolution_bound(row),
            relay: resolution_relay,
            not_me: relay.and_then(|relay| self.relay_not_me(row.id, relay.id)),
        }))
    }

    fn knowledge_resolution_words(
        &self,
        row: &space_person_request::Model,
        (outcome, bare): (String, bool),
    ) -> (String, bool, bool, Option<String>) {
        let by = row
            .decision_id
            .and_then(|id| self.relays.get(&id))
            .filter(|relay| relay.operation == "approve_knowledge")
            .and_then(|relay| relay_voider(relay, self.holds, self.picks));
        let Some(by) = by else {
            return (outcome, bare, false, None);
        };
        let outcome = match person_name(self.names, by) {
            Ok(name) => message!(
                messages,
                "request-feed-taken-back",
                answer = MessageValue::Text(outcome),
                name = MessageValue::Text(name)
            ),
            Err(_) => message!(
                messages,
                "request-feed-taken-back-unnamed",
                answer = MessageValue::Text(outcome)
            ),
        };
        (outcome.english(), false, true, None)
    }

    fn acknowledgement(&self, row: &space_person_request::Model) -> Option<RequestAcknowledgement> {
        let not_me = row
            .acknowledged_decision_id
            .and_then(|id| {
                self.not_me.get(&super::DecisionTarget::Request {
                    request_id: row.id,
                    decision_id: id,
                })
            })
            .and_then(|state| match state {
                super::NotMeRead::State(state) => serde_json::to_value(state).ok(),
                _ => None,
            });
        Some(RequestAcknowledgement {
            by: ApiTime(row.acknowledged_for?.to_utc()),
            relayed: row.acknowledged_decision_id.is_some(),
            not_me,
        })
    }

    fn relay_not_me(&self, request_id: Uuid, decision_id: Uuid) -> Option<super::NotMe> {
        let state = self.not_me.get(&super::DecisionTarget::Request {
            request_id,
            decision_id,
        })?;
        match state {
            super::NotMeRead::State(state) => Some((**state).clone()),
            _ => None,
        }
    }

    fn resolution_verdict(
        &self,
        row: &space_person_request::Model,
        resolution_relay: Option<&RequestRelay>,
    ) -> Result<Option<TaskVerdict>, PersonRequestError> {
        let verdict = row
            .decision_id
            .filter(|_| row.kind == "result")
            .and_then(|id| self.verdicts.get(&id));
        if let Some(verdict) = verdict {
            let relay = self
                .relays
                .get(&verdict.id)
                .zip(resolution_relay.cloned())
                .map(|(row, built)| {
                    Ok::<_, PersonRequestError>(VerdictRelayContext {
                        bare_name: self.bare_agents.require(Some(row.space_id), row.agent_id)?,
                        row,
                        built,
                    })
                })
                .transpose()?;
            return Ok(Some(verdict_from_row(
                verdict,
                row.target_version,
                (self.names, self.former),
                self.decline_tasks,
                relay,
            )?));
        }
        Ok(None)
    }

    fn resolution_bound(&self, row: &space_person_request::Model) -> DecisionBound {
        if let Some(proposal) = row
            .decision_id
            .and_then(|id| self.relays.get(&id))
            .and_then(|relay| relay.proposal_id)
        {
            DecisionBound::ProposalId {
                proposal: proposal.to_string(),
            }
        } else if row.kind == "agent_join" {
            agent_bound(row)
        } else if row.kind == "goal_proposal" || row.kind == "goal_change" {
            goal_version_bound(row)
        } else if matches!(
            row.kind.as_str(),
            "achievement" | "blocked_goal" | "ownership"
        ) {
            achievement_bound(row, row.resolution_decision.as_deref().unwrap_or_default())
        } else if row.kind == "result" {
            row.from_task_id.and_then(|id| self.tasks.get(&id)).map_or(
                DecisionBound::Version {
                    version: row.target_version,
                },
                |task| DecisionBound::Task {
                    task: encode_task_id(task.random_id),
                    version: row.target_version,
                },
            )
        } else {
            DecisionBound::Version {
                version: row.target_version,
            }
        }
    }

    fn resolution_relay_row(&self, row: &space_person_request::Model) -> Option<&relay::Model> {
        let relay = self.relays.get(&row.decision_id?)?;
        relay
            .proposal_id
            .is_none_or(|id| {
                self.children.iter().any(|(child, _)| {
                    child.id == id && child.request_id == row.id && child.erased_at.is_none()
                })
            })
            .then_some(relay)
    }

    fn resolution_channel(
        &self,
        row: &space_person_request::Model,
    ) -> Result<Option<DecisionChannel>, PersonRequestError> {
        if row.decided_by.is_none() {
            return Ok(None);
        }
        let Some(relay) = row.decision_id.and_then(|id| self.relays.get(&id)) else {
            return Ok((row.kind != "knowledge"
                || row.decided_channel.as_deref() != Some("relay"))
            .then(|| DecisionChannel::of_request(row)));
        };
        Ok(Some(self.relay_channel(row, relay)?))
    }

    fn relay_channel(
        &self,
        row: &space_person_request::Model,
        relay: &relay::Model,
    ) -> Result<DecisionChannel, PersonRequestError> {
        let agent = self
            .bare_agents
            .require(Some(relay.space_id), relay.agent_id)?;
        let agent = if row.kind == "knowledge" {
            qualified_agent_name(&agent, Some(&person_name(self.names, relay.person_id)?))
        } else {
            agent
        };
        Ok(DecisionChannel::relayed(relay, &agent))
    }

    fn relay(
        &self,
        row: &space_person_request::Model,
        relay: &relay::Model,
    ) -> Result<RequestRelay, PersonRequestError> {
        let name = self.agents.require(Some(relay.space_id), relay.agent_id)?;
        let bare = self
            .bare_agents
            .require(Some(relay.space_id), relay.agent_id)?;
        let mapped_option = relay.mapped_option_id.and_then(|id| {
            let id = id.to_string();
            let decoded = decode_request_option(row, &id, &self.settings.catalogs)?;
            Some(RelayOption {
                id,
                label: decoded.text,
                label_code: decoded.code,
                label_values: decoded.values,
            })
        });
        let attribution = if relay.channel == "form" {
            None
        } else if row.kind == "result" {
            let made_it = row
                .decision_id
                .and_then(|id| self.verdicts.get(&id))
                .and_then(|verdict| self.results.get(&verdict.task_result_id))
                .is_some_and(|result| result.agent_id == relay.agent_id);
            made_it
                .then(|| {
                    row.from_task_id
                        .and_then(|id| self.tasks.get(&id))
                        .map(|task| {
                            format!(
                                "relayed by {bare}, which made {}",
                                format_key(KeyKind::Task, task.number)
                            )
                        })
                })
                .flatten()
        } else {
            self.non_result_relay_attribution(row, relay, &bare)
        };
        Ok(build_request_relay(
            relay,
            name,
            person(self.names, relay.person_id)?,
            mapped_option,
            attribution,
        ))
    }

    fn non_result_relay_attribution(
        &self,
        row: &space_person_request::Model,
        relay: &relay::Model,
        bare: &str,
    ) -> Option<String> {
        if matches!(row.kind.as_str(), "goal_proposal" | "goal_change")
            && row.requester_agent_id == Some(relay.agent_id)
        {
            return Some(format!("relayed by {bare}, which proposed it"));
        }
        if matches!(
            row.kind.as_str(),
            "achievement" | "blocked_goal" | "ownership" | "goal_change"
        ) && let Some(goal_id) = row.goal_id
            && self
                .goal_pursuits
                .get(&goal_id)
                .into_iter()
                .flatten()
                .any(|pursuit| {
                    pursuit.agent_id == relay.agent_id
                        && pursuit.started_at <= relay.created_at
                        && pursuit.ended_at.is_none_or(|end| end >= relay.created_at)
                })
        {
            return self.goal(row).map(|goal| {
                format!(
                    "relayed by {bare}, working on {}",
                    format_key(KeyKind::Goal, goal.number)
                )
            });
        }
        (row.requester_agent_id == Some(relay.agent_id)).then(|| {
            format!(
                "relayed by {bare}, which raised {}",
                format_key(KeyKind::Request, row.number.unwrap_or_default())
            )
        })
    }

    /// The winner's channel, read from its relay so it outlives a later Not me.
    fn beaten_channel(
        &self,
        row: &space_person_request::Model,
        hold: &space_request_hold::Model,
    ) -> Result<DecisionChannel, PersonRequestError> {
        let relay = hold.decision_id.and_then(|id| self.relays.get(&id));
        let Some(relay) = relay.filter(|_| hold.beaten_channel.as_deref() == Some("relay")) else {
            return Ok(DecisionChannel::of_request(row));
        };
        let agent = self
            .bare_agents
            .require(Some(relay.space_id), relay.agent_id)?;
        Ok(DecisionChannel::relayed(relay, &agent))
    }

    fn result_decisions(&self, row: &space_person_request::Model) -> Vec<RequestDecision> {
        let Some(caller) = self.caller.filter(|caller| !caller.is_agent()) else {
            return Vec::new();
        };
        let Some(role) = row
            .space_id
            .and_then(|space_id| self.roles.get(&space_id).copied().flatten())
            .filter(|role| *role != SpaceRole::Viewer)
        else {
            return Vec::new();
        };
        let Some(task) = row.from_task_id.and_then(|id| self.tasks.get(&id)) else {
            return Vec::new();
        };
        let bound = DecisionBound::Task {
            task: encode_task_id(task.random_id),
            version: row.target_version,
        };
        let mut decisions = Vec::new();
        let can_accept = matches!(role, SpaceRole::Owner | SpaceRole::Admin)
            || task.person_id.to_string() != caller.person_id();
        if can_accept {
            decisions.push(result_decision(
                "accept_task",
                "Accept",
                Vec::new(),
                bound.clone(),
            ));
        }
        decisions.push(result_decision(
            "return_task",
            "Return",
            vec![DecisionRequiredParts::Name("reason".into())],
            bound.clone(),
        ));
        decisions.push(result_decision(
            "decline_task",
            "Decline",
            vec![DecisionRequiredParts::Name("reason".into())],
            bound,
        ));
        decisions
    }

    fn hold(
        &self,
        row: &space_person_request::Model,
    ) -> Result<Option<RequestHold>, PersonRequestError> {
        let Some(caller) = self.caller else {
            return Ok(None);
        };
        if caller.is_agent() || matches!(self.mode, RequestProjectionMode::AgentSummary(_)) {
            return Ok(None);
        }
        let Some(hold) = self.holds.iter().find(|hold| {
            hold.request_id == row.id && hold.holder_person_id.to_string() == caller.person_id()
        }) else {
            return Ok(None);
        };
        let beaten_by = hold
            .beaten_by
            .map(|id| {
                let channel = self.beaten_channel(row, hold)?;
                Ok::<_, PersonRequestError>(RequestBeaten {
                    by: self.marked_person(id)?,
                    channel: channel.message().english(),
                    channel_code: Some(channel.code().to_owned()),
                    channel_values: channel.values(),
                    at: ApiTime(
                        hold.beaten_at
                            .ok_or_else(|| anyhow::anyhow!("Beaten hold has no time"))?
                            .with_timezone(&Utc),
                    ),
                })
            })
            .transpose()?;
        let option = hold
            .option_id
            .map(|id| held_option(row, id, &self.settings.catalogs));
        Ok(Some(RequestHold {
            id: hold.id.to_string(),
            kind: hold.kind.clone(),
            option,
            decision: hold
                .decision_id
                .filter(|_| hold.kind == "not_me")
                .map(|id| id.to_string()),
            deadline: ApiTime(self.picks.get(&hold.id).map_or_else(
                || {
                    row.decided_at
                        .filter(|_| hold.kind == "pick" && hold.state == "settled")
                        .unwrap_or(hold.deadline_at)
                        .to_utc()
                },
                |pick| pick.deadline(),
            )),
            server_time: ApiTime(self.now),
            state: self.hold_state(row, hold),
            beaten_by,
        }))
    }

    fn hold_state(
        &self,
        row: &space_person_request::Model,
        hold: &space_request_hold::Model,
    ) -> String {
        let due = self
            .picks
            .get(&hold.id)
            .and_then(|pick| pick.expired_at())
            .is_some();
        if hold.kind == "pick" && is_erased_question(row) && hold.state == "held" && due {
            "taken_back".into()
        } else if row.host_kind.is_none() && hold.state == "held" && due {
            "settled".into()
        } else {
            hold.state.clone()
        }
    }

    fn proposals(
        &self,
        row: &space_person_request::Model,
    ) -> Result<Vec<KnowledgeProposal>, PersonRequestError> {
        // Keep large proposal values out of nested fallible iterator frames.
        let mut proposals = Vec::new();
        for (child, entry) in self.children {
            if child.request_id != row.id {
                continue;
            }
            let entry = entry
                .as_ref()
                .ok_or_else(|| anyhow::anyhow!("Proposal target is missing"))?;
            proposals.push(self.child(child, entry, row)?);
        }
        Ok(proposals)
    }

    fn join_admission(&self, row: &space_person_request::Model) -> Option<crate::AgentAdmission> {
        let join = row.kind == "agent_join";
        let waiters: Vec<_> = self
            .approvals
            .iter()
            .filter(|approval| {
                approval.request_id == row.id
                    && approval.state == "pending"
                    && row.status == "pending"
            })
            .collect();
        join.then(|| crate::AgentAdmission {
            // The record around it carries the link, and an agent's waiting list clears that one.
            short_link: None,
            sponsor_added: None,
            status: None,
            agent_id: row
                .requester_agent_id
                .map(|id| id.to_string())
                .unwrap_or_default(),
            space_id: row.space_id.map(|id| id.to_string()).unwrap_or_default(),
            state: if row.status == "withdrawn" {
                "removed"
            } else if row.status == "pending" {
                "pending"
            } else if self
                .approvals
                .iter()
                .any(|approval| approval.request_id == row.id && approval.state == "declined")
            {
                "declined"
            } else {
                "active"
            }
            .into(),
            request: Some(row.id.to_string()),
            waiting_on: waiters
                .iter()
                .map(|approval| approval.person_id.to_string())
                .collect(),
        })
    }

    fn history(
        &self,
        row: &space_person_request::Model,
    ) -> Result<Vec<RequestAssignment>, PersonRequestError> {
        let history = self
            .assignments
            .iter()
            .filter(|assignment| assignment.request_id == row.id)
            .map(|assignment| {
                Ok(RequestAssignment {
                    from: assignment
                        .from_person_id
                        .map(|id| self.marked_person(id))
                        .transpose()?,
                    to: assignment
                        .to_person_id
                        .map(|id| self.marked_person(id))
                        .transpose()?,
                    by: assignment
                        .by_person_id
                        .map(|id| self.marked_person(id))
                        .transpose()?,
                    cause: assignment.cause.clone(),
                    reason: assignment.reason.clone(),
                    at: wire_time(assignment.created_at),
                })
            })
            .collect::<Result<_, PersonRequestError>>()?;
        Ok(history)
    }

    fn child(
        &self,
        child: &proposal::Model,
        entry: &entry::Model,
        row: &space_person_request::Model,
    ) -> Result<KnowledgeProposal, PersonRequestError> {
        let base_version =
            find_content_version(self.versions, child.knowledge_id, child.base_version);
        let (hash, proposed_title) = if child.erased_at.is_some() {
            (String::new(), String::new())
        } else {
            let hash = if base_version.is_none()
                && child.base_version.is_some()
                && child.status != "pending"
                && child.action == "change"
            {
                String::new()
            } else {
                super::knowledge_hash::proposal_hash(child, entry, base_version)?
            };
            (
                hash,
                super::knowledge_hash::resolved_proposal_title(child, entry, base_version),
            )
        };
        let reason = child
            .decline_reason
            .as_deref()
            .map(DeclineReason::try_from)
            .transpose()?;
        let duplicate = self
            .duplicates
            .iter()
            .find(|entry| Some(entry.id) == child.decline_duplicate_of);

        let mut result = self.child_record(child, entry, (&hash, &proposed_title), row)?;
        if matches!(
            self.mode,
            RequestProjectionMode::Full | RequestProjectionMode::FullWithHeldEdits
        ) {
            result.new_content.clone_from(&child.new_content);
        }
        result.reject_reason = format_decline_reason(
            reason,
            duplicate.map(|entry| entry.path.as_str()),
            child.reject_reason.as_deref(),
        );
        result.decline_reason = reason;
        result.decline_duplicate_of = duplicate.map(|entry| DuplicateEntryRef {
            id: entry.id.to_string(),
            key: format_key(KeyKind::Knowledge, entry.number),
            short_link: self.entry_short_link(entry),
            path: entry.path.clone(),
        });
        if let Some(difference) = self.differences.get(&child.id) {
            result.attached.clone_from(&difference.attached);
            result.removed.clone_from(&difference.removed);
        }
        result.relayed = self.relayed_proposal(child, row)?;
        if let Some(channel) = direct_proposal_channel(child) {
            result.channel = Some(channel.message().english());
            result.channel_code = Some(channel.code().to_owned());
            result.channel_values = channel.values();
        }
        Ok(result)
    }

    fn relayed_proposal(
        &self,
        child: &proposal::Model,
        row: &space_person_request::Model,
    ) -> Result<Option<ProposalRelay>, PersonRequestError> {
        let Some(relay) = proposal_relay_row(child, self.relays) else {
            return Ok(None);
        };
        let channel = self.relay_channel(row, relay)?;
        let not_me = self.relay_not_me(row.id, relay.id);
        let command = not_me
            .as_ref()
            .and_then(|state| not_me_command(row.tenant_id, child.space_id, state));
        Ok(Some(
            ProposalRelay::builder()
                .channel(channel.message().english())
                .channel_code(channel.code())
                .channel_values(channel.values())
                .relay(self.relay(row, relay)?)
                .not_me(not_me)
                .not_me_command(command)
                .build(),
        ))
    }

    fn proposal_taken_back_by(&self, child: &proposal::Model) -> Option<String> {
        let relay = self
            .relays
            .values()
            .filter(|relay| {
                relay.operation == "approve_knowledge"
                    && relay.proposal_id == Some(child.id)
                    && relay.request_id == Some(child.request_id)
                    && relay.tenant_id == child.tenant_id
                    && (child.status == "pending" || child.decision_id == Some(relay.id))
                    && relay.voided_at.is_some()
            })
            .max_by_key(|relay| (relay.voided_at, relay.id))?;
        person_name(self.names, relay.voided_by?).ok()
    }

    fn erased_proposal(&self, child: &proposal::Model) -> Option<KnowledgeProposalErasure> {
        child.erased_at.map(|at| {
            let erased = KnowledgeProposalErasure {
                line: String::new(),
                by: child.erased_by.and_then(|id| self.marked_person(id).ok()),
                at: ApiTime(at.to_utc()),
            };
            KnowledgeProposalErasure {
                line: erased.words().english(),
                ..erased
            }
        })
    }

    /// The name and former flag of whoever decided a proposal.
    fn proposal_decider(
        &self,
        child: &proposal::Model,
        row: &space_person_request::Model,
    ) -> Result<(Option<String>, bool), PersonRequestError> {
        let Some(id) = child.decided_by else {
            return Ok((None, false));
        };
        // A system withdrawal stamps the request and its changes alike; any other is the agent's,
        // though the row records its sponsor.
        let by_agent = child.status == "withdrawn"
            && (row.cause.is_none() || child.decided_at != row.decided_at);
        let agent = child
            .requester_agent_id
            .filter(|_| by_agent)
            .and_then(|agent| self.agents.get(Some(child.space_id), agent));
        if let Some(name) = agent {
            return Ok((Some(name.clone()), false));
        }
        let former = self.former.contains(&id.to_string());
        Ok((Some(person_name(self.names, id)?), former))
    }

    fn child_record(
        &self,
        child: &proposal::Model,
        entry: &entry::Model,
        (hash, proposed_title): (&str, &str),
        row: &space_person_request::Model,
    ) -> Result<KnowledgeProposal, PersonRequestError> {
        let reverses = row.reverses_decision;
        let rule_change = super::knowledge_rules::is_rule_change(entry, child);
        let person = |id: Option<Uuid>| id.map(|id| person_name(self.names, id)).transpose();
        let agent =
            |id: Option<Uuid>| id.and_then(|id| self.agents.get(Some(child.space_id), id).cloned());
        let (decided_by, decided_by_former) = self.proposal_decider(child, row)?;
        let approval_mark = proposal_approval_mark(child, decided_by.as_deref(), reverses);
        Ok(KnowledgeProposal {
            relayed: None,
            channel: None,
            channel_code: None,
            channel_values: Map::new(),
            erased: self.erased_proposal(child),
            taken_back_by: self.proposal_taken_back_by(child),
            id: child.id.to_string(),
            action: proposal_action(&child.action)?,
            status: PersonRequestStatus::try_from(child.status.as_str())?,
            target: proposal_target(entry, self.settings, self.linkable_entries),
            revision: child.revision,
            hash: hash.to_owned(),
            requested_by: person_name(self.names, child.requested_by)?,
            requester_agent_id: child.requester_agent_id.map(|id| id.to_string()),
            requester_agent_name: agent(child.requester_agent_id),
            reviser_agent_id: child.reviser_agent_id.map(|id| id.to_string()),
            reviser_agent_name: agent(child.reviser_agent_id),
            revised_by: person(child.revised_by)?,
            revised_at: child.revised_at.map(wire_time),
            outdated: (child.status == "pending")
                .then_some(reverses.is_none() && proposal_outdated(child, entry)),
            new_path: child.new_path.clone(),
            new_name: child.new_display_name.clone(),
            proposed_title: proposed_title.to_owned(),
            clear_name: child.clear_display_name,
            new_summary: child.new_summary.clone(),
            new_content: None,
            rule_change,
            viewed: self.proposal_viewed(child.id, hash),
            new_rule: child.new_rule,
            base_version: child.base_version,
            rationale: child.rationale.clone(),
            base_path: child.base_path.clone(),
            base_name: proposal_base_name(child, entry),
            base_name_explicit: child.base_display_name.is_some(),
            decided_by,
            decided_by_former,
            decided_at: child.decided_at.map(wire_time),
            approval_mark,
            edited: if child.edited {
                ProposalEditState::Edited
            } else {
                ProposalEditState::Unchanged
            },
            reject_reason: None,
            decline_reason: None,
            decline_duplicate_of: None,
            decisions: self.decisions(child, entry, hash, reverses),
            created_at: wire_time(child.created_at),
            attached: Vec::new(),
            removed: Vec::new(),
        })
    }

    fn proposal_viewed(&self, child_id: Uuid, hash: &str) -> Option<bool> {
        self.mode
            .reader(self.caller)
            .filter(|caller| !caller.is_agent())
            .map(|_| {
                self.viewed
                    .get(&child_id)
                    .is_some_and(|stored| stored == hash)
            })
    }

    fn decisions(
        &self,
        child: &proposal::Model,
        entry: &entry::Model,
        hash: &str,
        reverses: Option<Uuid>,
    ) -> Vec<RequestDecision> {
        if child.erased_at.is_some() {
            return Vec::new();
        }
        let Some(caller) = self.caller else {
            return Vec::new();
        };
        if self
            .spaces
            .get(&child.space_id)
            .is_some_and(|space| space.hold.is_some())
        {
            return Vec::new();
        }
        let rule_change = super::knowledge_rules::is_rule_change(entry, child);
        let role = self.roles.get(&child.space_id).copied().flatten();
        let can_decide = !caller.is_agent()
            && role.is_some_and(|role| {
                super::knowledge_proposals::proposal_visible(role, rule_change)
            });
        let can_approve = !caller.is_agent()
            && matches!(
                (role, stored_id(&caller.person_id)),
                (Some(role), Some(reader_id))
                    if super::knowledge_proposals::proposal_viewable(
                        role,
                        reader_id,
                        child,
                        entry,
                        reverses,
                    )
            );
        let mut decisions = Vec::new();
        if can_approve {
            decisions.push(proposal_decision(
                "approve_knowledge",
                "Approve",
                child,
                hash,
                rule_change,
            ));
        }
        if child.status == "pending" && can_decide {
            decisions.push(proposal_decision(
                if reverses.is_some() {
                    "dismiss_knowledge"
                } else {
                    "decline_knowledge"
                },
                if reverses.is_some() {
                    "Dismiss"
                } else {
                    "Decline"
                },
                child,
                hash,
                false,
            ));
        }
        decisions
    }

    /// Whether this reader reads a pending change in full.
    fn reads_change(&self, row: &space_person_request::Model) -> bool {
        row.operation.is_some()
            && row.status == "pending"
            && self
                .mode
                .reader(self.caller)
                .is_some_and(|reader| is_party(reader, row))
            && row.space_id.is_none_or(|id| self.can_read_space(id))
    }

    fn word_change(
        &self,
        item: &mut PersonRequestListItem,
        row: &space_person_request::Model,
    ) -> Result<(), PersonRequestError> {
        if row.operation.is_none() {
            return Ok(());
        }
        let Some(RequestWords::Approval(words)) = &mut item.words else {
            return Ok(());
        };
        words.server_worded = true;
        if erase_target(row).is_some() {
            words.action = self.erase_targets.title(row.id, erase_version(row));
            return Ok(());
        }
        let Some(details) = row.details.as_ref().filter(|_| self.reads_change(row)) else {
            return Ok(());
        };
        let mut values = approval_values(Some(details)).map_err(anyhow::Error::from)?;
        if let Some(at) = values.iter().position(|value| value.name == "Change") {
            words.action = values.remove(at).value;
        }
        // Stored work lines name what the approver could read at the ask; the reading names it anew.
        if row.space_id.is_none() {
            drop_work_lines(&mut values);
        }
        words
            .values
            .extend(values.into_iter().map(ApprovalValueView::from));
        Ok(())
    }

    fn ownership_words(
        &self,
        row: &space_person_request::Model,
        readable_goals: &HashSet<Uuid>,
    ) -> Result<RequestWords, PersonRequestError> {
        let goal = self.goal(row).ok_or(PersonRequestError::NotFound)?;
        let offerer = person_name(self.names, row.requested_by)?;
        let key = format_key(KeyKind::Goal, goal.number);
        let recipient = row
            .waits_on
            .or(row.decided_by)
            .map(|id| person_name(self.names, id))
            .transpose()?;
        let (title, owner) = if readable_goals.contains(&goal.id) {
            let previous = row
                .values
                .as_ref()
                .and_then(|v| v["previous_owner"].as_str());
            let owner_id = if row.status == "resolved"
                && row.resolution_decision.as_deref() == Some("accept_goal")
            {
                previous.and_then(stored_id).unwrap_or(goal.owner_person_id)
            } else {
                goal.owner_person_id
            };
            (
                Some(goal.title.as_str()),
                Some(person_name(self.names, owner_id)?),
            )
        } else {
            (None, None)
        };
        let ask = compose_ownership_ask(
            OwnershipAsk::builder()
                .offerer(offerer.as_str())
                .goal_key(key.as_str())
                .title(title)
                .owner(owner.as_deref())
                .recipient(recipient.as_deref())
                .withdrawn(row.status == "withdrawn")
                .build(),
        );
        Ok(RequestWords::Ownership {
            goal: super::goals::GoalRequest { id: goal.id, key },
            ask: ask.english(),
        })
    }

    fn goal_proposal_words(
        &self,
        row: &space_person_request::Model,
    ) -> Result<RequestWords, PersonRequestError> {
        let rationale = row.values.as_ref().and_then(|v| v["rationale"].as_str());
        let goal = self.goal(row).ok_or(PersonRequestError::NotFound)?;
        Ok(RequestWords::Proposal(ProposalWords {
            erased_at: None,
            proposals: vec![ProposalWordItem {
                id: goal.id.to_string(),
                removes_rule: None,
                goal: None,
                effects: None,
                preview: None,
                rationale: rationale.map(str::to_owned),
                base_version: (row.kind == "goal_change")
                    .then(|| row.values.as_ref().and_then(|v| v["base_version"].as_i64()))
                    .flatten(),
                target: ProposalWordTarget {
                    kind: "goal".into(),
                    id: goal.id.to_string(),
                    key: format_key(KeyKind::Goal, goal.number),
                    short_link: super::short_links::short_link(
                        self.settings,
                        super::LinkKind::Goal,
                        &goal.link_token,
                    ),
                },
                difference: row
                    .values
                    .as_ref()
                    .and_then(|v| v.get("lines"))
                    .cloned()
                    .map(serde_json::from_value)
                    .transpose()
                    .map_err(anyhow::Error::from)?
                    .unwrap_or_default(),
            }],
            note: None,
        }))
    }

    fn request_words(
        &self,
        row: &space_person_request::Model,
        readable_goals: &HashSet<Uuid>,
    ) -> Result<Option<RequestWords>, PersonRequestError> {
        let words = match row.kind.as_str() {
            "agent_join" => self.join_approval_words(row)?,
            "ownership" => self.ownership_words(row, readable_goals)?,
            "goal_proposal" | "goal_change" => self.goal_proposal_words(row)?,
            "knowledge" => self.proposal_words(row)?,
            "approval"
                if row.status == "pending" && row.operation.as_deref() == Some("leave_space") =>
            {
                let space_name = row
                    .space_id
                    .and_then(|id| self.spaces.get(&id))
                    .map(|space| space.name.as_str());
                if let Some(name) = space_name
                    && let Some(words) = pending_leave_words(row, name, self.leave_projection)?
                {
                    return Ok(Some(RequestWords::Approval(words)));
                }
                return request_words(row, self.goal(row), None, &self.settings.catalogs);
            }
            _ => {
                return request_words(
                    row,
                    self.goal(row),
                    self.approval_files.get(&row.id).cloned(),
                    &self.settings.catalogs,
                );
            }
        };
        Ok(Some(words))
    }

    fn join_approval_words(
        &self,
        row: &space_person_request::Model,
    ) -> Result<RequestWords, PersonRequestError> {
        let agent_name = row
            .requester_agent_id
            .and_then(|id| self.agents.get(row.space_id, id).cloned())
            .unwrap_or_default();
        let space_name = row
            .space_id
            .and_then(|id| self.spaces.get(&id))
            .map(|space| space.name.as_str())
            .unwrap_or_default();
        let sponsor_name = person_name(self.names, row.requested_by)?;
        let mut values = vec![
            ApprovalValueView::from(ApprovalValue {
                name: "Agent".into(),
                value: agent_name.clone(),
            }),
            ApprovalValueView::from(ApprovalValue {
                name: "Sponsor".into(),
                value: sponsor_name,
            }),
        ];
        if let Some(mark) = row
            .requester_agent_id
            .and_then(|id| self.vendor_marks.get(&id))
        {
            values.push(ApprovalValueView::from(ApprovalValue {
                name: "Tool".into(),
                value: format_vendor_mark(mark),
            }));
        }
        values.extend(
            approval_values(row.values.as_ref())
                .map_err(anyhow::Error::from)?
                .into_iter()
                .map(ApprovalValueView::from),
        );
        if self.viewer_joins.contains(&row.id) {
            show_viewer_role(&mut values);
        }
        Ok(RequestWords::Approval(ApprovalWords {
            gate: None,
            gate_wording: None,
            action: join_approval_action(&self.join_asker(row, &agent_name)?, space_name),
            action_code: None,
            action_values: None,
            values,
            meanwhile: None,
            meanwhile_code: None,
            meanwhile_values: None,
            file: None,
            leave_handoffs: None,
            server_worded: false,
            server_acted: true,
        }))
    }

    /// The asking agent as the action names it: `agents` holds the bare name for a person on the web.
    fn join_asker(
        &self,
        row: &space_person_request::Model,
        agent: &str,
    ) -> Result<String, PersonRequestError> {
        // An agent's summary list is read as its sponsor, with `agents` in the agent's form already.
        let qualifies = !agent.is_empty()
            && !matches!(self.mode, RequestProjectionMode::AgentSummary(_))
            && self.caller.is_some_and(|caller| {
                !qualifies_for_caller(caller)
                    && stored_id(caller.person_id()) != Some(row.requested_by)
            });
        let sponsor = qualifies
            .then(|| person_name(self.names, row.requested_by))
            .transpose()?;
        Ok(qualified_agent_name(agent, sponsor.as_deref()))
    }

    fn proposal_words(
        &self,
        row: &space_person_request::Model,
    ) -> Result<RequestWords, PersonRequestError> {
        let proposals = self
            .children
            .iter()
            .filter(|(child, _)| child.request_id == row.id)
            .map(|(child, entry)| {
                let entry = entry
                    .as_ref()
                    .ok_or_else(|| anyhow::anyhow!("Proposal target is missing"))?;
                let difference = self
                    .differences
                    .get(&child.id)
                    .ok_or_else(|| anyhow::anyhow!("Proposal difference is missing"))?;
                Ok(ProposalWordItem {
                    id: child.id.to_string(),
                    removes_rule: Some(difference.removes_rule),
                    goal: None,
                    effects: None,
                    preview: None,
                    rationale: None,
                    base_version: None,
                    target: ProposalWordTarget {
                        kind: "entry".to_owned(),
                        id: entry.id.to_string(),
                        key: format_key(KeyKind::Knowledge, entry.number),
                        short_link: self.entry_short_link(entry),
                    },
                    difference: difference.rows.clone(),
                })
            })
            .collect::<Result<Vec<_>, PersonRequestError>>()?;
        let erased_at = if proposals.is_empty() {
            self.erased.get(&row.id).map(|at| ApiTime(at.to_utc()))
        } else {
            None
        };
        Ok(RequestWords::Proposal(ProposalWords {
            erased_at,
            proposals,
            note: row.reverses_decision.and(row.prompt.clone()),
        }))
    }
    fn entry_short_link(&self, entry: &entry::Model) -> Option<String> {
        entry_short_link(entry, self.settings, self.linkable_entries)
    }
}

fn entry_short_link(
    entry: &entry::Model,
    settings: &LibrarySettings,
    linkable_entries: &HashSet<Uuid>,
) -> Option<String> {
    linkable_entries
        .contains(&entry.id)
        .then(|| short_link(settings, LinkKind::Knowledge, &entry.link_token))
        .flatten()
}

pub(super) fn join_approval_action(agent_name: &str, space_name: &str) -> String {
    format!("{agent_name}'s request to work in {space_name}")
}

fn format_vendor_mark(mark: &AgentVendorMark) -> String {
    match mark.strength {
        Some(VendorStrength::Verified) => format!("{} · verified", mark.vendor_name),
        _ if mark.vendor_name.trim().is_empty() => {
            "Nothing checked this: the tool named itself".to_owned()
        }
        _ => format!(
            "{} · nothing checked this: the tool named itself",
            mark.vendor_name
        ),
    }
}

fn knowledge_resolution(
    row: &space_person_request::Model,
    children: &[(proposal::Model, Option<entry::Model>)],
    proposals: &[KnowledgeProposal],
) -> Option<(&'static str, String, bool)> {
    let decision = row
        .decision_id
        .filter(|_| row.kind == "knowledge" && row.status == "resolved")?;
    let (child, _) = children
        .iter()
        .find(|(child, _)| child.request_id == row.id && child.decision_id == Some(decision))?;
    let id = child.id.to_string();
    let closing = proposals.iter().find(|proposal| {
        proposal.id == id
            && matches!(
                proposal.status,
                PersonRequestStatus::Approved
                    | PersonRequestStatus::Rejected
                    | PersonRequestStatus::Dismissed
            )
    })?;
    let (decision, outcome) =
        knowledge_decision_outcome(closing.status.as_str(), closing.reject_reason.as_deref());
    let bare = closing.status != PersonRequestStatus::Rejected || closing.reject_reason.is_none();
    Some((decision, outcome, bare))
}

pub(super) fn knowledge_decision_outcome(
    status: &str,
    reason: Option<&str>,
) -> (&'static str, String) {
    if status == "approved" {
        ("approve_knowledge", "Approved".into())
    } else if status == "dismissed" {
        ("dismiss_knowledge", "Dismissed".into())
    } else {
        ("decline_knowledge", reason.unwrap_or("Declined").to_owned())
    }
}

fn request_receipts(row: &space_person_request::Model) -> RequestReceipts {
    RequestReceipts {
        picked_up_at: row
            .requester_agent_id
            .and(row.picked_up_at)
            .map(|at| ApiTime(at.with_timezone(&Utc))),
        addressed: None,
    }
}

fn hand_offs(history: &[RequestAssignment]) -> Vec<RequestHandOff> {
    history
        .iter()
        .map(|assignment| {
            let kind = if assignment.cause == "handed_off" {
                RequestHandOffKind::HandOff
            } else if assignment.by.is_some() {
                RequestHandOffKind::Reassigned
            } else {
                RequestHandOffKind::PassedOn
            };
            let (reason, reason_code, reason_values) =
                match passed_reason_message(&assignment.cause) {
                    Some((code, msg)) => (
                        assignment.reason.clone().unwrap_or_else(|| msg.english()),
                        Some(code.to_owned()),
                        Some(Value::Object(msg.values().unwrap_or_default())),
                    ),
                    None => (
                        assignment
                            .reason
                            .clone()
                            .unwrap_or_else(|| assignment.cause.clone()),
                        None,
                        None,
                    ),
                };
            RequestHandOff {
                kind,
                from: assignment.from.clone(),
                to: assignment.to.clone(),
                by: assignment.by.clone(),
                reason,
                reason_code,
                reason_values,
                at: assignment.at,
                not_me: None,
            }
        })
        .collect()
}

fn drops_goal(row: &space_person_request::Model, decision: &str) -> Option<bool> {
    let drops = row.kind == "goal_change"
        && matches!(decision, "approve_goal" | "approve_request")
        && row
            .values
            .as_ref()
            .is_some_and(|values| values["drop_reason"].is_string());
    drops.then_some(true)
}

fn goal_edited(row: &space_person_request::Model, decision: &str) -> Option<bool> {
    let edited = matches!(row.kind.as_str(), "goal_proposal" | "goal_change")
        && decision == "approve_goal"
        && row
            .values
            .as_ref()
            .is_some_and(|values| values["edited"].as_bool() == Some(true));
    edited.then_some(true)
}

fn request_state(row: &space_person_request::Model) -> Result<RequestState, PersonRequestError> {
    Ok(match PersonRequestStatus::try_from(row.status.as_str())? {
        PersonRequestStatus::Pending => RequestState::Open,
        PersonRequestStatus::Approved
        | PersonRequestStatus::Dismissed
        | PersonRequestStatus::Rejected
        | PersonRequestStatus::Resolved => RequestState::Resolved,
        PersonRequestStatus::Withdrawn => RequestState::Withdrawn,
        PersonRequestStatus::Stale => RequestState::Stale,
    })
}

pub(super) fn own_party_approval_mark(decider_name: &str, agent_proposed: bool) -> String {
    if agent_proposed {
        format!("{decider_name}'s own agent's work")
    } else {
        format!("{decider_name}'s own proposal")
    }
}

fn person_name(names: &HashMap<String, String>, id: Uuid) -> Result<String, PersonRequestError> {
    names
        .get(&id.to_string())
        .cloned()
        .ok_or_else(|| anyhow::anyhow!("Person name is missing").into())
}
pub(super) fn person(
    names: &HashMap<String, String>,
    id: Uuid,
) -> Result<PersonRequestPerson, PersonRequestError> {
    Ok(PersonRequestPerson {
        id: id.to_string(),
        name: person_name(names, id)?,
        former: false,
    })
}
fn proposal_action(action: &str) -> Result<PersonRequestAction, PersonRequestError> {
    match action {
        "create" => Ok(PersonRequestAction::Create),
        "change" => Ok(PersonRequestAction::Change),
        "delete" => Ok(PersonRequestAction::Delete),
        _ => Err(anyhow::anyhow!("Invalid proposal action").into()),
    }
}

fn request_cursor(
    binding: &CursorBinding,
    row: &space_person_request::Model,
    audience: RequestAudience,
) -> Result<String, PersonRequestError> {
    if audience == RequestAudience::SharedChannel {
        return Ok(encode_keyset(binding, SortKey::Integer(0), row.id));
    }
    let number = row
        .number
        .ok_or_else(|| anyhow::anyhow!("Space request cursor requires a number"))?;
    let position = serde_json::to_string(&PersonRequestAfter {
        created_at: wire_time(row.created_at),
        number,
    })
    .map_err(anyhow::Error::from)?;
    Ok(encode_keyset(binding, SortKey::Text(position), row.id))
}

type ProjectionContext = (
    (HashMap<Uuid, SpaceIdentity>, HashSet<Uuid>),
    HashMap<Uuid, Option<SpaceRole>>,
    HashMap<Uuid, space_task::Model>,
    HashMap<Uuid, Vec<Uuid>>,
);

async fn request_agent_counts(
    handle: OperationHandle<'_>,
    caller: Option<&Caller>,
    rows: &[space_person_request::Model],
    (mode, now): (RequestProjectionMode<'_>, DateTime<Utc>),
) -> Result<HashMap<(Uuid, Uuid), i64>, PersonRequestError> {
    let Some(caller) = caller else {
        return Ok(HashMap::new());
    };
    if matches!(mode, RequestProjectionMode::AgentSummary(_)) || caller.is_agent() {
        return Ok(HashMap::new());
    }
    let person = stored_id(caller.person_id());
    let askers: BTreeSet<_> = rows
        .iter()
        .filter(|row| row.status == "pending" && row.waits_on == person)
        .filter_map(|row| Some((row.requested_by, row.requester_agent_id?)))
        .collect();
    if askers.is_empty() {
        return Ok(HashMap::new());
    }
    let reopened = super::goals::reopened_gates(
        handle.transaction(),
        super::goals::GateScope::Tenant(&caller.tenant_id, caller.token_space()),
        now,
    )
    .await?;
    Ok(WaitingRequestRepository::builder()
        .token_space(caller.token_space())
        .now(now)
        .connection(handle.transaction())
        .tenant(caller.tenant_id.as_str())
        .person(caller.person_id())
        .reopened_gates(reopened)
        .build()
        .agent_counts(askers)
        .await?)
}

async fn projection_context(
    handle: OperationHandle<'_>,
    caller: Option<&Caller>,
    rows: &[space_person_request::Model],
    mode: RequestProjectionMode<'_>,
) -> Result<ProjectionContext, PersonRequestError> {
    let tenant_requests: Vec<_> = rows
        .iter()
        .filter(|row| row.space_id.is_none())
        .map(|row| row.id)
        .collect();
    let mut attached = HashMap::<_, Vec<_>>::new();
    for (_, request, space) in pending_attachments(handle.transaction(), &tenant_requests).await? {
        attached.entry(request).or_default().push(space);
    }
    let space_ids: Vec<Uuid> = rows
        .iter()
        .filter_map(|row| row.space_id)
        .chain(attached.values().flatten().copied())
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    let (spaces, private) = load_projection_spaces(handle, caller, rows, &space_ids, mode).await?;
    let roles = match caller {
        Some(caller)
            if !caller.is_agent()
                || !rows
                    .iter()
                    .all(|row| super::person_request_withdraw::asking_join(caller, row)) =>
        {
            space_roles(handle, caller, &space_ids).await?
        }
        _ => space_ids.iter().map(|id| (*id, None)).collect(),
    };
    let tasks = request_tasks(handle, rows).await?;
    Ok(((spaces, private), roles, tasks, attached))
}

async fn load_projection_spaces(
    handle: OperationHandle<'_>,
    caller: Option<&Caller>,
    rows: &[space_person_request::Model],
    space_ids: &[Uuid],
    mode: RequestProjectionMode<'_>,
) -> Result<(HashMap<Uuid, SpaceIdentity>, HashSet<Uuid>), PersonRequestError> {
    let Some(row) = rows.first() else {
        return Ok(Default::default());
    };
    let repo = SpaceRepository::builder()
        .connection(handle.transaction())
        .build();
    let tenant = row.tenant_id.to_string();
    if matches!(mode, RequestProjectionMode::ActiveAgentSummary) {
        let Some(agent) = caller.and_then(|c| c.agent.as_ref().map(|a| (c, a))) else {
            return Ok(Default::default());
        };
        let pair = (
            require_stored_id(agent.0.person_id())?,
            require_stored_id(&agent.1.id)?,
        );
        return Ok(repo
            .identities_for_active_agent(&tenant, space_ids, pair, handle.catalogs())
            .await?);
    }
    let (spaces, private) = repo
        .identities_with_private(&tenant, space_ids, handle.catalogs())
        .await?;
    if spaces.len() != space_ids.len() {
        return Err(anyhow::anyhow!("Space has no current identity").into());
    }
    Ok((spaces, private))
}

async fn space_roles(
    handle: OperationHandle<'_>,
    caller: &Caller,
    space_ids: &[Uuid],
) -> Result<HashMap<Uuid, Option<SpaceRole>>, PersonRequestError> {
    let mut roles: HashMap<Uuid, Option<SpaceRole>> =
        space_ids.iter().map(|id| (*id, None)).collect();
    for (space, role) in readable_space_roles(handle.transaction(), caller, space_ids).await? {
        roles.insert(space, Some(role));
    }
    Ok(roles)
}

async fn request_tasks(
    handle: OperationHandle<'_>,
    rows: &[space_person_request::Model],
) -> Result<HashMap<Uuid, space_task::Model>, PersonRequestError> {
    let task_ids: Vec<Uuid> = rows
        .iter()
        .filter_map(|row| row.from_task_id)
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    let tasks: HashMap<Uuid, space_task::Model> = TaskRepository::builder()
        .connection(handle.transaction())
        .build()
        .by_ids(&task_ids)
        .await?
        .into_iter()
        .map(|task| (task.id, task))
        .collect();
    if tasks.len() != task_ids.len() {
        return Err(PersonRequestError::NotFound);
    }
    Ok(tasks)
}

type GoalsAndPursuits = (
    HashMap<Uuid, space_goal::Model>,
    HashMap<Uuid, Vec<space_goal_pursuit::Model>>,
);

async fn goals_and_pursuits(
    handle: OperationHandle<'_>,
    rows: &[space_person_request::Model],
    relays: &HashMap<Uuid, relay::Model>,
) -> Result<GoalsAndPursuits, PersonRequestError> {
    let goals = request_goals(handle, rows).await?;
    let pursuits = request_goal_pursuits(handle, rows, relays).await?;
    Ok((goals, pursuits))
}

async fn request_goals(
    handle: OperationHandle<'_>,
    rows: &[space_person_request::Model],
) -> Result<HashMap<Uuid, space_goal::Model>, PersonRequestError> {
    let ids: BTreeSet<_> = rows.iter().filter_map(|row| row.goal_id).collect();
    Ok(GoalRepository::builder()
        .connection(handle.transaction())
        .build()
        .by_ids(&ids.into_iter().collect::<Vec<_>>())
        .await?
        .into_iter()
        .map(|goal| (goal.id, goal))
        .collect())
}

async fn request_goal_pursuits(
    handle: OperationHandle<'_>,
    rows: &[space_person_request::Model],
    relays: &HashMap<Uuid, relay::Model>,
) -> Result<HashMap<Uuid, Vec<space_goal_pursuit::Model>>, PersonRequestError> {
    let ids: Vec<Uuid> = rows
        .iter()
        .filter(|row| {
            matches!(
                row.kind.as_str(),
                "achievement" | "blocked_goal" | "ownership" | "goal_change"
            ) && row.decision_id.is_some_and(|id| relays.contains_key(&id))
        })
        .filter_map(|row| row.goal_id)
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    let rows = GoalPursuitRepository::builder()
        .connection(handle.transaction())
        .build()
        .for_goals(&ids)
        .await?;
    let mut grouped: HashMap<Uuid, Vec<space_goal_pursuit::Model>> = HashMap::new();
    for pursuit in rows {
        grouped.entry(pursuit.goal_id).or_default().push(pursuit);
    }
    Ok(grouped)
}

fn achievement_bound(row: &space_person_request::Model, operation: &str) -> DecisionBound {
    let goal = row.goal_id.map(|id| id.to_string()).unwrap_or_default();
    if matches!(operation, "not_yet_goal" | "answer_goal" | "ack_goal") {
        DecisionBound::Goal { goal }
    } else {
        DecisionBound::GoalRevision {
            goal,
            revision: row.target_version,
        }
    }
}

fn agent_bound(row: &space_person_request::Model) -> DecisionBound {
    DecisionBound::Agent {
        agent: row
            .requester_agent_id
            .map(|id| id.to_string())
            .unwrap_or_default(),
        space: row.space_id.map(|id| id.to_string()).unwrap_or_default(),
    }
}

fn agent_join_decision(
    row: &space_person_request::Model,
    operation: &str,
    label: &str,
) -> RequestDecision {
    RequestDecision {
        bound: agent_bound(row),
        channel_limit: if operation == "ok_agent" {
            "step_up_or_web"
        } else {
            "ordinary"
        }
        .into(),
        ..request_decision(operation, label, row.target_version)
    }
}

fn request_decision_for(
    row: &space_person_request::Model,
    operation: &str,
    label: &str,
) -> RequestDecision {
    let mut decision = request_decision(operation, label, row.target_version);
    if operation == "answer_request" && row.take_option_id.is_some() {
        decision.required_parts = vec![DecisionRequiredParts::Name("option".into())];
    }
    decision
}

fn request_decision(operation: &str, label: &str, version: i64) -> RequestDecision {
    RequestDecision {
        operation: operation.into(),
        label: label.into(),
        required_parts: if operation == "answer_request" {
            vec![DecisionRequiredParts::OneOf {
                one_of: vec!["option".into(), "text".into()],
            }]
        } else {
            Vec::new()
        },
        bound: DecisionBound::Version { version },
        requires_step_up: false,
        channel_limit: if operation == "approve_request" {
            "step_up_or_web"
        } else {
            "ordinary"
        }
        .into(),
    }
}

fn pending_decisions(proposals: &[KnowledgeProposal]) -> Vec<RequestDecision> {
    proposals
        .iter()
        .filter(|proposal| proposal.status == PersonRequestStatus::Pending)
        .flat_map(|proposal| proposal.decisions.clone())
        .collect()
}

fn move_decision(operation: &str, label: &str) -> RequestDecision {
    RequestDecision {
        operation: operation.into(),
        label: label.into(),
        required_parts: vec![
            DecisionRequiredParts::Name("to".into()),
            DecisionRequiredParts::Name("reason".into()),
        ],
        bound: DecisionBound::Empty {},
        requires_step_up: false,
        channel_limit: "ordinary".into(),
    }
}

async fn decider_rosters(
    tx: &DatabaseTransaction,
    tenant: &str,
    reader: Option<&Caller>,
    rows: &[space_person_request::Model],
    mode: RequestProjectionMode<'_>,
) -> Result<HashMap<Uuid, Vec<member::Model>>, PersonRequestError> {
    if reader.is_none_or(|c| c.is_agent() || c.tenant_kind == TenantKind::Personal) {
        return Ok(HashMap::new());
    }
    if !matches!(
        mode,
        RequestProjectionMode::Full | RequestProjectionMode::FullWithHeldEdits
    ) {
        return Ok(HashMap::new());
    }
    let space_ids: Vec<Uuid> = rows
        .iter()
        .filter(|row| row.status == "pending" && row.operation.is_none())
        .filter_map(|row| row.space_id)
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    if space_ids.is_empty() {
        return Ok(HashMap::new());
    }
    let mut rosters = HashMap::<Uuid, Vec<member::Model>>::new();
    for member in MemberRepository::builder()
        .connection(tx)
        .build()
        .active_in_spaces(tenant, &space_ids)
        .await?
    {
        rosters.entry(member.space_id).or_default().push(member);
    }
    Ok(rosters)
}

fn resolution_outcome_code(
    row: &space_person_request::Model,
    relay: Option<&RequestRelay>,
    catalogs: &lorebay_messages::Catalogs,
) -> (Option<String>, Option<Map<String, Value>>) {
    let found = relay
        .and_then(|relay| relay.mapped_option.as_ref())
        .and_then(|option| {
            option
                .label_code
                .as_ref()
                .map(|code| (code.clone(), option.label_values.clone()))
        })
        .or_else(|| {
            row.resolution_option_id
                .and_then(|id| decode_request_option(row, &id.to_string(), catalogs))
                .and_then(|decoded| decoded.code.map(|code| (code, decoded.values)))
        });
    match found {
        Some((code, values)) => (Some(code), values),
        None => (None, None),
    }
}

fn held_option(
    row: &space_person_request::Model,
    id: Uuid,
    catalogs: &lorebay_messages::Catalogs,
) -> HeldOption {
    let id = id.to_string();
    let decoded = decode_request_option(row, &id, catalogs);
    HeldOption {
        id,
        label: decoded
            .as_ref()
            .map(|text| text.text.clone())
            .unwrap_or_default(),
        label_code: decoded.as_ref().and_then(|text| text.code.clone()),
        label_values: decoded.and_then(|text| text.values),
    }
}

fn result_decision(
    operation: &str,
    label: &str,
    required_parts: Vec<DecisionRequiredParts>,
    bound: DecisionBound,
) -> RequestDecision {
    RequestDecision {
        operation: operation.into(),
        label: label.into(),
        required_parts,
        bound,
        requires_step_up: false,
        channel_limit: "ordinary".into(),
    }
}

fn request_words(
    row: &space_person_request::Model,
    goal: Option<&space_goal::Model>,
    file: Option<ApprovalFileRef>,
    catalogs: &lorebay_messages::Catalogs,
) -> Result<Option<RequestWords>, PersonRequestError> {
    let host_words = HostWordsColumn::from_row(row);
    let words = match row.kind.as_str() {
        "ownership" => return Ok(None),
        "blocked_goal" => RequestWords::BlockedGoal {
            needs: row.prompt.clone().unwrap_or_default(),
        },
        "achievement" => RequestWords::Achievement(AchievementWords {
            checks: AchievementValues::read(row)?.checks,
        }),
        "question" => RequestWords::Question(question_words(row, &host_words, catalogs)),
        "approval" => {
            RequestWords::Approval(approval_words(row, goal, file, &host_words, catalogs)?)
        }
        "result" => RequestWords::Result(ResultWords {
            version: row.target_version,
            headline: row.prompt.clone().unwrap_or_default(),
        }),
        _ => return Ok(None),
    };
    Ok(Some(words))
}

fn question_words(
    row: &space_person_request::Model,
    host_words: &HostWordsColumn,
    catalogs: &lorebay_messages::Catalogs,
) -> QuestionWords {
    let prompt =
        DecodedText::from_pair(row.prompt.as_deref(), host_words.prompt.as_ref(), catalogs)
            .unwrap_or_else(|| DecodedText::plain(String::new()));
    let why = DecodedText::from_pair(row.why.as_deref(), host_words.why.as_ref(), catalogs);
    let meanwhile = DecodedText::from_pair(
        row.meanwhile.as_deref(),
        host_words.meanwhile.as_ref(),
        catalogs,
    );
    let if_no_answer = row.if_no_answer_at.and_then(|at| {
        let text = DecodedText::from_pair(
            row.if_no_answer_text.as_deref(),
            host_words.if_no_answer_text.as_ref(),
            catalogs,
        )?;
        Some(RequestIfNoAnswer {
            text: text.text,
            text_code: text.code,
            text_values: text.values,
            by: ApiTime(at.with_timezone(&Utc)),
        })
    });
    let options = row
        .options
        .as_ref()
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(|item| {
                    let (id, label, recommended) = decode_option_item(item, catalogs)?;
                    Some(RequestOption {
                        id,
                        label: label.text,
                        label_code: label.code,
                        label_values: label.values,
                        recommended,
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    QuestionWords {
        question: prompt.text,
        question_code: prompt.code,
        question_values: prompt.values,
        options,
        why: why.as_ref().map(|decoded| decoded.text.clone()),
        why_code: why.as_ref().and_then(|decoded| decoded.code.clone()),
        why_values: why.and_then(|decoded| decoded.values),
        meanwhile: meanwhile.as_ref().map(|decoded| decoded.text.clone()),
        meanwhile_code: meanwhile.as_ref().and_then(|decoded| decoded.code.clone()),
        meanwhile_values: meanwhile.and_then(|decoded| decoded.values),
        if_no_answer,
        take_option_id: row.take_option_id.map(|id| id.to_string()),
    }
}

fn approval_words(
    row: &space_person_request::Model,
    goal: Option<&space_goal::Model>,
    file: Option<ApprovalFileRef>,
    host_words: &HostWordsColumn,
    catalogs: &lorebay_messages::Catalogs,
) -> Result<ApprovalWords, PersonRequestError> {
    let prompt =
        DecodedText::from_pair(row.prompt.as_deref(), host_words.prompt.as_ref(), catalogs)
            .unwrap_or_else(|| DecodedText::plain(String::new()));
    let meanwhile = DecodedText::from_pair(
        row.meanwhile.as_deref(),
        host_words.meanwhile.as_ref(),
        catalogs,
    );
    let values = decode_approval_values(row.values.as_ref(), catalogs);
    Ok(ApprovalWords {
        gate: goal
            .filter(|_| row.gate.is_some() || request_check_id(row).is_none())
            .map(|goal| approval_gate_words(row, goal))
            .transpose()?,
        gate_wording: goal
            .map(|_| approval_gate_wording(row))
            .transpose()?
            .flatten(),
        action: prompt.text,
        action_code: prompt.code,
        action_values: prompt.values,
        values,
        meanwhile: meanwhile.as_ref().map(|decoded| decoded.text.clone()),
        meanwhile_code: meanwhile.as_ref().and_then(|decoded| decoded.code.clone()),
        meanwhile_values: meanwhile.and_then(|decoded| decoded.values),
        file,
        leave_handoffs: leave_handoffs(row),
        server_worded: false,
        server_acted: row.host_kind.is_some() || row.operation.is_some(),
    })
}

fn decode_approval_values(
    values: Option<&Value>,
    catalogs: &lorebay_messages::Catalogs,
) -> Vec<ApprovalValueView> {
    values
        .and_then(|value| {
            value
                .as_array()
                .or_else(|| value.get("values").and_then(Value::as_array))
        })
        .map(|items| {
            items
                .iter()
                .filter_map(|item| {
                    let (name, value) = decode_approval_value_item(item, catalogs)?;
                    Some(ApprovalValueView {
                        name: name.text,
                        name_code: name.code,
                        name_values: name.values,
                        value: value.text,
                        value_code: value.code,
                        value_values: value.values,
                    })
                })
                .collect()
        })
        .unwrap_or_default()
}

pub(super) fn approval_values(
    values: Option<&Value>,
) -> Result<Vec<ApprovalValue>, serde_json::Error> {
    let Some(values) = values else {
        return Ok(Vec::new());
    };
    if let Some(items) = values.get("values") {
        return serde_json::from_value(items.clone());
    }
    serde_json::from_value(values.clone())
}

pub(super) async fn effective_requests(
    tx: &DatabaseTransaction,
    rows: &[space_person_request::Model],
    now: DateTime<Utc>,
) -> Result<Vec<space_person_request::Model>, DbErr> {
    if rows.is_empty() {
        return Ok(Vec::new());
    }
    let ids: Vec<_> = rows.iter().map(|row| row.id).collect();
    let (holds, picks) = project_picks(tx, &ids, now).await?;
    computed_requests(tx, rows, &holds, &picks).await
}

pub(super) async fn computed_requests(
    tx: &DatabaseTransaction,
    rows: &[space_person_request::Model],
    holds: &[space_request_hold::Model],
    picks: &HashMap<Uuid, EffectivePick>,
) -> Result<Vec<space_person_request::Model>, DbErr> {
    let due = |row: &space_person_request::Model| {
        holds
            .iter()
            .filter(|hold| hold.request_id == row.id)
            .find_map(|hold| Some((hold, picks.get(&hold.id)?.expired_at()?)))
    };
    let voided: Vec<_> = rows
        .iter()
        .filter(|row| due(row).is_some_and(|(hold, _)| hold.kind == "not_me"))
        .collect();
    let closing = closing_voids(tx, &voided).await?;
    let mut reopened_deadlines = Vec::new();
    let mut computed: Vec<_> = rows
        .iter()
        .map(|row| {
            let mut row = row.clone();
            let Some((hold, deadline)) = due(&row) else {
                return row;
            };
            if hold.kind == "not_me" {
                apply_due_void(&mut row, hold.holder_person_id);
                if closing.contains(&row.id) {
                    close_void(&mut row, hold.holder_person_id);
                }
                apply_offer_void_meta(&mut row, deadline, None);
                if row.status == "pending" && row.kind == "approval" && row.gate.is_some() {
                    reopened_deadlines.push((row.id, deadline));
                }
            } else if row.host_kind.is_none()
                && row.status == "pending"
                && !is_erased_question(&row)
            {
                row.status = "resolved".into();
                row.decided_by = Some(hold.holder_person_id);
                row.decided_at = Some(deadline.fixed_offset());
                row.decided_channel = Some("web".into());
                row.resolution_decision = Some("answer_request".into());
                row.resolution_option_id = hold.option_id;
            }
            row
        })
        .collect();
    if !reopened_deadlines.is_empty() {
        let deadlines: HashMap<Uuid, DateTime<Utc>> = reopened_deadlines.into_iter().collect();
        let mut gate_rows: Vec<_> = computed
            .iter_mut()
            .filter_map(|row| deadlines.get(&row.id).map(|&at| (row, at)))
            .collect();
        super::goals::project_reopened_gates(tx, &mut gate_rows).await?;
    }
    Ok(computed)
}

/// The child step of a due Not me on a Knowledge batch: its declined proposal is pending again.
pub(super) fn reopen_voided_proposals(
    children: &mut [(proposal::Model, Option<entry::Model>)],
    holds: &[space_request_hold::Model],
    picks: &HashMap<Uuid, EffectivePick>,
) -> Result<(), sea_orm::DbErr> {
    let voided: BTreeSet<_> = holds
        .iter()
        .filter(|hold| {
            picks
                .get(&hold.id)
                .is_some_and(|pick| pick.expired_at().is_some())
        })
        .filter_map(|hold| hold.decision_id.filter(|_| hold.kind == "not_me"))
        .collect();
    for (child, _) in children {
        if child.decision_id.is_some_and(|id| voided.contains(&id)) {
            *child = reopened_proposal(child.clone()).try_into_model()?;
        }
    }
    Ok(())
}

type ResultVerdictContext = (
    HashMap<Uuid, space_task_verdict::Model>,
    HashMap<Uuid, space_task_result::Model>,
    HashMap<Uuid, ParentTask>,
);

async fn result_verdicts(
    (handle, state): (OperationHandle<'_>, &LibraryState),
    caller: Option<&Caller>,
    rows: &[space_person_request::Model],
) -> Result<ResultVerdictContext, PersonRequestError> {
    let verdict_ids: Vec<Uuid> = rows
        .iter()
        .filter(|row| row.kind == "result" && row.status == "resolved")
        .filter_map(|row| row.decision_id)
        .collect();
    let verdict_rows = TaskVerdictRepository::builder()
        .connection(handle.transaction())
        .build()
        .by_ids(&verdict_ids)
        .await?;
    let result_ids: Vec<Uuid> = verdict_rows.iter().map(|row| row.task_result_id).collect();
    let results = TaskResultRepository::builder()
        .connection(handle.transaction())
        .build()
        .by_ids(&result_ids)
        .await?
        .into_iter()
        .map(|row| (row.id, row))
        .collect();
    let decline_tasks =
        readable_duplicates(state, handle.transaction(), caller, &verdict_rows).await?;
    let verdicts = verdict_rows.into_iter().map(|row| (row.id, row)).collect();
    Ok((verdicts, results, decline_tasks))
}

pub(super) fn build_request_relay(
    relay: &relay::Model,
    agent_name: String,
    sponsor: PersonRequestPerson,
    mapped_option: Option<RelayOption>,
    attribution: Option<String>,
) -> RequestRelay {
    RequestRelay {
        agent: PersonRequestPerson {
            id: relay.agent_id.to_string(),
            name: agent_name,
            former: false,
        },
        sponsor,
        vendor: crate::RelayVendor {
            code: relay.vendor_code.clone(),
            name: relay.vendor_name.clone(),
            strength: relay.vendor_strength.clone(),
        },
        sign_in: RelaySignInRef {
            id: relay.sign_in_id.to_string(),
            tool: RelayTool {
                name: relay.tool_name.clone(),
                version: relay.tool_version.clone(),
            },
        },
        quote: relay.quote.clone(),
        mapped_option,
        attribution,
    }
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct RequestHistory {
    children: Vec<(proposal::Model, Option<entry::Model>)>,
    assignments: Vec<assignment::Model>,
    approvals: Vec<space_agent_approval::Model>,
    versions: Vec<version::Model>,
    differences: HashMap<Uuid, ProposalDifference>,
    duplicates: Vec<entry::Model>,
    linkable_entries: HashSet<Uuid>,
}

async fn projection_history(
    (handle, state): (OperationHandle<'_>, &LibraryState),
    (mode, reader, tenant): (RequestProjectionMode<'_>, Option<&Caller>, &str),
    rows: &[space_person_request::Model],
    (ids, holds, picks): (
        &[Uuid],
        &[space_request_hold::Model],
        &HashMap<Uuid, EffectivePick>,
    ),
) -> Result<RequestHistory, PersonRequestError> {
    let mut children = KnowledgeProposalRepository::builder()
        .connection(handle.transaction())
        .build()
        .children(ids)
        .await?;
    let assignments = RequestAssignmentRepository::builder()
        .connection(handle.transaction())
        .build()
        .for_requests(ids)
        .await?;
    let approvals = AgentApprovalRepository::builder()
        .connection(handle.transaction())
        .build()
        .for_requests(
            &rows
                .iter()
                .filter(|row| row.kind == "agent_join")
                .map(|row| row.id)
                .collect::<Vec<_>>(),
        )
        .await?;
    let versions = proposal_versions(handle.transaction(), &children).await?;
    let ids = children
        .iter()
        .filter_map(|(child, _)| child.decline_duplicate_of)
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect::<Vec<_>>();
    let duplicates = duplicate_entries(state, handle.transaction(), reader, &ids).await?;
    let linkable_entries = review_entry_links(
        (handle.transaction(), state),
        reader,
        children
            .iter()
            .filter_map(|(_, entry)| entry.as_ref())
            .chain(duplicates.iter()),
    )
    .await?;
    reopen_voided_proposals(&mut children, holds, picks)?;
    apply_held_edits(mode, reader, &mut children);
    let (children, versions, differences) =
        compare_proposals((handle, state), (reader, tenant), (children, versions)).await?;
    Ok(RequestHistory::builder()
        .children(children)
        .assignments(assignments)
        .approvals(approvals)
        .versions(versions)
        .differences(differences)
        .duplicates(duplicates)
        .linkable_entries(linkable_entries)
        .build())
}

async fn proposal_versions(
    tx: &DatabaseTransaction,
    children: &[(proposal::Model, Option<entry::Model>)],
) -> Result<Vec<version::Model>, DbErr> {
    let mut pairs = BTreeSet::new();
    for (child, entry) in children {
        if let Some(version) = child.base_version {
            pairs.insert((child.knowledge_id, version));
        }
        if let Some(version) = entry.as_ref().and_then(|entry| entry.latest_version) {
            pairs.insert((child.knowledge_id, version));
        }
    }
    KnowledgeVersionRepository::builder()
        .connection(tx)
        .build()
        .by_pairs(&pairs.into_iter().collect::<Vec<_>>())
        .await
}

pub(super) async fn duplicate_entries(
    state: &LibraryState,
    tx: &DatabaseTransaction,
    reader: Option<&Caller>,
    ids: &[Uuid],
) -> anyhow::Result<Vec<entry::Model>> {
    if ids.is_empty() {
        return Ok(Vec::new());
    }
    let duplicates = KnowledgeRepository::builder()
        .connection(tx)
        .build()
        .by_ids(ids)
        .await?;
    readable_entries(state, tx, reader, duplicates).await
}

pub(super) fn request_blocking(row: &space_person_request::Model) -> bool {
    (row.blocking || row.kind == "agent_join") && row.status == "pending"
}

pub(super) fn request_targets_task(kind: &str) -> bool {
    matches!(kind, "question" | "approval" | "result")
}

pub(super) fn request_wire_kind(row: &space_person_request::Model) -> &str {
    if matches!(row.kind.as_str(), "agent_join" | "approval") {
        "approval"
    } else if matches!(
        row.kind.as_str(),
        "knowledge" | "goal_proposal" | "goal_change"
    ) {
        "proposal"
    } else {
        &row.kind
    }
}

fn request_wire_verb(kind: &str) -> &'static str {
    match kind {
        "agent_join" | "approval" => "approve",
        "blocked_goal" => "answer",
        "ownership" | "achievement" | "goal_proposal" | "goal_change" => "decide",
        "question" => "answer",
        "knowledge" | "result" => "review",
        _ => "review",
    }
}

fn proposal_approval_mark(
    child: &proposal::Model,
    decided_by: Option<&str>,
    reverses: Option<Uuid>,
) -> Option<String> {
    if reverses.is_none()
        && child.status == "approved"
        && child.decided_by == Some(child.requested_by)
    {
        decided_by.map(|name| own_party_approval_mark(name, child.requester_agent_id.is_some()))
    } else {
        None
    }
}

fn proposal_target(
    entry: &entry::Model,
    settings: &LibrarySettings,
    linkable_entries: &HashSet<Uuid>,
) -> PersonRequestEntry {
    PersonRequestEntry {
        kind: "entry".to_owned(),
        id: entry.id.to_string(),
        key: Some(format_key(KeyKind::Knowledge, entry.number)),
        short_link: entry_short_link(entry, settings, linkable_entries),
        path: entry.path.clone(),
        title: super::knowledge::resolved_display_name(entry),
        title_code: None,
        title_values: None,
        version: entry.latest_version.or(Some(1)),
    }
}

pub(super) fn proposal_outdated(child: &proposal::Model, entry: &entry::Model) -> bool {
    proposal_basis_outdated(
        &child.action,
        (
            child.base_version,
            child.base_path.as_deref(),
            child.base_display_name.as_deref(),
        ),
        (
            entry.latest_version,
            &entry.path,
            entry.display_name.as_deref(),
        ),
    )
}

pub(crate) fn proposal_basis_outdated(
    action: &str,
    (base_version, base_path, base_display_name): (Option<i64>, Option<&str>, Option<&str>),
    (latest_version, entry_path, entry_display_name): (Option<i64>, &str, Option<&str>),
) -> bool {
    action != "create"
        && (latest_version != base_version
            || Some(entry_path) != base_path
            || entry_display_name != base_display_name)
}

pub(crate) fn open_proposal_outdated(meta: &OpenProposalMeta) -> bool {
    // Only an effectively reopened approval resets its base on settle; pending proposals and
    // effectively reopened declines keep their stored base and must still match the entry.
    meta.status != "approved"
        && meta.reverses_decision.is_none()
        && proposal_basis_outdated(
            &meta.action,
            (
                meta.base_version,
                meta.base_path.as_deref(),
                meta.base_display_name.as_deref(),
            ),
            (
                meta.entry_latest_version,
                &meta.entry_path,
                meta.entry_display_name.as_deref(),
            ),
        )
}

pub(super) fn proposal_decision(
    operation: &str,
    label: &str,
    child: &proposal::Model,
    hash: &str,
    requires_step_up: bool,
) -> RequestDecision {
    RequestDecision {
        operation: operation.into(),
        label: label.into(),
        required_parts: Vec::new(),
        bound: if operation == "dismiss_knowledge" {
            DecisionBound::ProposalId {
                proposal: child.id.to_string(),
            }
        } else {
            DecisionBound::Proposal {
                proposal: child.id.to_string(),
                hash: hash.into(),
            }
        },
        requires_step_up,
        channel_limit: if requires_step_up {
            "step_up_page"
        } else {
            "ordinary"
        }
        .into(),
    }
}

pub(super) fn format_decline_reason(
    reason: Option<DeclineReason>,
    path: Option<&str>,
    text: Option<&str>,
) -> Option<String> {
    let label = reason.map(|reason| {
        if reason == DeclineReason::Duplicate {
            path.map_or_else(
                || reason.label().into(),
                |path| format!("Duplicate of {path}"),
            )
        } else {
            reason.label().into()
        }
    });
    match (label, text) {
        (Some(label), Some(text)) => Some(format!("{label}: {text}")),
        (label, text) => label.or_else(|| text.map(str::to_owned)),
    }
}

fn goal_version_bound(row: &space_person_request::Model) -> DecisionBound {
    DecisionBound::GoalVersion {
        goal: row.goal_id.map(|id| id.to_string()).unwrap_or_default(),
        version: row.target_version,
    }
}

fn proposal_base_name(child: &proposal::Model, entry: &entry::Model) -> Option<String> {
    child.base_path.as_ref().map(|path| {
        let derived = (child.status == "pending" && path == &entry.path)
            .then_some(entry.derived_display_name.as_deref())
            .flatten();
        super::knowledge::display_name_or_derived(path, child.base_display_name.as_deref(), derived)
    })
}

fn request_due(row: &space_person_request::Model) -> Option<ApiTime> {
    row.acknowledged_for
        .or(row.if_no_answer_at)
        .map(|at| ApiTime(at.to_utc()))
}

fn approval_gate_wording(
    row: &space_person_request::Model,
) -> Result<Option<String>, PersonRequestError> {
    let Some(gate) = &row.gate else {
        return Ok(None);
    };
    let wording = super::goals::gate_wording(&gate["wording"]).map_err(anyhow::Error::from)?;
    Ok(Some(wording))
}

fn approval_gate_words(
    row: &space_person_request::Model,
    goal: &space_goal::Model,
) -> Result<String, PersonRequestError> {
    let key = format_key(KeyKind::Goal, goal.number);
    let words = if let Some(gate) = &row.gate {
        let wording = super::goals::gate_wording(&gate["wording"]).map_err(anyhow::Error::from)?;
        message!(
            messages,
            "request-approval-gate",
            goal = MessageValue::Text(key),
            wording = MessageValue::Text(wording)
        )
    } else {
        message!(
            messages,
            "request-approval-gate-unlisted",
            goal = MessageValue::Text(key)
        )
    };
    Ok(words.english())
}
