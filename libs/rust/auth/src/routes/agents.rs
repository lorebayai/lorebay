use axum::{
    Json,
    body::{Body, Bytes},
    extract::{
        DefaultBodyLimit, FromRequest, FromRequestParts, Path, Query, Request, State,
        rejection::{PathRejection, QueryRejection},
    },
    http::{HeaderMap, Method, StatusCode, header, request::Parts},
    response::{IntoResponse, Response},
};
use lorebay_core::{
    AgentDeparture, AgentDepartureKey, CallTarget, Caller, SpaceAccessError, TaskAccessError,
    TaskError, WriteCall, WriteKeyError, WriteOperation, Written, mark_general_role_refusal,
    record_write_outcome, record_write_refusal, write_once,
};
use lorebay_core::{
    AgentMembershipError, ArrivalsList, KnowledgeError, KnowledgeMap, KnowledgeMapItem,
    PageOptions, SessionRule, SpaceError, SpaceNews, decode_task_id, plugin_version,
    resolve_caller_namespace as read_namespace,
};
use lorebay_http::WriteOutcome;
use lorebay_http::{
    ApiQuery, ApiTime, HttpLimits, IdempotencyKey, Page, PageQuery, ProblemResponse, RouteCall,
    malformed, payload_too_large, present, server_internal,
};
use lorebay_http::{IdempotencyCaller, KeyedWrite, RecordedOutcome, RequestDigest, find_outcome};
use lorebay_messages::{Message, message};
use lorebay_problem::{ErrorCode, Problem, ProblemDocument};
use lorebay_types::Secret;
use sea_orm::TransactionTrait;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use typed_builder::TypedBuilder;
use utoipa::{IntoParams, ToSchema};
use uuid::Uuid;

use crate::AuthState;
use crate::caller::bearer;
use crate::domain::access::AgentCaller;
use crate::domain::agent_session_start::list_agent_arrivals_with_told;
use crate::domain::agents::{
    self, AgentConnection, AgentDetail, AgentError, AgentListOptions, AgentListPage,
    AgentPromptKind, AgentPromptResponse, AgentSort, AgentStatus,
};
use crate::domain::caller::VerifiedCaller;
use crate::domain::named_agents::{self, AgentControl, JoinSpaceInput, NamedAgentError, NamedJoin};
use crate::domain::renewal_token::{self, ClaimRenewalInput, RenewalError};
use crate::messages;
use crate::problem::{
    ACCESS_ROLE_NOT_ALLOWED, AuthProblem, SPACE_SLUG_TAKEN, TASK_CANCELED, TASK_CLAIM_LAPSED,
    TASK_FAILED, TASK_HELD, TASK_NOT_HOLDER, TASK_STATE_INVALID, agent_only, api_time,
    field_problem, idempotency_problem, internal_problem, not_found, not_found_problem,
    one_value_message, read_json, tenant_problem,
};

use person_join::{PersonJoinRequest, PersonJoinResponse, join_person};

mod person_join;
pub(super) mod runs;

#[derive(Clone, Debug, Deserialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct AgentPath {
    namespace: String,
    agent: String,
}

#[derive(Clone, Debug, Deserialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct JoinPath {
    namespace: String,
    space: String,
}

#[derive(Clone, Debug, Deserialize, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
#[serde(deny_unknown_fields)]
pub(crate) struct ControlRequest {
    #[serde(
        default,
        deserialize_with = "lorebay_http::present",
        skip_serializing_if = "Option::is_none"
    )]
    confirm: Option<bool>,
}

#[derive(Clone, Debug, Deserialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
#[serde(deny_unknown_fields)]
pub(crate) struct JoinRequest {
    name: Option<String>,
    #[serde(default, deserialize_with = "present")]
    #[schema(required = true, nullable = false)]
    code: Option<String>,
    rename_of: Option<String>,
    #[serde(default)]
    new_agent: bool,
}

#[derive(Clone, Debug, Deserialize, ToSchema, TypedBuilder, Serialize)]
#[builder(field_defaults(setter(into)))]
#[serde(deny_unknown_fields)]
pub(crate) struct JoinDecision {
    #[serde(default)]
    space: Option<String>,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct OkAgentWaitingResponse {
    #[builder(default = None)]
    #[serde(skip_serializing_if = "Option::is_none")]
    interval: Option<u64>,
    outcome: WriteOutcome,
    waiting_on: String,
    destination: String,
    request_id: String,
    key: String,
    #[schema(required = true)]
    short_link: Option<String>,
    space: String,
    agent: String,
}

#[derive(Clone, Debug, Serialize)]
#[serde(untagged)]
pub(crate) enum OkAgentResponse {
    Done(Box<DecidedAgentResponse>),
    Waiting(OkAgentWaitingResponse),
}

#[derive(Clone, Debug, Deserialize, ToSchema, TypedBuilder, Serialize)]
#[builder(field_defaults(setter(into)))]
#[serde(deny_unknown_fields)]
pub(crate) struct AgentDeclineRequest {
    #[serde(default)]
    space: Option<String>,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct DecidedAgentResponse {
    outcome: WriteOutcome,
    agent: AgentDetail,
}

#[derive(Clone, Debug, Deserialize, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct NamedAgentResponse {
    id: String,
    name: String,
}

#[derive(Clone, Debug, Deserialize, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct AdmissionResponse {
    agent_id: String,
    space_id: String,
    state: String,
    request: Option<String>,
    #[schema(required = true)]
    short_link: Option<String>,
    waiting_on: Vec<String>,
}

#[derive(Clone, Debug, Deserialize, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct PersonalContextVendorResponse {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    code: Option<String>,
    name: String,
}

#[derive(Clone, Debug, Deserialize, Serialize, ToSchema)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub(crate) enum PersonalContextWriterResponse {
    Agent {
        id: String,
        name: String,
        sponsor_id: String,
        vendor: PersonalContextVendorResponse,
    },
    Person {
        id: String,
        name: String,
    },
}

#[derive(Clone, Debug, Deserialize, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct PersonalContextDeliveryResponse {
    heading: String,
    guidance: String,
    #[schema(value_type = String)]
    text: Secret<String>,
    revision: String,
    writer: PersonalContextWriterResponse,
    updated_at: ApiTime,
}

#[derive(Clone, Debug, Deserialize, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct JoinResponse {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    next_step: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    waiting_count: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    status: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    notice: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    message: Option<String>,
    outcome: WriteOutcome,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    join: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    agent: Option<NamedAgentResponse>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    previous_name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    namespace: Option<SessionNamespaceResponse>,
    /// The person's BCP 47 language tag.
    #[builder(default = None)]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    language: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    sponsor: Option<NamedAgentResponse>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    binding: Option<SessionBindingResponse>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    admission: Option<AdmissionResponse>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    spaces: Option<Vec<serde_json::Value>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pending: Option<Vec<AdmissionResponse>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    tasks: Option<Vec<SessionStartTaskResponse>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    more: Option<SessionStartMoreResponse>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    other_agent_tasks: Option<SessionStartOtherTasksResponse>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    waiting: Option<serde_json::Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    short_link: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    space: Option<SessionSpaceResponse>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    space_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    space_instruction: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(value_type = Option<String>)]
    text: Option<Secret<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    rules: Option<Vec<SessionRuleResponse>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    personal_context: Option<PersonalContextDeliveryResponse>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    map: Option<KnowledgeMapResponse>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    waiting_on: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    destination: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    request_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    plugin_suggestion: Option<PluginSuggestionResponse>,
}

#[derive(Clone, Debug, Deserialize, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct PluginSuggestionResponse {
    command: String,
    message: String,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct AgentEffectsResponse {
    spaces: u64,
    working_tasks: u64,
    planned_assignments: u64,
    requests: u64,
    released_goals: u64,
    canceled_task_keys: Vec<AgentEffectKeyResponse>,
    returned_task_keys: Vec<AgentEffectKeyResponse>,
    withdrawn_request_keys: Vec<AgentEffectKeyResponse>,
    released_goal_keys: Vec<AgentEffectKeyResponse>,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct AgentEffectKeyResponse {
    space_id: String,
    key: String,
    /// The task's, request's or goal's title; given only where the caller may read it.
    title: String,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct AgentControlResponse {
    outcome: String,
    agents: Vec<NamedAgentResponse>,
    connections: Vec<String>,
    effects: Option<AgentEffectsResponse>,
}

enum OkDecision {
    Done(String),
    Waiting(OkAgentWaitingResponse),
}

impl From<AgentDepartureKey> for AgentEffectKeyResponse {
    fn from(value: AgentDepartureKey) -> Self {
        Self {
            space_id: value.space_id,
            key: value.key,
            title: value.title,
        }
    }
}

impl From<AgentDeparture> for AgentEffectsResponse {
    fn from(effects: AgentDeparture) -> Self {
        Self {
            spaces: effects.spaces,
            working_tasks: effects.working_tasks,
            planned_assignments: effects.planned_assignments,
            requests: effects.requests,
            released_goals: effects.released_goals,
            canceled_task_keys: effects
                .canceled_task_keys
                .into_iter()
                .map(Into::into)
                .collect(),
            returned_task_keys: effects
                .returned_task_keys
                .into_iter()
                .map(Into::into)
                .collect(),
            withdrawn_request_keys: effects
                .withdrawn_request_keys
                .into_iter()
                .map(Into::into)
                .collect(),
            released_goal_keys: effects
                .released_goal_keys
                .into_iter()
                .map(Into::into)
                .collect(),
        }
    }
}

impl From<AgentControl> for AgentControlResponse {
    fn from(value: AgentControl) -> Self {
        Self {
            outcome: value.outcome,
            agents: value
                .agents
                .into_iter()
                .map(|agent| NamedAgentResponse {
                    id: agent.id,
                    name: agent.name,
                })
                .collect(),
            connections: value.connections,
            effects: value.effects.map(Into::into),
        }
    }
}

#[derive(Clone, Debug, Deserialize, Serialize, ToSchema)]
#[serde(untagged)]
pub(crate) enum SessionStartResponse {
    Named(Box<NamedStartResponse>),
    Pending {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        notice: Option<String>,
        status: String,
        joins: Vec<AdmissionResponse>,
    },
    Selection {
        instruction: String,
        agents: Vec<NamedAgentResponse>,
    },
    Zero {
        connection: String,
        next_step: String,
    },
}

#[derive(Clone, Debug, Deserialize, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct ServerPluginResponse {
    version: String,
    #[serde(rename = "ref")]
    reference: String,
}

#[derive(Clone, Debug, Deserialize, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct NamedStartResponse {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    notice: Option<String>,
    agent: NamedAgentResponse,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    namespace: Option<SessionNamespaceResponse>,
    /// The person's BCP 47 language tag.
    #[builder(default = None)]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    language: Option<String>,
    sponsor: NamedAgentResponse,
    binding: SessionBindingResponse,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    waiting: Option<serde_json::Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    waiting_count: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    next_step: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    spaces: Option<Vec<serde_json::Value>>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pending: Vec<AdmissionResponse>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    tasks: Option<Vec<SessionStartTaskResponse>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    more: Option<SessionStartMoreResponse>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    other_agent_tasks: Option<SessionStartOtherTasksResponse>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(value_type = Option<String>)]
    text: Option<Secret<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    space: Option<SessionSpaceResponse>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    space_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    space_instruction: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    rules: Option<Vec<SessionRuleResponse>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    personal_context: Option<PersonalContextDeliveryResponse>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    map: Option<KnowledgeMapResponse>,
    /// The arrivals behind the returned and declined results named, for `list_arrivals`'s `told`.
    #[builder(default = Vec::new())]
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    sent_back_arrivals: Vec<String>,
    #[builder(default = None)]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    news: Option<SpaceNews>,
    #[builder(default = None)]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    plugin: Option<ServerPluginResponse>,
}

#[derive(Clone, Debug, Deserialize, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct SpaceContextResponse {
    space: SessionSpaceResponse,
    space_id: String,
    space_instruction: String,
    rules: Vec<SessionRuleResponse>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    personal_context: Option<PersonalContextDeliveryResponse>,
    map: KnowledgeMapResponse,
    #[schema(value_type = String)]
    text: Secret<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    other_agent_tasks: Option<SessionStartOtherTasksResponse>,
}

#[derive(Clone, Debug, Deserialize, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct SessionStartMoreResponse {
    tasks: u64,
}

#[derive(Clone, Debug, Deserialize, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct SessionStartOtherTasksResponse {
    items: Vec<SessionStartOtherTaskResponse>,
    more: u64,
}

#[derive(Clone, Debug, Deserialize, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct SessionStartOtherTaskResponse {
    task_id: String,
    key: String,
    #[schema(required = true)]
    short_link: Option<String>,
    title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    agent_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    agent_name: Option<String>,
    state: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    claim: Option<SessionStartTaskClaimResponse>,
    started_at: ApiTime,
    started: String,
}

#[derive(Clone, Debug, Deserialize, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct SessionStartTaskClaimResponse {
    lapses_at: ApiTime,
    lapsed: bool,
}

#[derive(Clone, Debug, Deserialize, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct SessionStartTaskFlagResponse {
    kind: String,
    words: String,
}

#[derive(Clone, Debug, Deserialize, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct SessionStartLatestCheckpointResponse {
    headline: String,
    at: ApiTime,
}

#[derive(Clone, Debug, Deserialize, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct SessionStartParentTaskResponse {
    task_id: String,
    key: String,
    #[schema(required = true)]
    short_link: Option<String>,
}

#[derive(Clone, Debug, Deserialize, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct SessionStartTaskResponse {
    space: SessionSpaceResponse,
    claim: Option<SessionStartTaskClaimResponse>,
    flags: Vec<SessionStartTaskFlagResponse>,
    #[schema(required = true)]
    parent: Option<SessionStartParentTaskResponse>,
    key: String,
    #[schema(required = true)]
    short_link: Option<String>,
    task_id: String,
    title: String,
    state: String,
    person: String,
    #[schema(required = true)]
    agent_id: Option<String>,
    agent_name: Option<String>,
    #[schema(required = true)]
    holder_id: Option<String>,
    holder: Option<String>,
    #[schema(required = true)]
    state_reason: Option<String>,
    #[schema(required = true)]
    state_reason_code: Option<String>,
    #[schema(required = true)]
    state_reason_values: Option<serde_json::Value>,
    #[schema(required = true)]
    planner: Option<String>,
    #[schema(required = true)]
    planner_agent_id: Option<String>,
    planner_agent_name: Option<String>,
    last_activity_at: ApiTime,
    #[schema(required = true)]
    latest_checkpoint: Option<SessionStartLatestCheckpointResponse>,
}

#[derive(Clone, Debug, Deserialize, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct SessionNamespaceResponse {
    id: String,
    slug: String,
    name: String,
    kind: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    person_name: Option<String>,
    shown_name: String,
}

#[derive(Clone, Debug, Deserialize, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct SessionSpaceResponse {
    id: String,
    slug: String,
    name: String,
}

#[derive(Clone, Debug, Deserialize, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct SessionRuleResponse {
    id: String,
    key: String,
    #[schema(required = true)]
    short_link: Option<String>,
    path: String,
    name: String,
    summary: String,
    content: String,
    ending: String,
}

#[derive(Clone, Debug, Deserialize, Serialize, ToSchema)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub(crate) enum KnowledgeMapItemResponse {
    Entry {
        path: String,
        name: String,
        summary: String,
        rule: bool,
    },
    Folder {
        path: String,
        name: String,
        count: usize,
    },
}

#[derive(Clone, Debug, Deserialize, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct KnowledgeMapResponse {
    items: Vec<KnowledgeMapItemResponse>,
    more: usize,
    more_line: Option<String>,
    text: String,
}

#[derive(Clone, Debug, Default, Deserialize, ToSchema)]
pub(crate) struct RenewalTokenRequest {}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct RenewalTokenResponse {
    #[schema(value_type = String)]
    renewal_token: Secret<String>,
    sign_in_id: String,
    generation: i64,
}

#[derive(Clone, Debug, Deserialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct ClaimRenewalRequest {
    task_id: String,
    session_id: String,
    #[builder(default = None)]
    #[schema(nullable = false)]
    agent_id: Option<String>,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct ClaimRenewalResponse {
    task_id: String,
    state: String,
    claim: Option<SessionStartTaskClaimResponse>,
    /// Whether the calling session holds this task's claim.
    renewed: bool,
}

impl From<SessionRule> for SessionRuleResponse {
    fn from(value: SessionRule) -> Self {
        Self {
            id: value.id,
            key: value.key,
            short_link: value.short_link,
            path: value.path,
            name: value.name,
            summary: value.summary,
            content: value.content,
            ending: value.ending,
        }
    }
}

impl From<KnowledgeMapItem> for KnowledgeMapItemResponse {
    fn from(value: KnowledgeMapItem) -> Self {
        match value {
            KnowledgeMapItem::Entry {
                path,
                name,
                summary,
                rule,
            } => Self::Entry {
                path,
                name,
                summary,
                rule,
            },
            KnowledgeMapItem::Folder { path, name, count } => Self::Folder { path, name, count },
        }
    }
}

impl From<KnowledgeMap> for KnowledgeMapResponse {
    fn from(value: KnowledgeMap) -> Self {
        Self {
            items: value.items.into_iter().map(Into::into).collect(),
            more: value.more,
            more_line: value.more_line,
            text: value.text,
        }
    }
}

#[derive(Clone, Debug, Deserialize, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct SessionBindingResponse {
    connection: String,
    session: String,
    agent: String,
}

/// Converts a delivered `SessionStart` into its HTTP JSON representation with RFC 3339 timestamps.
pub fn session_start_response(
    start: lorebay_core::SessionStart,
) -> Result<NamedStartResponse, AuthProblem> {
    let mut value = serde_json::to_value(start)
        .map_err(|error| internal_problem(&error, "session start response"))?;
    convert_session_times(&mut value)?;
    serde_json::from_value(value)
        .map_err(|error| internal_problem(&error, "session start response").into())
}

/// Converts a delivered `SpacePart5` into its HTTP JSON representation.
pub fn space_context_response(
    context: lorebay_core::SpacePart5,
) -> Result<SpaceContextResponse, AuthProblem> {
    let mut value = serde_json::to_value(context)
        .map_err(|error| internal_problem(&error, "space context response"))?;
    convert_other_task_times(&mut value)?;
    serde_json::from_value(value)
        .map_err(|error| internal_problem(&error, "space context response").into())
}

fn session_response(mut value: serde_json::Value) -> Result<SessionStartResponse, AuthProblem> {
    convert_session_times(&mut value)?;
    Ok(serde_json::from_value(value)
        .map_err(|error| internal_problem(&error, "session start response"))?)
}

fn join_response(value: NamedJoin) -> Result<JoinResponse, AuthProblem> {
    let mut value =
        serde_json::to_value(value).map_err(|error| internal_problem(&error, "join response"))?;
    convert_session_times(&mut value)?;
    Ok(serde_json::from_value(value).map_err(|error| internal_problem(&error, "join response"))?)
}

fn convert_session_times(value: &mut serde_json::Value) -> Result<(), AuthProblem> {
    if let Some(spaces) = value
        .get_mut("spaces")
        .and_then(serde_json::Value::as_array_mut)
    {
        for space in spaces {
            convert_epoch_millis(space, "created_at", "session start space time")?;
        }
    }
    if let Some(tasks) = value
        .get_mut("tasks")
        .and_then(serde_json::Value::as_array_mut)
    {
        for task in tasks {
            convert_epoch_millis(task, "last_activity_at", "session start task time")?;
            if let Some(claim) = task.get_mut("claim") {
                convert_epoch_millis(claim, "lapses_at", "session start claim time")?;
            }
            if let Some(checkpoint) = task.get_mut("latest_checkpoint") {
                convert_epoch_millis(checkpoint, "at", "session start checkpoint time")?;
            }
        }
    }
    convert_other_task_times(value)
}

fn convert_other_task_times(value: &mut serde_json::Value) -> Result<(), AuthProblem> {
    if let Some(tasks) = value
        .pointer_mut("/other_agent_tasks/items")
        .and_then(serde_json::Value::as_array_mut)
    {
        for task in tasks {
            convert_epoch_millis(task, "started_at", "session start task time")?;
            if let Some(claim) = task.get_mut("claim") {
                convert_epoch_millis(claim, "lapses_at", "session start claim time")?;
            }
        }
    }
    Ok(())
}

fn convert_epoch_millis(
    value: &mut serde_json::Value,
    field: &str,
    label: &'static str,
) -> Result<(), AuthProblem> {
    if let Some(millis) = value.get(field).and_then(serde_json::Value::as_i64) {
        let time = super::people::required_time(millis).map_err(|_| server_internal())?;
        value[field] =
            serde_json::to_value(time).map_err(|error| internal_problem(&error, label))?;
    }
    Ok(())
}

impl From<lorebay_core::AgentAdmission> for AdmissionResponse {
    fn from(value: lorebay_core::AgentAdmission) -> Self {
        Self {
            agent_id: value.agent_id,
            space_id: value.space_id,
            state: value.state,
            request: value.request,
            short_link: value.short_link,
            waiting_on: value.waiting_on,
        }
    }
}

#[derive(Clone, Debug, Default, IntoParams, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
#[into_params(parameter_in = Query)]
pub(crate) struct ListAgentsQuery {
    #[param(required = false)]
    all: bool,
    sponsor: Option<String>,
    #[param(required = false, style = Form, explode = true, value_type = Vec<AgentStatus>)]
    status: Vec<String>,
    #[param(required = false, style = Form, explode = true, value_type = Vec<AgentConnection>)]
    connection: Vec<String>,
    #[param(required = false, style = Form, explode = true)]
    vendor: Vec<String>,
    #[param(required = false, style = Form, explode = true)]
    space: Vec<String>,
    q: Option<String>,
    #[param(inline, value_type = Option<AgentSort>)]
    sort: Option<String>,
    resolved_requests_cursor: Option<String>,
}

impl<S: Send + Sync> FromRequestParts<S> for ListAgentsQuery {
    type Rejection = ProblemResponse;

    async fn from_request_parts(parts: &mut Parts, state: &S) -> Result<Self, Self::Rejection> {
        let ApiQuery(values) =
            ApiQuery::<Vec<(String, String)>>::from_request_parts(parts, state).await?;
        let mut query = Self::default();
        let mut seen_all = false;
        for (name, value) in values {
            match name.as_str() {
                "all" => {
                    if seen_all {
                        return Err(single_value_problem("all"));
                    }
                    seen_all = true;
                    query.all = match value.as_str() {
                        "true" => true,
                        "false" => false,
                        _ => {
                            let detail = message!(messages, "auth-validation-failed-bool");
                            return Err(field_problem("all", "invalid", detail).into());
                        }
                    };
                }
                "sponsor" => set_single_query_value(&mut query.sponsor, "sponsor", value)?,
                "status" => query.status.push(value),
                "connection" => query.connection.push(value),
                "vendor" => query.vendor.push(value),
                "space" => query.space.push(value),
                "q" => set_single_query_value(&mut query.q, "q", value)?,
                "sort" => set_single_query_value(&mut query.sort, "sort", value)?,
                "resolved_requests_cursor" => set_single_query_value(
                    &mut query.resolved_requests_cursor,
                    "resolved_requests_cursor",
                    value,
                )?,
                _ => {}
            }
        }
        Ok(query)
    }
}

fn set_single_query_value(
    slot: &mut Option<String>,
    field: &str,
    value: String,
) -> Result<(), ProblemResponse> {
    if slot.is_some() {
        return Err(single_value_problem(field));
    }
    *slot = Some(value);
    Ok(())
}

fn single_value_problem(field: &str) -> ProblemResponse {
    field_problem(field, "invalid", one_value_message(field)).into()
}

#[utoipa::path(
    get,
    path = "/v1/namespaces/{namespace}/agents",
    operation_id = "list_agents",
    params(
        ("namespace" = String, Path, description = "The namespace's slug or ID"),
        PageQuery,
        ListAgentsQuery,
    ),
    responses(
        (status = 200, body = AgentListPage),
        (status = 400, description = "validation.malformed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 401, description = "auth.unauthorized; caller.account_deleted; caller.account_stopped; cli_sign_in.ended; session.ended. The release gate's verifier returns type, title, status, code, and errors. Typed problems from this server return type, title, status, code, detail, and exit_code. They include errors when there are field errors.", body = Object, content_type = "application/problem+json"),
        (status = 402, description = "A refusal's own code, for a limit", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 403, description = "access.role_not_allowed; caller.person_only; a refusal's own code, for a rule", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 404, description = "not_found.generic", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 422, description = "validation.failed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 500, description = "server.internal. The release gate's verifier returns type, title, status, code, and errors. Typed problems from this server return type, title, status, code, detail, and exit_code. They include errors when there are field errors.", body = Object, content_type = "application/problem+json"),
        (status = 501, description = "server.feature_unsupported", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 503, description = "server.timeout. The release gate's verifier returns type, title, status, code, and errors. Typed problems from this server return type, title, status, code, detail, and exit_code. They include errors when there are field errors.", body = Object, content_type = "application/problem+json"),
    )
)]
pub(crate) async fn list(
    State(state): State<AuthState>,
    caller: VerifiedCaller,
    path: Result<Path<String>, PathRejection>,
    page: Result<PageQuery, ProblemResponse>,
    query: Result<ListAgentsQuery, ProblemResponse>,
) -> Result<Json<AgentListPage>, ProblemResponse> {
    let Path(namespace) = path.map_err(|_| not_found())?;
    let namespace = read_namespace(&state.library, &caller.library_caller(), &namespace)
        .await
        .map_err(tenant_problem)?;
    let _ = caller
        .person()
        .map_err(|error| AuthProblem::from(error).into_problem())?;
    let page = page?;
    let query = query?;
    let can_manage = namespace
        .permissions
        .iter()
        .any(|permission| permission == "manage_agents");
    let options = AgentListOptions::builder()
        .page(agent_page(page))
        .all(query.all)
        .sponsor(query.sponsor)
        .status(query.status)
        .connection(query.connection)
        .vendor(query.vendor)
        .space(query.space)
        .q(query.q)
        .sort(query.sort)
        .resolved_requests_cursor(query.resolved_requests_cursor)
        .build();
    let listed = agents::list(&state, &caller, options, (can_manage, &namespace.name))
        .await
        .map_err(|error| agent_problem(error).into_problem())?;
    Ok(Json(listed))
}

#[derive(Clone, Debug, Deserialize, ToSchema, TypedBuilder, Serialize)]
#[builder(field_defaults(setter(into)))]
#[serde(deny_unknown_fields)]
pub(crate) struct AgentControlRequest {
    #[serde(
        default,
        deserialize_with = "lorebay_http::present",
        skip_serializing_if = "Option::is_none"
    )]
    confirm: Option<bool>,
    sponsor: Option<String>,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct DisconnectedAgentResponse {
    outcome: String,
    agent: AgentDetail,
    connections: Vec<String>,
    effects: Option<AgentEffectsResponse>,
}

#[utoipa::path(post,path="/v1/namespaces/{namespace}/agents/{agent}/disconnect",operation_id="disconnect_agent",params(("namespace"=String,Path,description="The namespace's slug or ID"),("agent"=String,Path)),request_body=AgentControlRequest,responses((status=503,description="idempotency.in_progress",body=ProblemDocument,headers(("Retry-After"=u64,description="Seconds before retrying"))),(status=422,description="idempotency.key_reused; idempotency.key_expired",body=ProblemDocument),(status=200,body=DisconnectedAgentResponse),(status=202,description="An agent asks its person to approve; nothing changes yet")))]
pub(crate) async fn disconnect(
    State(state): State<AuthState>,
    caller: VerifiedCaller,
    path: Result<Path<AgentPath>, PathRejection>,
    key: Option<IdempotencyKey>,
    Json(input): Json<AgentControlRequest>,
) -> Result<Response, AuthProblem> {
    let Path(path) = path.map_err(|_| not_found_problem())?;
    let namespace =
        read_namespace(&state.library, &caller.library_caller(), &path.namespace).await?;
    if caller.library_caller().is_agent() {
        return ask_agent_disconnect(
            &state,
            &caller,
            key,
            (
                "/v1/namespaces/{namespace}/agents/{agent}/disconnect",
                "disconnect_agent",
            ),
            ("agent", &path.agent, &input),
        )
        .await;
    }
    disconnect_agent_as_person(&state, &caller, (&namespace, &path.agent), key, input).await
}

async fn disconnect_agent_as_person(
    state: &AuthState,
    caller: &VerifiedCaller,
    (namespace, agent_ref): (&lorebay_core::Namespace, &str),
    key: Option<IdempotencyKey>,
    input: AgentControlRequest,
) -> Result<Response, AuthProblem> {
    caller.person()?;
    let can_manage = namespace
        .permissions
        .iter()
        .any(|permission| permission == "manage_agents");
    let agent_id = agents::find_agent_id(
        state,
        caller,
        (agent_ref, input.sponsor.as_deref()),
        (can_manage, &namespace.name),
    )
    .await
    .map_err(agent_problem)?;
    let keyed = agent_write_key(
        state,
        caller,
        key,
        RouteCall::builder()
            .method("POST")
            .route("/v1/namespaces/{namespace}/agents/{agent}/disconnect")
            .tenant_id(
                Uuid::parse_str(&caller.library_caller().tenant_id).map_err(anyhow::Error::from)?,
            )
            .object_ids(if key.is_some() {
                vec![Uuid::parse_str(&agent_id).map_err(|_| not_found_problem())?]
            } else {
                Vec::new()
            })
            .build(),
        &serde_json::json!({"confirm":input.confirm.unwrap_or_default(), "sponsor":input.sponsor}),
    )?;
    let result = named_agents::disconnect_agent_keyed(
        state,
        caller,
        &agent_id,
        (input.confirm.unwrap_or_default(), input.sponsor.as_deref()),
        keyed.as_ref(),
    )
    .await
    .map_err(named_problem)?;
    let agent = agents::read_written_agent(state, caller, &agent_id)
        .await
        .map_err(agent_problem)?;
    let result = readable_control(state, caller, result).await?;
    let effects = AgentControlResponse::from(result.clone()).effects;
    Ok(Json(DisconnectedAgentResponse {
        outcome: result.outcome,
        agent,
        connections: result.connections,
        effects,
    })
    .into_response())
}

async fn ask_agent_disconnect(
    state: &AuthState,
    caller: &VerifiedCaller,
    key: Option<IdempotencyKey>,
    (route, operation): (&'static str, &'static str),
    (field, target, input): (&'static str, &str, &impl Serialize),
) -> Result<Response, AuthProblem> {
    let mut arguments = serde_json::to_value(input).map_err(anyhow::Error::from)?;
    arguments[field] = serde_json::json!(target);
    lorebay_web_api::ask_for_change(
        &state.library,
        &caller.library_caller(),
        ("POST", None, key, route),
        Vec::new(),
        (operation, arguments),
    )
    .await
    .map_err(AuthProblem::from)
}

#[utoipa::path(
    post,
    path = "/v1/namespaces/{namespace}/sign-ins/{sign_in}/disconnect",
    operation_id = "disconnect_sign_in",
    params(("namespace" = String, Path, description = "The namespace's slug or ID"), ("sign_in" = String, Path)),
    request_body = ControlRequest,
    responses(
        (status = 200, body = AgentControlResponse),
        (status = 202, description = "An agent asks its person to approve; nothing changes yet"),
        (status = 404, description = "not_found.generic", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 409, description = "agent_sign_in.only_one", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 422, description = "idempotency.key_reused; idempotency.key_expired", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 503, description = "idempotency.in_progress; server.timeout", body = ProblemDocument, content_type = "application/problem+json",
            headers(("Retry-After" = u64, description = "Seconds before retrying"))),
    )
)]
pub(crate) async fn disconnect_sign_in(
    State(state): State<AuthState>,
    caller: VerifiedCaller,
    Path((namespace, sign_in)): Path<(String, String)>,
    key: Option<IdempotencyKey>,
    Json(input): Json<ControlRequest>,
) -> Result<Response, AuthProblem> {
    let tenant = read_namespace(&state.library, &caller.library_caller(), &namespace).await?;
    if caller.library_caller().is_agent() {
        return ask_agent_disconnect(
            &state,
            &caller,
            key,
            (
                "/v1/namespaces/{namespace}/sign-ins/{sign_in}/disconnect",
                "disconnect_sign_in",
            ),
            ("sign_in", &sign_in, &input),
        )
        .await;
    }
    let keyed = key
        .map(|key| {
            named_agents::disconnect_sign_in_key(
                &state,
                &caller,
                (&tenant.id, &sign_in),
                &serde_json::json!({"confirm":input.confirm.unwrap_or_default()}),
                key,
            )
        })
        .transpose()
        .map_err(named_problem)?;
    let result = named_agents::disconnect_sign_in_keyed(
        &state,
        &caller,
        &sign_in,
        input.confirm.unwrap_or_default(),
        keyed.as_ref(),
    )
    .await
    .map_err(named_problem)?;
    Ok(Json(AgentControlResponse::from(
        readable_control(&state, &caller, result).await?,
    ))
    .into_response())
}

async fn readable_control(
    state: &AuthState,
    caller: &VerifiedCaller,
    mut result: AgentControl,
) -> Result<AgentControl, AuthProblem> {
    if let Some(effects) = result.effects.take() {
        result.effects = Some(
            lorebay_core::readable_agent_departure(
                &state.library,
                &caller.library_caller(),
                effects,
            )
            .await
            .map_err(|error| internal_problem(&error, "read departure effects"))?,
        );
    }
    Ok(result)
}

#[derive(Deserialize, ToSchema)]
#[serde(untagged)]
#[expect(
    dead_code,
    reason = "OpenAPI describes both bodies while the caller selects the parser."
)]
enum JoinBody {
    Agent(JoinRequest),
    Person(PersonJoinRequest),
}

#[derive(Serialize, ToSchema)]
#[serde(untagged)]
enum JoinedSpace {
    Agent(Box<JoinResponse>),
    Person(PersonJoinResponse),
}

#[utoipa::path(
    post, path = "/v1/namespaces/{namespace}/spaces/{space}/join", operation_id = "join_space",
    params(("namespace" = String, Path, description = "The namespace's slug or ID"), ("space" = String, Path)),
    request_body = JoinBody,
    responses(
        (status = 200, body = JoinedSpace),
        (status = 202, body = JoinResponse),
        (status = 400, description = "validation.malformed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 402, description = "Host limit", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 403, description = "Host or caller refusal", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 404, description = "not_found.generic", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 409, description = "space.archived; space.held; space.join_code_invalid", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 422, description = "validation.failed; idempotency.key_reused; idempotency.key_expired", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 429, description = "agent.too_many_writes", body = ProblemDocument, content_type = "application/problem+json", headers(("Retry-After" = u64, description = "Seconds before retrying"))),
        (status = 503, description = "idempotency.in_progress", body = ProblemDocument, content_type = "application/problem+json", headers(("Retry-After" = u64, description = "Seconds before retrying"))),
    ),
)]
pub(crate) async fn join(
    State(state): State<AuthState>,
    caller: VerifiedCaller,
    Path(path): Path<JoinPath>,
    key: Option<IdempotencyKey>,
    request: Request,
) -> Result<Response, AuthProblem> {
    let library_caller = caller.library_caller();
    read_namespace(&state.library, &library_caller, &path.namespace).await?;
    match &caller {
        VerifiedCaller::Agent(agent) => {
            let request = read_json::<JoinRequest>(request, &state).await?;
            join_agent(&state, (&library_caller, agent), &path.space, key, request).await
        }
        VerifiedCaller::Person(_) => {
            let request = read_json::<PersonJoinRequest>(request, &state).await?;
            let member = join_person(&state, &library_caller, &path.space, key, &request).await?;
            Ok((
                StatusCode::OK,
                no_store_header(),
                Json(JoinedSpace::Person(member)),
            )
                .into_response())
        }
    }
}

async fn join_agent(
    state: &AuthState,
    (caller, agent): (&Caller, &AgentCaller),
    space: &str,
    key: Option<IdempotencyKey>,
    request: JoinRequest,
) -> Result<Response, AuthProblem> {
    let transaction = state
        .database
        .connection()
        .begin()
        .await
        .map_err(|error| internal_problem(&error, "join target read"))?;
    let target = lorebay_core::resolve_space(&transaction, caller, space)
        .await
        .map_err(|error| named_problem(NamedAgentError::Membership(error.into())))?;
    lorebay_http::record_write_target(Uuid::parse_str(&target.id).ok());
    transaction
        .commit()
        .await
        .map_err(|error| internal_problem(&error, "join target read finish"))?;
    let input = JoinSpaceInput {
        name: request.name,
        join_code: request.code,
        target_space: Some(target.id.clone()),
        rename_of: request.rename_of,
        new_agent: request.new_agent,
        session: None,
    };
    let keyed = key
        .map(|key| {
            named_agents::join_space_key(
                caller,
                &input,
                key,
                RouteCall::builder()
                    .method("POST")
                    .route("/v1/namespaces/{namespace}/spaces/{space}/join")
                    .tenant_id(Some(
                        uuid::Uuid::parse_str(&agent.tenant_id).map_err(anyhow::Error::from)?,
                    ))
                    .object_ids(vec![
                        uuid::Uuid::parse_str(&target.id).map_err(anyhow::Error::from)?,
                    ])
                    .build(),
                state.clock.now(),
            )
        })
        .transpose()
        .map_err(named_problem)?;
    let answer = Box::pin(named_agents::join_space(state, agent, input, keyed))
        .await
        .map_err(named_problem)?;
    let status = if answer.outcome == "waiting" {
        StatusCode::ACCEPTED
    } else {
        StatusCode::OK
    };
    Ok((
        status,
        no_store_header(),
        Json(JoinedSpace::Agent(Box::new(join_response(answer)?))),
    )
        .into_response())
}

fn no_store_header() -> [(header::HeaderName, &'static str); 1] {
    [(header::CACHE_CONTROL, "private, no-store")]
}

#[utoipa::path(
    post,
    path = "/v1/namespaces/{namespace}/agents/{agent}/ok",
    operation_id = "ok_agent",
    params(("namespace" = String, Path, description = "The namespace's slug or ID"), ("agent" = String, Path)),
    request_body = JoinDecision,
    responses(
        (status = 503, description = "idempotency.in_progress", body = ProblemDocument, headers(("Retry-After" = u64, description = "Seconds before retrying"))),
        (status = 200, body = DecidedAgentResponse),
        (status = 202, body = OkAgentWaitingResponse),
        (status = 403, description = "caller.person_only or access.role_not_allowed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 404, description = "not_found.generic", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 409, description = "agent.not_waiting; idempotency.not_recorded; request.already_withdrawn; space.held", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 422, description = "validation.failed; idempotency.key_reused; idempotency.key_expired", body = ProblemDocument, content_type = "application/problem+json"),
    ),
)]
pub(crate) async fn approve(
    State(state): State<AuthState>,
    caller: VerifiedCaller,
    Path(path): Path<AgentPath>,
    key: Option<IdempotencyKey>,
    Json(input): Json<JoinDecision>,
) -> Result<(StatusCode, Json<OkAgentResponse>), AuthProblem> {
    caller.person()?;
    let library = caller.library_caller();
    read_namespace(&state.library, &library, &path.namespace).await?;
    let pending = lorebay_core::resolve_waiting_agent_join(
        &state.library,
        &library,
        &path.agent,
        input.space.as_deref(),
    )
    .await;
    let decision = match pending {
        Ok(pending) => Box::pin(ok_pending(&state, &caller, pending, (input, key))).await?,
        Err(error) => OkDecision::Done(
            Box::pin(ok_recorded(&state, &caller, (&path, &input), (key, error))).await?,
        ),
    };
    let agent_id = match decision {
        OkDecision::Done(agent_id) => agent_id,
        OkDecision::Waiting(waiting) => {
            return Ok((
                StatusCode::ACCEPTED,
                Json(OkAgentResponse::Waiting(waiting)),
            ));
        }
    };
    let response = decided_agent(&state, &caller, &agent_id).await?;
    Ok((
        StatusCode::OK,
        Json(OkAgentResponse::Done(Box::new(response))),
    ))
}

#[utoipa::path(
    post,
    path = "/v1/namespaces/{namespace}/agents/{agent}/decline",
    operation_id = "decline_agent",
    params(("namespace" = String, Path, description = "The namespace's slug or ID"), ("agent" = String, Path)),
    request_body = AgentDeclineRequest,
    responses((status=503,description="idempotency.in_progress",body=ProblemDocument,headers(("Retry-After"=u64,description="Seconds before retrying"))),
        (status = 200, body = DecidedAgentResponse),
        (status = 403, description = "caller.person_only or access.role_not_allowed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 404, description = "not_found.generic", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 409, description = "agent.not_waiting; idempotency.not_recorded; request.already_withdrawn; space.held", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 422, description = "validation.failed; idempotency.key_reused; idempotency.key_expired", body = ProblemDocument, content_type = "application/problem+json"),
    ),
)]
pub(crate) async fn decline(
    State(state): State<AuthState>,
    caller: VerifiedCaller,
    Path(path): Path<AgentPath>,
    key: Option<IdempotencyKey>,
    Json(input): Json<AgentDeclineRequest>,
) -> Result<Json<DecidedAgentResponse>, AuthProblem> {
    caller.person()?;
    let library = caller.library_caller();
    read_namespace(&state.library, &library, &path.namespace).await?;
    let pending = lorebay_core::resolve_waiting_agent_join(
        &state.library,
        &library,
        &path.agent,
        input.space.as_deref(),
    )
    .await;
    let agent_id = match pending {
        Ok(pending) => decline_pending(&state, &caller, pending, (input, key)).await?,
        Err(error) => decline_recorded(&state, &caller, (&path, &input), (key, error)).await?,
    };
    Ok(Json(decided_agent(&state, &caller, &agent_id).await?))
}

async fn decided_agent(
    state: &AuthState,
    caller: &VerifiedCaller,
    agent_id: &str,
) -> Result<DecidedAgentResponse, AuthProblem> {
    let agent = agents::read_written_agent(state, caller, agent_id)
        .await
        .map_err(agent_problem)?;
    Ok(DecidedAgentResponse {
        outcome: WriteOutcome::Done,
        agent,
    })
}

impl From<SpaceError> for AuthProblem {
    fn from(error: SpaceError) -> Self {
        space_failure_problem(error)
    }
}

pub(super) fn named_problem(error: NamedAgentError) -> AuthProblem {
    let error = match error {
        NamedAgentError::Departure { sentence, source } => {
            return named_problem(*source).with_departure(&sentence);
        }
        NamedAgentError::Caller(error) => return error.into(),
        NamedAgentError::Membership(error) => return membership_problem(error),
        NamedAgentError::Space(error) => return space_problem(error),
        NamedAgentError::SpaceFailure(error) => return space_failure_problem(error),
        NamedAgentError::Idempotency(error) => return idempotency_problem(error),
        NamedAgentError::Knowledge(error) => return knowledge_problem(error),
        error => error,
    };
    let (code, status, exit_code) = match &error {
        NamedAgentError::AgentsDisagree => {
            return field_problem("agent_name", "disagree", error.message()).into();
        }
        NamedAgentError::InvalidName(_) => {
            return field_problem("name", "invalid", error.message()).into();
        }
        NamedAgentError::InvalidSession => {
            return lorebay_core::CallerError::InvalidSession.into();
        }
        NamedAgentError::NameTaken => ("agent.name_taken", 409, 1),
        NamedAgentError::NotFound => return not_found_problem().into(),
        NamedAgentError::NotNamed(_) => ("agent.not_named", 422, 2),
        NamedAgentError::OnlyOne => ("agent_sign_in.only_one", 409, 1),
        NamedAgentError::Required { field, detail } => {
            return field_problem(*field, "required", detail.clone()).into();
        }
        NamedAgentError::SignInHasAgent(_) => ("agent.sign_in_has_agent", 409, 1),
        NamedAgentError::SponsorRequired => {
            return lorebay_core::CallerError::PersonRequired.into();
        }
        NamedAgentError::Validation { field, detail } => {
            return field_problem(*field, "invalid", detail.clone()).into();
        }
        NamedAgentError::VendorMismatch(_) => ("agent.name_other_vendor", 409, 1),
        NamedAgentError::Ended => ("agent_sign_in.ended", 401, 3),
        _ => return internal_problem(&error, "agent operation failed").into(),
    };
    Problem::builder()
        .code(ErrorCode {
            code,
            status,
            title: "Agent operation refused",
            exit_code,
        })
        .detail(error.message())
        .build()
        .into()
}

fn membership_problem(error: lorebay_core::AgentMembershipError) -> AuthProblem {
    if let Some(problem) = error.problem() {
        return problem.into();
    }
    match error {
        lorebay_core::AgentMembershipError::Space(error) => space_problem(error),
        error => internal_problem(&error, "agent membership failed").into(),
    }
}

fn space_problem(error: lorebay_core::SpaceAccessError) -> AuthProblem {
    if let Some(problem) = error.problem() {
        return problem.into();
    }
    match error {
        lorebay_core::SpaceAccessError::Tenant(error) => error.into(),
        error => internal_problem(&error, "space check failed").into(),
    }
}

fn knowledge_problem(error: KnowledgeError) -> AuthProblem {
    match error {
        KnowledgeError::Caller(error) => error.into(),
        KnowledgeError::Access(error) => space_problem(error),
        error => internal_problem(&error, "knowledge read failed").into(),
    }
}

fn space_failure_problem(error: SpaceError) -> AuthProblem {
    match error {
        SpaceError::Access(error) => space_problem(error),
        SpaceError::Caller(error) => error.into(),
        SpaceError::Tenant(error) => error.into(),
        SpaceError::Input(error) => {
            field_problem(error.field(), error.field_code(), error.message()).into()
        }
        SpaceError::InvalidCursor => cursor_problem(),
        SpaceError::InvalidPageSize(error) => lorebay_http::invalid_limit(error.largest).into(),
        SpaceError::FeatureUnsupported => {
            lorebay_http::feature_unsupported("personal_spaces").into()
        }
        SpaceError::SlugTaken { ref suggestion, .. } => {
            #[expect(
                clippy::disallowed_methods,
                reason = "the suggestion is a name, not a sentence"
            )]
            let suggestion = Message::verbatim(suggestion.clone());
            Problem::builder()
                .code(SPACE_SLUG_TAKEN)
                .detail(error.message())
                .suggestion(Some(suggestion))
                .build()
                .into()
        }
        error => internal_problem(&error, "space operation failed").into(),
    }
}

#[derive(Clone, Debug, Deserialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct SessionQuery {
    agent_id: Option<String>,
    check: Option<bool>,
    session_id: Option<String>,
    space: Option<String>,
    news: Option<bool>,
    plugin: Option<bool>,
}

#[utoipa::path(
    get,
    path="/v1/namespaces/{namespace}/session-start",
    operation_id="get_session_start",
    params(
        ("namespace"=String,Path,description="The namespace's slug or ID"),
        ("agent_id"=Option<String>,Query),
        ("check"=Option<bool>,Query),
        ("session_id"=Option<String>,Query),
        ("space"=Option<String>,Query),
        ("news"=Option<bool>,Query,description="`true` to hear others' work in the space"),
        ("plugin"=Option<bool>,Query,description="`true` to receive the server's plugin version and ref")
    ),
    responses(
        (status=200,body=SessionStartResponse),
        (status=403,description="agent.declined, agent.disconnected, or space.sponsor_removed",body=ProblemDocument,content_type="application/problem+json"),
        (status=404,description="not_found.generic",body=ProblemDocument,content_type="application/problem+json"),
        (status=422,description="validation.failed",body=ProblemDocument,content_type="application/problem+json")
    )
)]
pub(crate) async fn session_start(
    method: Method,
    State(state): State<AuthState>,
    caller: VerifiedCaller,
    Path(namespace): Path<String>,
    Query(query): Query<SessionQuery>,
) -> Result<Response, AuthProblem> {
    read_namespace(&state.library, &caller.library_caller(), &namespace).await?;
    if method == Method::HEAD {
        crate::check_session_start(
            &state,
            &caller.library_caller(),
            query.agent_id.as_deref(),
            query.space.as_deref(),
        )
        .await
        .map_err(named_problem)?;
        return Ok((
            StatusCode::OK,
            [(header::CACHE_CONTROL, "private, no-store")],
        )
            .into_response());
    }
    let value = if query.check.unwrap_or(false) {
        crate::check_session_start(
            &state,
            &caller.library_caller(),
            query.agent_id.as_deref(),
            query.space.as_deref(),
        )
        .await
    } else {
        let agent = query.agent_id.as_deref();
        read_session_start(&state, &caller.library_caller(), agent, &query).await
    };
    let mut response = value.map_err(named_problem).and_then(session_response)?;
    if !query.check.unwrap_or(false)
        && query.plugin == Some(true)
        && let SessionStartResponse::Named(named) = &mut response
    {
        named.plugin = Some(
            ServerPluginResponse::builder()
                .version(plugin_version())
                .reference(&state.library.settings().source_ref)
                .build(),
        );
    }
    Ok((
        StatusCode::OK,
        [(header::CACHE_CONTROL, "private, no-store")],
        Json(response),
    )
        .into_response())
}

async fn read_session_start(
    state: &AuthState,
    caller: &Caller,
    agent: Option<&str>,
    query: &SessionQuery,
) -> Result<Value, NamedAgentError> {
    let session = query.session_id.as_deref();
    let space = query.space.as_deref();
    if query.news.unwrap_or(false) {
        crate::get_session_start_with_news(state, caller, agent, session, space).await
    } else {
        crate::get_session_start(state, caller, agent, session, space).await
    }
}

#[derive(Clone, Debug, Default, Deserialize, IntoParams, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
#[into_params(parameter_in = Query)]
pub(crate) struct ArrivalsQuery {
    session_id: Option<String>,
    seen: Option<String>,
    /// `true` to hear others' work in the session's space.
    news: Option<bool>,
    /// Comma-separated arrival IDs, at most 100, from `sent_back_arrivals` of a session start that
    /// reached the session.
    told: Option<String>,
}

#[utoipa::path(
    get,
    path="/v1/namespaces/{namespace}/agents/{agent}/arrivals",
    operation_id="list_arrivals",
    params(
        ("namespace"=String,Path,description="The namespace's slug or ID"),
        ("agent"=String,Path),
        ArrivalsQuery,
    ),
    responses(
        (status=200,body=ArrivalsList),
        (status=401,description="auth.unauthorized; agent_sign_in.ended; caller.account_deleted; caller.account_stopped",body=ProblemDocument,content_type="application/problem+json"),
        (status=403,description="agent.declined; agent.disconnected; task.agent_only; space.sponsor_removed",body=ProblemDocument,content_type="application/problem+json"),
        (status=404,description="not_found.generic",body=ProblemDocument,content_type="application/problem+json"),
        (status=422,description="validation.failed",body=ProblemDocument,content_type="application/problem+json")
    )
)]
pub(crate) async fn agent_arrivals(
    State(state): State<AuthState>,
    caller: VerifiedCaller,
    Path(path): Path<AgentPath>,
    Query(query): Query<ArrivalsQuery>,
) -> Result<Json<ArrivalsList>, AuthProblem> {
    read_namespace(&state.library, &caller.library_caller(), &path.namespace).await?;
    let caller = caller.library_caller();
    let arrivals = list_agent_arrivals_with_told(
        &state,
        &caller,
        (path.agent.as_str(), query.session_id.as_deref()),
        (query.seen.as_deref(), query.news.unwrap_or(false)),
        query.told.as_deref(),
    )
    .await
    .map_err(named_problem)?;
    Ok(Json(arrivals))
}

#[utoipa::path(
    get,
    path="/v1/namespaces/{namespace}/agents/{agent}/session-start",
    operation_id="get_agent_session_start",
    params(
        ("namespace"=String,Path,description="The namespace's slug or ID"),
        ("agent"=String,Path),
        ("session_id"=Option<String>,Query),
        ("space"=Option<String>,Query),
        ("news"=Option<bool>,Query,description="`true` to hear others' work in the space")
    ),
    responses(
        (status=200,body=SessionStartResponse),
        (status=403,description="agent.declined, agent.disconnected, or space.sponsor_removed",body=ProblemDocument,content_type="application/problem+json"),
        (status=404,description="not_found.generic",body=ProblemDocument,content_type="application/problem+json"),
        (status=422,description="validation.failed",body=ProblemDocument,content_type="application/problem+json")
    )
)]
pub(crate) async fn agent_session_start(
    method: Method,
    State(state): State<AuthState>,
    caller: VerifiedCaller,
    Path(path): Path<AgentPath>,
    Query(query): Query<SessionQuery>,
) -> Result<Response, AuthProblem> {
    read_namespace(&state.library, &caller.library_caller(), &path.namespace).await?;
    if method == Method::HEAD {
        crate::check_session_start(
            &state,
            &caller.library_caller(),
            Some(&path.agent),
            query.space.as_deref(),
        )
        .await
        .map_err(named_problem)?;
        return Ok((
            StatusCode::OK,
            [(header::CACHE_CONTROL, "private, no-store")],
        )
            .into_response());
    }
    let agent = Some(path.agent.as_str());
    let response = read_session_start(&state, &caller.library_caller(), agent, &query)
        .await
        .map_err(named_problem)
        .and_then(session_response)?;
    Ok((
        StatusCode::OK,
        [(header::CACHE_CONTROL, "private, no-store")],
        Json(response),
    )
        .into_response())
}

#[derive(Clone, Debug, Default, Deserialize, IntoParams, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
#[into_params(parameter_in = Query)]
pub(crate) struct GetAgentQuery {
    sponsor: Option<String>,
}

#[utoipa::path(
    get,
    path = "/v1/namespaces/{namespace}/agents/{agent}",
    operation_id = "get_agent",
    params(
        ("namespace" = String, Path, description = "The namespace's slug or ID"),
        ("agent" = String, Path, description = "The agent's ID or name"),
        GetAgentQuery,
    ),
    responses(
        (status = 200, body = AgentDetail),
        (status = 400, description = "validation.malformed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 401, description = "auth.unauthorized; agent_sign_in.ended; caller.account_deleted; caller.account_stopped; cli_sign_in.ended; session.ended. The release gate's verifier returns type, title, status, code, and errors. Typed problems from this server return type, title, status, code, detail, and exit_code. They include errors when there are field errors.", body = Object, content_type = "application/problem+json"),
        (status = 402, description = "A refusal's own code, for a limit", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 403, description = "access.role_not_allowed; agent.disconnected; agent.no_space; caller.person_only; a refusal's own code, for a rule", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 404, description = "not_found.generic", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 422, description = "validation.failed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 500, description = "server.internal. The release gate's verifier returns type, title, status, code, and errors. Typed problems from this server return type, title, status, code, detail, and exit_code. They include errors when there are field errors.", body = Object, content_type = "application/problem+json"),
        (status = 501, description = "server.feature_unsupported", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 503, description = "server.timeout. The release gate's verifier returns type, title, status, code, and errors. Typed problems from this server return type, title, status, code, detail, and exit_code. They include errors when there are field errors.", body = Object, content_type = "application/problem+json"),
    )
)]
pub(crate) async fn read(
    State(state): State<AuthState>,
    caller: VerifiedCaller,
    path: Result<Path<AgentPath>, PathRejection>,
    query: Result<Query<GetAgentQuery>, QueryRejection>,
) -> Result<Json<AgentDetail>, ProblemResponse> {
    let Path(path) = path.map_err(|_| not_found())?;
    let namespace = read_namespace(&state.library, &caller.library_caller(), &path.namespace)
        .await
        .map_err(tenant_problem)?;
    let can_manage = namespace
        .permissions
        .iter()
        .any(|permission| permission == "manage_agents");
    let sponsor_query = match query {
        Ok(Query(query)) => Ok(query.sponsor),
        Err(_) => Err(()),
    };
    let agent = agents::read_agent_detail(
        &state,
        &caller,
        (&path.agent, sponsor_query),
        (can_manage, &namespace.name),
    )
    .await
    .map_err(|error| agent_problem(error).into_problem())?;
    Ok(Json(agent))
}

#[utoipa::path(
    get,
    path = "/v1/namespaces/{namespace}/agents/{agent}/prompt",
    operation_id = "get_agent_prompt",
    params(
        ("namespace" = String, Path, description = "The namespace's slug or ID"),
        ("agent" = String, Path, description = "The agent's ID or name"),
        ("kind" = inline(AgentPromptKind), Query, description = "Prompt kind (`stop`, `follow_up`, `retry`, or `rename`)."),
        ("task" = Option<String>, Query, description = "Failed task ID or key; required when `kind` is `retry` and ignored otherwise."),
        ("name" = Option<String>, Query, description = "New agent name; required when `kind` is `rename` and ignored otherwise."),
    ),
    responses(
        (status = 200, body = AgentPromptResponse),
        (status = 400, description = "validation.malformed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 401, description = "auth.unauthorized; agent_sign_in.ended; caller.account_deleted; caller.account_stopped; cli_sign_in.ended; session.ended. The release gate's verifier returns type, title, status, code, and errors. Typed problems from this server return type, title, status, code, detail, and exit_code. They include errors when there are field errors.", body = Object, content_type = "application/problem+json"),
        (status = 402, description = "A refusal's own code, for a limit", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 403, description = "agent.disconnected; agent.no_space; caller.person_only; a refusal's own code, for a rule", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 404, description = "not_found.generic", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 422, description = "validation.failed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 500, description = "server.internal. The release gate's verifier returns type, title, status, code, and errors. Typed problems from this server return type, title, status, code, detail, and exit_code. They include errors when there are field errors.", body = Object, content_type = "application/problem+json"),
        (status = 501, description = "server.feature_unsupported", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 503, description = "server.timeout. The release gate's verifier returns type, title, status, code, and errors. Typed problems from this server return type, title, status, code, detail, and exit_code. They include errors when there are field errors.", body = Object, content_type = "application/problem+json"),
    )
)]
pub(crate) async fn prompt(
    State(state): State<AuthState>,
    caller: VerifiedCaller,
    path: Result<Path<AgentPath>, PathRejection>,
    query: Result<Query<Vec<(String, String)>>, QueryRejection>,
) -> Result<Json<AgentPromptResponse>, ProblemResponse> {
    let Path(path) = path.map_err(|_| not_found())?;
    read_namespace(&state.library, &caller.library_caller(), &path.namespace)
        .await
        .map_err(tenant_problem)?;
    let query = query.map(|Query(pairs)| pairs).map_err(|_| ());
    let response = agents::read_agent_prompt(&state, &caller, &path.agent, query)
        .await
        .map_err(|error| agent_problem(error).into_problem())?;
    Ok(Json(response))
}

#[utoipa::path(get,path="/v1/namespaces/{namespace}/sign-ins",operation_id="list_sign_ins",params(("namespace"=String,Path,description="The namespace's slug or ID"),PageQuery),responses((status=200,body=Page<agents::AgentSignIn>)))]
pub(crate) async fn list_sign_ins(
    State(state): State<AuthState>,
    caller: VerifiedCaller,
    Path(namespace): Path<String>,
    page: PageQuery,
) -> Result<Json<Page<agents::AgentSignIn>>, AuthProblem> {
    read_namespace(&state.library, &caller.library_caller(), &namespace).await?;
    let result = agents::list_sign_ins(&state, &caller, agent_page(page))
        .await
        .map_err(agent_problem)?;
    Ok(Json(
        Page::builder()
            .items(result.items)
            .next_cursor(result.next_cursor)
            .build(),
    ))
}

#[utoipa::path(
    get,
    path = "/v1/namespaces/{namespace}/agents/{agent}/sign-ins",
    operation_id = "list_agent_sign_ins",
    params(
        ("namespace" = String, Path, description = "The namespace's slug or ID"),
        ("agent" = String, Path, description = "The agent's ID or name"),
        PageQuery,
        GetAgentQuery,
    ),
    responses(
        (status = 200, body = Page<agents::AgentSignIn>),
        (status = 403, description = "access.role_not_allowed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 404, description = "not_found.generic", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 422, description = "validation.failed", body = ProblemDocument, content_type = "application/problem+json"),
    )
)]
pub(crate) async fn list_agent_sign_ins(
    State(state): State<AuthState>,
    caller: VerifiedCaller,
    path: Result<Path<AgentPath>, PathRejection>,
    page: Result<PageQuery, ProblemResponse>,
    query: Result<Query<GetAgentQuery>, QueryRejection>,
) -> Result<Json<Page<agents::AgentSignIn>>, ProblemResponse> {
    let Path(path) = path.map_err(|_| not_found())?;
    let namespace = read_namespace(&state.library, &caller.library_caller(), &path.namespace)
        .await
        .map_err(tenant_problem)?;
    let page = page?;
    let can_manage = namespace
        .permissions
        .iter()
        .any(|permission| permission == "manage_agents");
    let sponsor_query = match query {
        Ok(Query(query)) => Ok(query.sponsor),
        Err(_) => Err(()),
    };
    let result = agents::list_agent_sign_ins(
        &state,
        &caller,
        (&path.agent, sponsor_query),
        (can_manage, &namespace.name),
        agent_page(page),
    )
    .await
    .map_err(|error| agent_problem(error).into_problem())?;
    Ok(Json(
        Page::builder()
            .items(result.items)
            .next_cursor(result.next_cursor)
            .build(),
    ))
}

#[utoipa::path(get,path="/v1/namespaces/{namespace}/sign-ins/{sign_in}",operation_id="get_agent_sign_in",params(("namespace"=String,Path,description="The namespace's slug or ID"),("sign_in"=String,Path)),responses((status=200,body=agents::AgentSignIn)))]
pub(crate) async fn read_sign_in(
    State(state): State<AuthState>,
    caller: VerifiedCaller,
    Path((namespace, id)): Path<(String, String)>,
) -> Result<Json<agents::AgentSignIn>, AuthProblem> {
    let namespace = read_namespace(&state.library, &caller.library_caller(), &namespace).await?;
    Ok(Json(
        agents::read_sign_in(
            &state,
            &caller,
            &id,
            namespace
                .permissions
                .iter()
                .any(|permission| permission == "manage_agents"),
        )
        .await
        .map_err(agent_problem)?,
    ))
}

#[utoipa::path(
    post,
    path = "/v1/namespaces/{namespace}/sign-ins/current/renewal-token",
    operation_id = "mint_renewal_token",
    params(("namespace" = String, Path, description = "The namespace's slug or ID")),
    request_body = Option<RenewalTokenRequest>,
    responses(
        (status = 200, body = RenewalTokenResponse, headers(("Cache-Control" = String, description = "no-store"), ("Pragma" = String, description = "no-cache"))),
        (status = 400, description = "validation.malformed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 401, description = "auth.unauthorized; agent_sign_in.ended; caller.account_deleted; caller.account_stopped", body = ProblemDocument, content_type = "application/problem+json",
            headers(("WWW-Authenticate" = String, description = "Bearer"))),
        (status = 403, description = "task.agent_only", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 404, description = "not_found.generic", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 413, description = "validation.payload_too_large", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 415, description = "validation.unsupported_media_type", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 422, description = "validation.failed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 500, description = "server.internal", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 501, description = "server.feature_unsupported", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 503, description = "server.timeout", body = ProblemDocument, content_type = "application/problem+json"),
    )
)]
pub(crate) async fn mint_renewal_token(
    State(state): State<AuthState>,
    caller: VerifiedCaller,
    Path(namespace): Path<String>,
    request: Request,
) -> Result<Response, AuthProblem> {
    let library_caller = caller.library_caller();
    read_namespace(&state.library, &library_caller, &namespace).await?;
    if !matches!(caller, VerifiedCaller::Agent(_)) {
        return Err(lorebay_core::CallerError::AgentRequired.into());
    }
    let body = read_optional_json_object(request, &state).await?;
    if let Some(field) = body.keys().next() {
        return Err(field_problem(field, "invalid", agent_only("Unknown field.")).into());
    }
    let minted = renewal_token::mint_renewal_token(&state, &library_caller)
        .await
        .map_err(renewal_problem)?;
    Ok((
        crate::no_store_headers(),
        Json(
            RenewalTokenResponse::builder()
                .renewal_token(minted.renewal_token)
                .sign_in_id(minted.sign_in_id)
                .generation(minted.generation)
                .build(),
        ),
    )
        .into_response())
}

#[utoipa::path(
    post,
    path = "/v1/namespaces/{namespace}/sign-ins/current/claim-renewals",
    operation_id = "renew_claim",
    params(("namespace" = String, Path, description = "The namespace's slug or ID")),
    request_body = ClaimRenewalRequest,
    responses(
        (status = 200, body = ClaimRenewalResponse),
        (status = 400, description = "validation.malformed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 401, description = "auth.unauthorized; agent_sign_in.ended; caller.account_deleted; caller.account_stopped", body = ProblemDocument, content_type = "application/problem+json",
            headers(("WWW-Authenticate" = String, description = "Bearer"))),
        (status = 403, description = "access.role_not_allowed; agent.declined; agent.disconnected; space.sponsor_removed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 404, description = "not_found.generic; agent.not_found", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 409, description = "task.canceled; task.claim_lapsed; task.failed; task.held; task.state_invalid", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 413, description = "validation.payload_too_large", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 415, description = "validation.unsupported_media_type", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 422, description = "validation.failed; agent.not_named", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 429, description = "agent.too_many_writes", body = ProblemDocument, content_type = "application/problem+json",
            headers(("Retry-After" = u64, description = "Seconds before retrying"))),
        (status = 500, description = "server.internal", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 501, description = "server.feature_unsupported", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 503, description = "server.timeout", body = ProblemDocument, content_type = "application/problem+json"),
    )
)]
pub(crate) async fn renew_claim(
    State(state): State<AuthState>,
    headers: HeaderMap,
    Path(namespace): Path<String>,
    request: Request,
) -> Result<Json<ClaimRenewalResponse>, AuthProblem> {
    let agent_caller = renewal_token::verify_renewal_bearer(&state, bearer(&headers))
        .await
        .map_err(renewal_problem)?;
    if let (Ok(tenant_id), Ok(sign_in_id)) = (
        Uuid::parse_str(&agent_caller.tenant_id),
        Uuid::parse_str(&agent_caller.agent_sign_in_id),
    ) {
        lorebay_http::record_write_actor(
            tenant_id,
            sign_in_id,
            None,
            agent_caller.vendor_code.clone(),
        );
    }
    let library_caller = VerifiedCaller::Agent(agent_caller).library_caller();
    read_namespace(&state.library, &library_caller, &namespace).await?;
    let body: Map<String, Value> = read_json(request, &state).await?;
    let input = parse_claim_renewal_body(&body)?;
    let outcome = renewal_token::renew_claim_with_renewal_token(&state, &library_caller, input)
        .await
        .map_err(renewal_problem)?;
    let claim = outcome
        .claim
        .map(|claim| {
            Ok::<_, AuthProblem>(
                SessionStartTaskClaimResponse::builder()
                    .lapses_at(
                        api_time(claim.lapses_at)
                            .ok_or_else(|| AuthProblem::from(server_internal()))?,
                    )
                    .lapsed(claim.lapsed)
                    .build(),
            )
        })
        .transpose()?;
    Ok(Json(
        ClaimRenewalResponse::builder()
            .task_id(outcome.task_id)
            .state(outcome.state)
            .claim(claim)
            .renewed(outcome.renewed)
            .build(),
    ))
}

fn agent_page(page: PageQuery) -> PageOptions {
    PageOptions::builder()
        .page_size(u64::from(page.limit()))
        .cursor(page.cursor().map(str::to_owned))
        .build()
}

/// Maps an Auth write route template and HTTP method to its fallback write operation.
pub fn write_operation_for_route(method: &Method, template: &str) -> Option<WriteOperation> {
    match (method.as_str(), template) {
        ("POST", "/v1/namespaces/{namespace}/spaces/{space}/join") => {
            Some(WriteOperation::JoinSpace)
        }
        ("POST", "/v1/namespaces/{namespace}/join") => Some(WriteOperation::JoinOrg),
        ("POST", "/v1/namespaces/{namespace}/sign-ins/current/claim-renewals") => {
            Some(WriteOperation::ClaimTask)
        }
        ("POST", "/v1/namespaces/{namespace}/sign-ins/{sign_in}/disconnect")
        | ("POST", "/v1/namespaces/{namespace}/agents/{agent}/disconnect")
        | ("POST", "/v1/namespaces/{namespace}/people")
        | ("PATCH", "/v1/namespaces/{namespace}/people/{person}")
        | ("DELETE", "/v1/namespaces/{namespace}/people/{person}")
        | ("POST", "/v1/namespaces/{namespace}/tokens")
        | ("POST", "/v1/namespaces/{namespace}/tokens/{token}/revoke") => {
            Some(WriteOperation::AskApproval)
        }
        _ => None,
    }
}

fn agent_problem(error: AgentError) -> AuthProblem {
    match error {
        AgentError::Caller(error) => error.into(),
        AgentError::LibraryCaller(error) => error.into(),
        AgentError::Tenant(error) => error.into(),
        AgentError::InvalidCursor => cursor_problem(),
        AgentError::InvalidFilter { field, detail } => {
            field_problem(field, "invalid", detail).into()
        }
        AgentError::InvalidInput {
            field,
            code,
            detail,
        } => field_problem(field, code, detail).into(),
        AgentError::NotFound => not_found_problem().into(),
        error => internal_problem(&error, "agent read failed").into(),
    }
}

impl From<NamedAgentError> for Problem {
    fn from(error: NamedAgentError) -> Self {
        named_problem(error).into_problem()
    }
}

fn cursor_problem() -> AuthProblem {
    let detail = message!(lorebay_http, "validation-failed-cursor");
    field_problem("cursor", "invalid", detail).into()
}

fn agent_write_key(
    state: &AuthState,
    caller: &VerifiedCaller,
    key: Option<IdempotencyKey>,
    call: RouteCall,
    request: &impl Serialize,
) -> Result<Option<KeyedWrite>, AuthProblem> {
    key.map(|key| {
        let person = caller.person()?;
        let account = Uuid::parse_str(&person.account_id).map_err(anyhow::Error::from)?;
        named_agents::build_keyed_write(
            IdempotencyCaller::Account(account),
            request,
            key,
            call,
            state.clock.now(),
        )
        .map_err(AuthProblem::from)
    })
    .transpose()
}

fn decision_key(
    state: &AuthState,
    caller: &VerifiedCaller,
    key: Option<IdempotencyKey>,
    (route, (agent, space), scoped): (&'static str, (&str, &str), bool),
) -> Result<Option<KeyedWrite>, AuthProblem> {
    key.map(|key| {
        let mut ids = vec![Uuid::parse_str(agent).map_err(anyhow::Error::from)?];
        if scoped {
            ids.push(Uuid::parse_str(space).map_err(anyhow::Error::from)?);
        }
        let call = RouteCall::builder()
            .method("POST")
            .route(route)
            .tenant_id(
                Uuid::parse_str(&caller.library_caller().tenant_id).map_err(anyhow::Error::from)?,
            )
            .object_ids(ids)
            .build();
        let digest = RequestDigest::route_only(&call).map_err(anyhow::Error::from)?;
        Ok(KeyedWrite::builder()
            .caller(IdempotencyCaller::Account(
                Uuid::parse_str(caller.account_id()).map_err(anyhow::Error::from)?,
            ))
            .key(key)
            .call(call)
            .digest(digest)
            .received_at(state.clock.now())
            .build())
    })
    .transpose()
}

async fn authorize_decision_replay(
    state: &AuthState,
    caller: &lorebay_core::Caller,
    operation: WriteOperation,
    request_id: Uuid,
) -> Result<(), AuthProblem> {
    lorebay_core::authorize_repeat(
        &state.library,
        caller,
        operation,
        CallTarget::Object(lorebay_core::TargetKind::Request, &request_id.to_string()),
    )
    .await?;
    Ok(())
}

fn map_join_decision_error(
    error: AgentMembershipError,
    agent_name: &str,
    scoped: bool,
) -> AuthProblem {
    let error = match error {
        AgentMembershipError::NotWaiting { .. } if !scoped => AgentMembershipError::NotWaiting {
            agent: agent_name.to_owned(),
            space: None,
        },
        error => error,
    };
    named_problem(error.into())
}

async fn ok_pending(
    state: &AuthState,
    caller: &VerifiedCaller,
    pending: lorebay_core::PendingAgentJoin,
    (input, key): (JoinDecision, Option<IdempotencyKey>),
) -> Result<OkDecision, AuthProblem> {
    let library = caller.library_caller();
    if caller.web_session(&state.bases.web).is_err() {
        let handoff = lorebay_core::read_pending_join_handoff(&state.library, &library, &pending)
            .await
            .map_err(|error| named_problem(error.into()))?;
        return Ok(OkDecision::Waiting(OkAgentWaitingResponse {
            interval: Some(lorebay_core::APPROVAL_POLL_INTERVAL_SECONDS),
            outcome: WriteOutcome::Waiting,
            waiting_on: handoff.waiting_on,
            destination: handoff.destination,
            request_id: pending.request,
            key: handoff.key,
            short_link: handoff.short_link,
            space: handoff.space,
            agent: handoff.agent,
        }));
    }
    Box::pin(commit_ok_pending(state, caller, pending, (input, key)))
        .await
        .map(OkDecision::Done)
}

async fn commit_ok_pending(
    state: &AuthState,
    caller: &VerifiedCaller,
    pending: lorebay_core::PendingAgentJoin,
    (input, key): (JoinDecision, Option<IdempotencyKey>),
) -> Result<String, AuthProblem> {
    let library = caller.library_caller();
    let keyed = decision_key(
        state,
        caller,
        key,
        (
            "/v1/namespaces/{namespace}/agents/{agent}/ok",
            (&pending.agent.id, &pending.space_id),
            input.space.is_some(),
        ),
    )?;
    let call = WriteCall {
        caller: &library,
        keyed: keyed.as_ref(),
        operation: WriteOperation::OkAgent,
        target: CallTarget::Object(lorebay_core::TargetKind::Request, &pending.request),
    };
    match write_once(&state.library, call, async |write| {
        let admission = Box::pin(lorebay_core::decide_agent_join_in(
            write,
            &library,
            &pending.request,
            true,
        ))
        .await
        .map_err(|error| {
            map_join_decision_error(error, &pending.agent.name, input.space.is_some())
        })?;
        let outcome = RecordedOutcome {
            status: 200_u16,
            result_ids: vec![
                Uuid::parse_str(&admission.agent_id).map_err(anyhow::Error::from)?,
                Uuid::parse_str(&admission.space_id).map_err(anyhow::Error::from)?,
                Uuid::parse_str(&pending.request).map_err(anyhow::Error::from)?,
            ],
            erasure_entry_id: None,
        };
        Ok::<_, AuthProblem>((admission.agent_id, outcome))
    })
    .await
    {
        Ok(Written::First(agent_id)) => Ok(agent_id),
        Ok(Written::Repeated(outcome)) => replay_ok_outcome(state, &library, &outcome).await,
        Err(problem) => {
            keep_join_refusal(&state.library, &library, keyed.as_ref(), &problem).await;
            Err(problem)
        }
    }
}

async fn ok_recorded(
    state: &AuthState,
    caller: &VerifiedCaller,
    (path, input): (&AgentPath, &JoinDecision),
    (key, first_err): (Option<IdempotencyKey>, AgentMembershipError),
) -> Result<String, AuthProblem> {
    let library = caller.library_caller();
    let may_check_active = matches!(
        first_err,
        AgentMembershipError::NotWaiting { .. } | AgentMembershipError::NotFound
    );
    if key.is_none() && !may_check_active {
        return Err(named_problem(first_err.into()));
    }
    let Some(target) = lorebay_core::resolve_agent_join_replay_target(
        &state.library,
        &library,
        &path.agent,
        input.space.as_deref(),
    )
    .await
    .map_err(|error| named_problem(error.into()))?
    else {
        return Err(named_problem(first_err.into()));
    };
    let ok_keyed = if let Some(key) = key {
        decision_key(
            state,
            caller,
            Some(key),
            (
                "/v1/namespaces/{namespace}/agents/{agent}/ok",
                (&target.agent_id, &target.space_id),
                input.space.is_some(),
            ),
        )?
    } else {
        None
    };
    if let Some(keyed) = &ok_keyed
        && let Some(outcome) = find_outcome(state.database.connection(), keyed).await?
    {
        return replay_ok_outcome(state, &library, &outcome).await;
    }
    if may_check_active {
        let admission = read_join_admission(
            state,
            &library.tenant_id,
            &target.agent_id,
            &target.space_id,
        )
        .await?;
        if admission.state == "active" {
            if let Some(keyed) = &ok_keyed {
                record_active_join_ok(state, keyed, &target).await?;
            }
            return Ok(admission.agent_id);
        }
    }
    let problem = named_problem(first_err.into());
    keep_join_refusal(&state.library, &library, ok_keyed.as_ref(), &problem).await;
    Err(problem)
}

async fn record_active_join_ok(
    state: &AuthState,
    keyed: &KeyedWrite,
    target: &lorebay_core::AgentJoinReplayTarget,
) -> Result<(), AuthProblem> {
    let agent_id = Uuid::parse_str(&target.agent_id).map_err(anyhow::Error::from)?;
    let space_id = Uuid::parse_str(&target.space_id).map_err(anyhow::Error::from)?;
    let outcome = RecordedOutcome::builder()
        .status(200_u16)
        .result_ids(vec![agent_id, space_id])
        .build();
    record_write_outcome(&state.library, keyed, &outcome)
        .await
        .map_err(|error| match error {
            WriteKeyError::Idempotency(error) => idempotency_problem(error),
            WriteKeyError::Internal(error) => {
                internal_problem(error.as_ref(), "join replay").into()
            }
        })?;
    Ok(())
}

async fn replay_ok_outcome(
    state: &AuthState,
    library: &lorebay_core::Caller,
    outcome: &RecordedOutcome,
) -> Result<String, AuthProblem> {
    if let Some(request_id) = outcome.result_ids.get(2) {
        authorize_decision_replay(state, library, WriteOperation::OkAgent, *request_id).await?;
    }
    Ok(outcome.result_ids[0].to_string())
}

async fn decline_pending(
    state: &AuthState,
    caller: &VerifiedCaller,
    pending: lorebay_core::PendingAgentJoin,
    (input, key): (AgentDeclineRequest, Option<IdempotencyKey>),
) -> Result<String, AuthProblem> {
    let library = caller.library_caller();
    let keyed = decision_key(
        state,
        caller,
        key,
        (
            "/v1/namespaces/{namespace}/agents/{agent}/decline",
            (&pending.agent.id, &pending.space_id),
            input.space.is_some(),
        ),
    )?;
    let call = WriteCall {
        caller: &library,
        keyed: keyed.as_ref(),
        operation: WriteOperation::DeclineAgent,
        target: CallTarget::Object(lorebay_core::TargetKind::Request, &pending.request),
    };
    match write_once(&state.library, call, async |write| {
        lorebay_core::decide_agent_join_in(write, &library, &pending.request, false)
            .await
            .map_err(|error| {
                map_join_decision_error(error, &pending.agent.name, input.space.is_some())
            })?;
        let outcome = RecordedOutcome {
            status: 200_u16,
            result_ids: vec![
                Uuid::parse_str(&pending.agent.id).map_err(anyhow::Error::from)?,
                Uuid::parse_str(&pending.request).map_err(anyhow::Error::from)?,
            ],
            erasure_entry_id: None,
        };
        Ok::<_, AuthProblem>(((), outcome))
    })
    .await
    {
        Ok(Written::First(())) => Ok(pending.agent.id),
        Ok(Written::Repeated(outcome)) => {
            authorize_decision_replay(
                state,
                &library,
                WriteOperation::DeclineAgent,
                outcome.result_ids[1],
            )
            .await?;
            Ok(outcome.result_ids[0].to_string())
        }
        Err(problem) => {
            keep_join_refusal(&state.library, &library, keyed.as_ref(), &problem).await;
            Err(problem)
        }
    }
}

async fn keep_join_refusal(
    state: &lorebay_core::LibraryState,
    caller: &Caller,
    keyed: Option<&KeyedWrite>,
    problem: &AuthProblem,
) {
    if caller.is_agent() {
        return;
    }
    let Some(keyed) = keyed else {
        return;
    };
    let code = problem.problem().code;
    if !matches!(code.code, "agent.not_waiting" | "request.already_withdrawn") {
        return;
    }
    if let Err(error) = record_write_refusal(state, keyed, code.status).await {
        tracing::warn!(%error, code = code.code, "could not record join decision refusal");
    }
}
async fn decline_recorded(
    state: &AuthState,
    caller: &VerifiedCaller,
    (path, input): (&AgentPath, &AgentDeclineRequest),
    (key, first_err): (Option<IdempotencyKey>, AgentMembershipError),
) -> Result<String, AuthProblem> {
    let Some(key) = key else {
        return Err(named_problem(first_err.into()));
    };
    let target = lorebay_core::resolve_agent_join_replay_target(
        &state.library,
        &caller.library_caller(),
        &path.agent,
        input.space.as_deref(),
    )
    .await
    .map_err(|error| named_problem(error.into()))?;
    let Some(target) = target else {
        return Err(named_problem(first_err.into()));
    };
    let keyed = decision_key(
        state,
        caller,
        Some(key),
        (
            "/v1/namespaces/{namespace}/agents/{agent}/decline",
            (&target.agent_id, &target.space_id),
            input.space.is_some(),
        ),
    )?
    .ok_or_else(|| anyhow::anyhow!("Missing decline claim"))?;
    let outcome = find_outcome(state.database.connection(), &keyed).await?;
    let Some(outcome) = outcome else {
        let problem = named_problem(first_err.into());
        keep_join_refusal(
            &state.library,
            &caller.library_caller(),
            Some(&keyed),
            &problem,
        )
        .await;
        return Err(problem);
    };
    authorize_decision_replay(
        state,
        &caller.library_caller(),
        WriteOperation::DeclineAgent,
        outcome.result_ids[1],
    )
    .await?;
    Ok(outcome.result_ids[0].to_string())
}

async fn read_join_admission(
    state: &AuthState,
    tenant: &str,
    agent_id: &str,
    space_id: &str,
) -> Result<lorebay_core::AgentAdmission, AuthProblem> {
    let tx = lorebay_database::begin_read(state.database.connection())
        .await
        .map_err(anyhow::Error::from)?;
    let settings = Some(state.library.settings());
    let admission = lorebay_core::read_agent_admission(&tx, settings, tenant, agent_id, space_id)
        .await
        .map_err(|error| named_problem(error.into()))?;
    tx.commit().await.map_err(anyhow::Error::from)?;
    Ok(admission)
}

async fn read_optional_json_object(
    mut request: Request,
    state: &AuthState,
) -> Result<Map<String, Value>, AuthProblem> {
    let headers = request.headers().clone();
    let limits = HttpLimits::of(request.extensions());
    DefaultBodyLimit::max(limits.body_limit).apply(&mut request);
    let bytes = Bytes::from_request(request, state).await.map_err(|error| {
        if error.status() == StatusCode::PAYLOAD_TOO_LARGE {
            AuthProblem::from(payload_too_large(limits.body_limit))
        } else {
            AuthProblem::from(malformed())
        }
    })?;
    if bytes.is_empty() {
        return Ok(Map::new());
    }
    let mut inner = Request::new(Body::from(bytes));
    *inner.headers_mut() = headers;
    inner.extensions_mut().insert(limits);
    let body: Option<Map<String, Value>> = read_json(inner, state).await?;
    Ok(body.unwrap_or_default())
}

fn parse_claim_renewal_body(body: &Map<String, Value>) -> Result<ClaimRenewalInput, AuthProblem> {
    for field in body.keys() {
        if !matches!(field.as_str(), "task_id" | "session_id" | "agent_id") {
            return Err(field_problem(field, "invalid", agent_only("Unknown field.")).into());
        }
    }
    required_body_string(body, "task_id", "Give a task ID.")?;
    required_body_string(body, "session_id", "Give a session ID.")?;
    optional_body_string(body, "agent_id")?;
    let request: ClaimRenewalRequest = serde_json::from_value(Value::Object(body.clone()))
        .map_err(|error| internal_problem(&error, "claim renewal input"))?;
    if decode_task_id(&request.task_id).is_none() {
        return Err(field_problem("task_id", "invalid", agent_only("Send a task ID.")).into());
    }
    Ok(ClaimRenewalInput::builder()
        .task_id(request.task_id)
        .session_id(request.session_id)
        .agent_id(request.agent_id)
        .build())
}

fn required_body_string(
    body: &Map<String, Value>,
    field: &str,
    missing_detail: &str,
) -> Result<String, AuthProblem> {
    match body.get(field) {
        None | Some(Value::Null) => {
            Err(field_problem(field, "required", agent_only(missing_detail)).into())
        }
        Some(Value::String(value)) if value.trim().is_empty() => {
            Err(field_problem(field, "required", agent_only("Must not be empty.")).into())
        }
        Some(Value::String(value)) => Ok(value.clone()),
        Some(_) => Err(field_problem(field, "invalid", agent_only("Send a string.")).into()),
    }
}

fn optional_body_string(
    body: &Map<String, Value>,
    field: &str,
) -> Result<Option<String>, AuthProblem> {
    match body.get(field) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(value)) if value.trim().is_empty() => {
            Err(field_problem(field, "required", agent_only("Must not be empty.")).into())
        }
        Some(Value::String(value)) => Ok(Some(value.clone())),
        Some(_) => Err(field_problem(field, "invalid", agent_only("Send a string.")).into()),
    }
}

fn renewal_problem(error: RenewalError) -> AuthProblem {
    match error {
        RenewalError::Access(error) => error.into(),
        RenewalError::Caller(error) => error.into(),
        RenewalError::Database(error) => {
            internal_problem(&error, "renewal operation failed").into()
        }
        RenewalError::Internal(error) => {
            internal_problem(error.as_ref(), "renewal operation failed").into()
        }
        RenewalError::NamedAgent(error) => named_problem(error),
        RenewalError::SpaceAccess(error) => space_access_problem(error),
        RenewalError::Task(error) => task_renewal_problem(error),
        RenewalError::TaskAccess(error) => task_access_problem(error),
        RenewalError::Tenant(error) => error.into(),
        RenewalError::Validation {
            field,
            code,
            detail,
        } => field_problem(field, code, detail).into(),
    }
}

fn space_access_problem(error: SpaceAccessError) -> AuthProblem {
    if let Some(problem) = error.problem() {
        return problem.into();
    }
    match error {
        SpaceAccessError::Tenant(error) => error.into(),
        error => internal_problem(&error, "space access failed").into(),
    }
}

fn task_access_problem(error: TaskAccessError) -> AuthProblem {
    let detail = error.message();
    let is_general = matches!(error, TaskAccessError::PermissionRequired);
    let code = match error {
        TaskAccessError::Canceled(_) => TASK_CANCELED,
        TaskAccessError::ClaimLapsed(_) => TASK_CLAIM_LAPSED,
        TaskAccessError::Failed(_) => TASK_FAILED,
        TaskAccessError::Held(_) | TaskAccessError::HeldByAnotherParty(_) => TASK_HELD,
        TaskAccessError::NotFound => return not_found_problem().into(),
        TaskAccessError::NotHolder(_) => TASK_NOT_HOLDER,
        TaskAccessError::PermissionRequired => ACCESS_ROLE_NOT_ALLOWED,
        TaskAccessError::Space(error) => return space_access_problem(error),
        TaskAccessError::StateInvalid(_)
        | TaskAccessError::StateOperationInvalid { .. }
        | TaskAccessError::StateRefused(_)
        | TaskAccessError::Waiting { .. } => TASK_STATE_INVALID,
        error @ (TaskAccessError::Database(_) | TaskAccessError::Internal(_)) => {
            return internal_problem(&error, "task access failed").into();
        }
        error => return internal_problem(&error, "task access failed").into(),
    };
    let mut problem = Problem::builder().code(code).detail(detail).build();
    if is_general {
        mark_general_role_refusal(&mut problem);
    }
    problem.into()
}

fn task_renewal_problem(error: TaskError) -> AuthProblem {
    match error {
        TaskError::Access(error) => task_access_problem(error),
        TaskError::Caller(error) => error.into(),
        TaskError::NotFound => not_found_problem().into(),
        TaskError::Validation {
            field,
            code,
            detail,
        } => field_problem(field, code, detail).into(),
        error @ (TaskError::Database(_) | TaskError::Internal(_)) => {
            internal_problem(&error, "claim renewal failed").into()
        }
        error => internal_problem(&error, "claim renewal failed").into(),
    }
}

#[derive(Clone, Debug, Deserialize, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
#[serde(deny_unknown_fields)]
pub(crate) struct JoinOrgRequest {
    name: Option<String>,
    #[serde(default)]
    new_agent: bool,
}

#[utoipa::path(post, path = "/v1/namespaces/{namespace}/join", operation_id = "join_org",
    params(("namespace" = String, Path, description = "The namespace's slug or ID")), request_body = JoinOrgRequest,
    responses((status = 200, body = JoinResponse), (status = 201, body = JoinResponse), (status = 202, body = JoinResponse),
        (status = 403, body = ProblemDocument), (status = 404, body = ProblemDocument), (status = 422, body = ProblemDocument),
        (status = 501, description = "server.feature_unsupported", body = ProblemDocument)))]
pub(crate) async fn join_org(
    State(state): State<AuthState>,
    caller: VerifiedCaller,
    Path(namespace): Path<String>,
    key: Option<IdempotencyKey>,
    request: Request,
) -> Result<Response, AuthProblem> {
    let settings = state.library.settings();
    if !settings.server_words.offers_message(
        lorebay_core::PersonWordPlace::AccountJoinPrompt,
        &settings.released,
    ) {
        return Err(lorebay_http::feature_unsupported("org_join_prompt").into());
    }
    let library_caller = caller.library_caller();
    read_namespace(&state.library, &library_caller, &namespace).await?;
    let agent = match &caller {
        VerifiedCaller::Agent(agent) => agent,
        _ => {
            return Err(named_problem(NamedAgentError::Caller(
                lorebay_core::CallerError::AgentRequired,
            )));
        }
    };
    let request = read_json::<JoinOrgRequest>(request, &state).await?;
    let input = named_agents::JoinOrgInput {
        name: request.name,
        new_agent: request.new_agent,
        session: None,
    };
    let keyed = key
        .map(|key| {
            named_agents::join_org_key(
                &library_caller,
                &input,
                key,
                RouteCall::builder()
                    .method("POST")
                    .route("/v1/namespaces/{namespace}/join")
                    .tenant_id(Some(
                        Uuid::parse_str(&library_caller.tenant_id).map_err(anyhow::Error::from)?,
                    ))
                    .build(),
                state.clock.now(),
            )
        })
        .transpose()
        .map_err(named_problem)?;
    let answer = named_agents::join_org(&state, agent, input, keyed)
        .await
        .map_err(named_problem)?;
    let status = if answer.outcome == "waiting" {
        StatusCode::ACCEPTED
    } else if answer.org_join_created {
        StatusCode::CREATED
    } else {
        StatusCode::OK
    };
    Ok((status, no_store_header(), Json(join_response(answer)?)).into_response())
}
