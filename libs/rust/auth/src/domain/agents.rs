use std::borrow::Borrow;
use std::cmp::Reverse;
use std::collections::{BTreeMap, HashMap};
use std::slice::from_ref;
use std::time::{Duration, SystemTime};

use chrono::DateTime;

use lorebay_core::{
    AgentDetailFacts, AgentFinishedTaskFacts, AgentListError, AgentListFacts,
    AgentListFactsRequest, AgentListItemFacts, AgentPromptError, AgentPromptInput, AgentTaskFacts,
    CallerError, JOIN_PROMPT_TOOLS, Page, PageOptions, PromptKind, Refusal, RefusalKind,
    ResolvedAgentRequest, ResolvedAgentRequestsFacts, ServerWordsInput, SpaceRole, TenantError,
    VENDORS, VendorSpec, WaitingProposal, agent_has_space, findable_space_names, fold_letters,
    folded_words, load_agent_list_facts, person_by_id, person_by_username, read_agent_after_write,
    read_agent_prompt_transaction, read_agent_transaction,
};
use lorebay_core::{Caller, tool_base_name};
use lorebay_database::{Database, cursor_timestamp};
use lorebay_http::ApiTime;
use lorebay_messages::{Catalogs, Message, Value as MessageValue, message};
use lorebay_types::{
    CursorBinding, KeysetPosition, Reference, SortKey, decode_keyset_cursor, encode_keyset_cursor,
    is_id_shaped, sha256_hex, unix_millis,
};
use sea_orm::{ActiveEnum, ConnectionTrait, DatabaseTransaction, DbErr, TransactionTrait};
use serde::Serialize;
use serde_json::{Map, Value};
use thiserror::Error;
use typed_builder::TypedBuilder;
use utoipa::ToSchema;
use uuid::Uuid;

use super::agent_names::check_new_agent_name;
use super::authorization::{AuthorizationError, validate_agent_name};
use super::caller::{PersonCallerError, VerifiedCaller};
use super::personal_context::is_personal_tool;
use super::plugin_offer::awaits_plugin;
use super::stored::{require_stored_id, stored_id, stored_time, wire_time};
use super::{oauth_tool_name, wire_client_id};
use crate::entity::{agent, agent_sign_in, agent_sign_in_agent, oauth_client};
use crate::messages;
use crate::problem::{one_value_message, sponsor_only_disconnect};
use crate::repository::agent::AgentRepository;
use crate::repository::agent_sign_in::{AgentSignInRepository, SignInKind};
use crate::repository::agent_sign_in_agent::AgentSignInAgentRepository;
use crate::{AgentSignInTimers, AuthState};

#[derive(Debug, Error)]
pub(crate) enum AgentError {
    #[error(transparent)]
    Caller(#[from] PersonCallerError),
    #[error(transparent)]
    Database(#[from] DbErr),
    #[error(transparent)]
    Internal(#[from] anyhow::Error),
    #[error("Invalid cursor")]
    InvalidCursor,
    #[error("{}", .detail.english())]
    InvalidFilter {
        field: &'static str,
        detail: Message,
    },
    #[error("{}", .detail.english())]
    InvalidInput {
        field: &'static str,
        code: &'static str,
        detail: Message,
    },
    #[error(transparent)]
    LibraryCaller(#[from] CallerError),
    #[error("Not found")]
    NotFound,
    #[error(transparent)]
    Tenant(#[from] TenantError),
}

impl From<AgentListError> for AgentError {
    fn from(error: AgentListError) -> Self {
        match error {
            AgentListError::Caller(error) => Self::LibraryCaller(error),
            AgentListError::Database(error) => Self::Database(error),
            AgentListError::Internal(error) => Self::Internal(error),
            AgentListError::InvalidFilter { field, detail } => {
                Self::InvalidFilter { field, detail }
            }
            AgentListError::Tenant(error) => Self::Tenant(error),
            error => Self::Internal(error.into()),
        }
    }
}

impl From<AgentPromptError> for AgentError {
    fn from(error: AgentPromptError) -> Self {
        match error {
            AgentPromptError::Caller(error) => Self::LibraryCaller(error),
            AgentPromptError::Database(error) => Self::Database(error),
            AgentPromptError::Internal(error) => Self::Internal(error),
            AgentPromptError::NotFound => Self::NotFound,
            AgentPromptError::Tenant(error) => Self::Tenant(error),
            AgentPromptError::Validation {
                field,
                code,
                detail,
            } => Self::InvalidInput {
                field,
                code,
                detail,
            },
            error => Self::Internal(error.into()),
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd, Serialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub(crate) enum AgentStatus {
    Blocked,
    Failed,
    Idle,
    Quiet,
    WaitingOn,
    WaitingOnYou,
    Working,
}

impl AgentStatus {
    const fn as_str(self) -> &'static str {
        match self {
            Self::Blocked => "blocked",
            Self::Failed => "failed",
            Self::Idle => "idle",
            Self::Quiet => "quiet",
            Self::WaitingOn => "waiting_on",
            Self::WaitingOnYou => "waiting_on_you",
            Self::Working => "working",
        }
    }
}

impl TryFrom<&str> for AgentStatus {
    type Error = ();

    fn try_from(value: &str) -> Result<Self, Self::Error> {
        match value {
            "blocked" => Ok(Self::Blocked),
            "failed" => Ok(Self::Failed),
            "idle" => Ok(Self::Idle),
            "quiet" => Ok(Self::Quiet),
            "waiting_on" => Ok(Self::WaitingOn),
            "waiting_on_you" => Ok(Self::WaitingOnYou),
            "working" => Ok(Self::Working),
            _ => Err(()),
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd, Serialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub(crate) enum AgentConnection {
    Connected,
    Disconnected,
    NeedsSignIn,
    ReadsOnly,
    Unused,
    WaitingForOk,
}

impl AgentConnection {
    const fn as_str(self) -> &'static str {
        match self {
            Self::Connected => "connected",
            Self::Disconnected => "disconnected",
            Self::NeedsSignIn => "needs_sign_in",
            Self::ReadsOnly => "reads_only",
            Self::Unused => "unused",
            Self::WaitingForOk => "waiting_for_ok",
        }
    }
}

impl TryFrom<&str> for AgentConnection {
    type Error = ();

    fn try_from(value: &str) -> Result<Self, Self::Error> {
        match value {
            "connected" => Ok(Self::Connected),
            "disconnected" => Ok(Self::Disconnected),
            "needs_sign_in" => Ok(Self::NeedsSignIn),
            "reads_only" => Ok(Self::ReadsOnly),
            "unused" => Ok(Self::Unused),
            "waiting_for_ok" => Ok(Self::WaitingForOk),
            _ => Err(()),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub(crate) enum AgentSort {
    #[default]
    Attention,
    Name,
}

impl AgentSort {
    const fn as_str(self) -> &'static str {
        match self {
            Self::Attention => "attention",
            Self::Name => "name",
        }
    }
}

impl TryFrom<&str> for AgentSort {
    type Error = ();

    fn try_from(value: &str) -> Result<Self, Self::Error> {
        match value {
            "attention" => Ok(Self::Attention),
            "name" => Ok(Self::Name),
            _ => Err(()),
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, ToSchema)]
#[serde(rename_all = "lowercase")]
pub(crate) enum AgentSpaceRole {
    Contributor,
    Viewer,
}

impl From<SpaceRole> for AgentSpaceRole {
    fn from(role: SpaceRole) -> Self {
        match role.for_agent() {
            SpaceRole::Viewer => Self::Viewer,
            _ => Self::Contributor,
        }
    }
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct AgentSpace {
    pub id: String,
    pub slug: String,
    pub name: String,
    pub role: AgentSpaceRole,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct AgentTaskSpace {
    pub id: String,
    pub slug: String,
    pub name: String,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct AgentTaskRef {
    pub task_id: String,
    pub key: String,
    pub title: String,
    #[schema(required = true)]
    pub short_link: Option<String>,
    pub space: AgentTaskSpace,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct AgentFinishedTask {
    #[serde(flatten)]
    pub task: AgentTaskRef,
    pub ended_at: ApiTime,
}

#[derive(Clone, Debug, Default, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct AgentStatusCounts {
    pub waiting_on_you: u64,
    pub failed: u64,
    pub quiet: u64,
    pub waiting_on: u64,
    pub blocked: u64,
    pub working: u64,
    pub idle: u64,
}

#[derive(Clone, Debug, Default, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct AgentCounts {
    pub status: AgentStatusCounts,
    pub vendor: BTreeMap<String, u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    pub sponsor: Option<BTreeMap<String, u64>>,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct ResolvedAgentRequestsPage {
    pub items: Vec<ResolvedAgentRequest>,
    #[schema(required = true)]
    pub next_cursor: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    pub private_spaces: Option<u64>,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct AgentListPage {
    pub items: Vec<ListedAgent>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    pub counts: Option<AgentCounts>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    pub total: Option<u64>,
    #[schema(required = true)]
    pub next_cursor: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    pub resolved_requests: Option<ResolvedAgentRequestsPage>,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct AgentListOptions {
    pub page: PageOptions,
    pub all: bool,
    pub sponsor: Option<String>,
    pub status: Vec<String>,
    pub connection: Vec<String>,
    pub vendor: Vec<String>,
    pub space: Vec<String>,
    pub q: Option<String>,
    pub sort: Option<String>,
    pub resolved_requests_cursor: Option<String>,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct ListedAgent {
    pub id: String,
    pub name: String,
    pub state: String,
    pub status: AgentStatus,
    /// The failed task with `failed`, or the blocking task with `blocked` where the reader can read it.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    pub status_task: Option<AgentTaskRef>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    pub last_write_at: Option<ApiTime>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    pub waiting_on: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    pub waiting_on_name: Option<String>,
    pub connection: AgentConnection,
    #[schema(required = true)]
    pub disconnected: Option<Ending>,
    pub sponsor: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    pub sponsor_name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    pub last_used_at: Option<ApiTime>,
    pub vendor: AgentVendor,
    pub spaces: Vec<AgentSpace>,
    pub private_spaces: u64,
    /// The readable task behind this status, including the request's task on Waiting on you
    /// rows and the ended task on Failed rows.
    #[schema(required = true)]
    pub current_task: Option<AgentTaskRef>,
    /// Recent `done` tasks in spaces the reader belongs to, newest first (three by default).
    pub finished_tasks: Vec<AgentFinishedTask>,
    #[schema(required = true)]
    pub last_task_at: Option<ApiTime>,
    pub joined_at: ApiTime,
    pub awaiting_first_space: bool,
    /// The refusal's English words.
    #[schema(required = true)]
    pub refusal: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    pub refusal_code: Option<String>,
    /// The values that word `refusal_code` again.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(value_type = Object, nullable = false)]
    pub refusal_values: Option<Map<String, Value>>,
    pub sign_ins: Vec<AgentSignIn>,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct AgentVendor {
    pub code: Option<String>,
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    pub strength: Option<String>,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct AgentWaitingRequest {
    pub id: String,
    pub key: String,
    pub kind: String,
    #[schema(required = true)]
    pub short_link: Option<String>,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct AgentDetail {
    #[serde(flatten)]
    pub agent: ListedAgent,
    pub waiting: Vec<AgentWaitingRequest>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub(crate) enum AgentPromptKind {
    FollowUp,
    Rename,
    Retry,
    Stop,
}

impl AgentPromptKind {
    fn parse(raw: &str) -> Option<Self> {
        match raw {
            "follow_up" => Some(Self::FollowUp),
            "rename" => Some(Self::Rename),
            "retry" => Some(Self::Retry),
            "stop" => Some(Self::Stop),
            _ => None,
        }
    }

    const fn into_core(self) -> PromptKind {
        match self {
            Self::FollowUp => PromptKind::FollowUp,
            Self::Rename => PromptKind::Rename,
            Self::Retry => PromptKind::Retry,
            Self::Stop => PromptKind::Stop,
        }
    }
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct AgentPromptResponse {
    pub kind: AgentPromptKind,
    pub prompt: String,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct CarriedAgent {
    pub id: String,
    pub name: String,
    pub ended_at: Option<ApiTime>,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct AgentSignIn {
    pub id: String,
    pub sponsor: String,
    pub client_id: String,
    pub tool: Tool,
    pub vendor: Vendor,
    /// `tool`, or `unattended_run` for a run's sign-in.
    pub kind: String,
    /// The space an unattended run's sessions start in, when the reader can find it.
    pub space: Option<AgentTaskSpace>,
    pub posts: bool,
    pub posts_set_by: Option<String>,
    /// Whether this sign-in receives Personal context; present only when its sponsor reads it.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    pub receives_personal_context: Option<bool>,
    pub agents: Vec<CarriedAgent>,
    pub created_at: ApiTime,
    pub first_used_at: Option<ApiTime>,
    pub last_used_at: Option<ApiTime>,
    pub state: String,
    pub ending: Option<Ending>,
    /// When an `unused` sign-in disconnects unless it is used first; absent in other states.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    pub disconnects_at: Option<ApiTime>,
    /// The request a person copies into the tool; present only to the sponsor, while Lorebay
    /// suggests the plugin there and hasn't heard from it.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    pub plugin_request: Option<String>,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct Tool {
    pub name: String,
    /// The supplied name when the display name is replaced.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    pub reported_name: Option<String>,
    pub software_id: Option<String>,
    pub version: Option<String>,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct Vendor {
    pub code: Option<String>,
    pub name: String,
    pub strength: String,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct Ending {
    pub at: ApiTime,
    pub reason: String,
    pub actor: Option<String>,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct AgentFacts {
    reader: Uuid,
    agents: Vec<agent::Model>,
    connections: Vec<(agent_sign_in::Model, Option<oauth_client::Model>)>,
    links: Vec<agent_sign_in_agent::Model>,
    spaces: HashMap<Uuid, AgentTaskSpace>,
}

#[derive(Clone, Copy, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct ProjectionTime<'a> {
    catalogs: &'a Catalogs,
    now: i64,
    unused: i64,
    timers: &'a AgentSignInTimers,
    source_ref: &'a str,
}

async fn facts_for_connections(
    transaction: &DatabaseTransaction,
    (tenant, reader, sees_open, token_space): (Uuid, Uuid, bool, Option<Uuid>),
    connections: Vec<(agent_sign_in::Model, Option<oauth_client::Model>)>,
) -> Result<AgentFacts, DbErr> {
    let connection_ids = connections
        .iter()
        .map(|(row, _)| row.id)
        .collect::<Vec<_>>();
    let links = AgentSignInAgentRepository::builder()
        .connection(transaction)
        .build()
        .for_connections(tenant, &connection_ids)
        .await?;
    let mut agent_ids = links.iter().map(|link| link.agent_id).collect::<Vec<_>>();
    agent_ids.sort_unstable();
    agent_ids.dedup();
    let agents = AgentRepository::builder()
        .connection(transaction)
        .build()
        .by_ids_by_name(tenant, &agent_ids)
        .await?;
    let spaces = run_spaces(
        transaction,
        (tenant, reader, sees_open, token_space),
        &connections,
    )
    .await?;
    Ok(AgentFacts {
        reader,
        agents,
        connections,
        links,
        spaces,
    })
}

async fn run_spaces(
    transaction: &DatabaseTransaction,
    (tenant, reader, sees_open, token_space): (Uuid, Uuid, bool, Option<Uuid>),
    connections: &[(agent_sign_in::Model, Option<oauth_client::Model>)],
) -> Result<HashMap<Uuid, AgentTaskSpace>, DbErr> {
    let ids = connections
        .iter()
        .filter_map(|(row, _)| row.space_id)
        .collect::<Vec<_>>();
    let found = findable_space_names(
        transaction,
        (&tenant.to_string(), reader),
        &ids,
        sees_open,
        token_space,
    )
    .await?;
    Ok(found
        .into_iter()
        .map(|(id, (slug, name))| {
            let space = AgentTaskSpace {
                id: id.to_string(),
                slug,
                name,
            };
            (id, space)
        })
        .collect())
}

async fn facts_for_agents(
    transaction: &DatabaseTransaction,
    (tenant, reader, sees_open, token_space): (Uuid, Uuid, bool, Option<Uuid>),
    agents: &[agent::Model],
    cutoff: i64,
) -> Result<AgentFacts, DbErr> {
    let agent_ids = agents.iter().map(|agent| agent.id).collect::<Vec<_>>();
    let links = AgentSignInAgentRepository::builder()
        .connection(transaction)
        .build()
        .for_agents(tenant, &agent_ids)
        .await?;
    let mut connection_ids = links
        .iter()
        .map(|link| link.agent_sign_in_id)
        .collect::<Vec<_>>();
    connection_ids.sort_unstable();
    connection_ids.dedup();
    let mut connections = AgentSignInRepository::builder()
        .connection(transaction)
        .build()
        .by_ids_with_client(tenant, &connection_ids)
        .await?;
    connections.retain(|(row, _)| row.ended_at.is_none_or(|at| wire_time(at) >= cutoff));
    facts_for_connections(
        transaction,
        (tenant, reader, sees_open, token_space),
        connections,
    )
    .await
}

pub(super) fn retention_cutoff(state: &AuthState) -> Result<i64, DbErr> {
    state
        .agent_timers
        .retention_cutoff(state.clock.as_ref())
        .map_err(|error| DbErr::Custom(error.to_string()))
}

fn projection_time(state: &AuthState) -> Result<ProjectionTime<'_>, DbErr> {
    Ok(ProjectionTime {
        catalogs: &state.library.settings().catalogs,
        now: unix_millis(state.clock.now()).map_err(|error| DbErr::Custom(error.to_string()))?,
        unused: i64::try_from(state.agent_timers.unused.as_millis())
            .map_err(|error| DbErr::Custom(error.to_string()))?,
        timers: &state.agent_timers,
        source_ref: &state.library.settings().source_ref,
    })
}

/// Reads agent IDs and names in one tenant without touching short-lived sign-in rows.
pub async fn audit_agent_names(
    connection: &impl ConnectionTrait,
    tenant_id: Uuid,
    agent_ids: &[Uuid],
) -> Result<HashMap<Uuid, String>, DbErr> {
    Ok(AgentRepository::builder()
        .connection(connection)
        .build()
        .by_ids(tenant_id, agent_ids)
        .await?
        .into_iter()
        .map(|agent| (agent.id, agent.name))
        .collect())
}

/// Whether the agent has a live sign-in and all its live sign-ins are for private chats.
pub async fn agent_hears_next_chat(
    database: &Database,
    caller: &Caller,
    agent: &str,
    now: SystemTime,
) -> anyhow::Result<bool> {
    let Some(account) = caller.account_id.as_deref() else {
        return Ok(false);
    };
    let ids = (
        require_stored_id(&caller.tenant_id)?,
        require_stored_id(account)?,
        require_stored_id(caller.person_id())?,
        require_stored_id(agent)?,
    );
    let sign_ins = AgentSignInRepository::builder()
        .connection(database.connection())
        .build()
        .live_for_agent(ids, unix_millis(now)?)
        .await?;
    Ok(!sign_ins.is_empty() && sign_ins.iter().all(is_personal_tool))
}

pub(crate) async fn agent_has_live_sign_in(
    tx: &DatabaseTransaction,
    tenant: Uuid,
    agent: Uuid,
    now: SystemTime,
) -> anyhow::Result<bool> {
    let rows = AgentRepository::builder()
        .connection(tx)
        .build()
        .by_ids(tenant, from_ref(&agent))
        .await?;
    let Some(row) = rows.first().filter(|row| row.disconnected_at.is_none()) else {
        return Ok(false);
    };
    let sign_ins = AgentSignInRepository::builder()
        .connection(tx)
        .build()
        .live_for_agent(
            (tenant, row.account_id, row.sponsor_person_id, agent),
            unix_millis(now)?,
        )
        .await?;
    Ok(sign_ins.iter().any(|row| row.refresh_token_hash.is_some()))
}

/// Reads live tool identities without updating activity or storing a tool preference.
pub async fn live_agent_tools(
    database: &lorebay_database::Database,
    tenant: &str,
    person: &str,
    now: SystemTime,
    unused: Duration,
) -> anyhow::Result<Vec<String>> {
    let ids = (require_stored_id(tenant)?, require_stored_id(person)?);
    let rows = live_sign_ins(database, ids, now, unused).await?;
    let mut tools = Vec::new();
    for code in rows.iter().filter_map(sign_in_tool) {
        if !tools.iter().any(|tool| tool == code) {
            tools.push(code.to_owned());
        }
    }
    Ok(tools)
}

/// The person's live tool sign-ins in the tenant, most recently used first; a run connects no tool.
pub(super) async fn live_sign_ins(
    database: &lorebay_database::Database,
    (tenant, person): (Uuid, Uuid),
    now: SystemTime,
    unused: Duration,
) -> anyhow::Result<Vec<agent_sign_in::Model>> {
    let now_ms = unix_millis(now)?;
    let unused_ms = i64::try_from(unused.as_millis())?;
    let mut rows = AgentSignInRepository::builder()
        .connection(database.connection())
        .build()
        .live_for_person(tenant, person, now_ms)
        .await?;
    rows.retain(|row| {
        let last_used = wire_time(row.last_used_at.unwrap_or(row.created_at));
        !is_unattended_run(row) && now_ms.saturating_sub(last_used) < unused_ms
    });
    rows.sort_by_key(|row| Reverse((row.last_used_at.unwrap_or(row.created_at), row.id)));
    Ok(rows)
}

/// The tool a sign-in connected, as `get_join_prompt` names it; an unattended run connects none.
pub(crate) fn sign_in_tool(row: &agent_sign_in::Model) -> Option<&'static str> {
    (!is_unattended_run(row)).then(|| coding_tool(row.tool_code.as_deref(), &row.tool_name))
}

/// The join-prompt tool behind a connection: by its declared code, else by the name it gives.
pub(super) fn coding_tool(code: Option<&str>, name: &str) -> &'static str {
    let declared = code.and_then(|code| JOIN_PROMPT_TOOLS.iter().find(|tool| **tool == code));
    if let Some(&tool) = declared {
        return tool;
    }
    match tool_base_name(name).to_ascii_lowercase().as_str() {
        "claude code" => "claude-code",
        "claude" => "claude-app",
        "codex" => "codex",
        "cursor" => "cursor",
        "copilot cli" => "copilot-cli",
        "gemini cli" => "gemini-cli",
        "antigravity" | "google antigravity" => "antigravity",
        _ => "other",
    }
}

pub(super) fn tool_vendor(code: Option<&str>, name: &str) -> Option<&'static VendorSpec> {
    let tool = coding_tool(code, name);
    VENDORS.iter().find(|vendor| vendor.tools.contains(&tool))
}

#[derive(Clone, Debug)]
struct ParsedListOptions {
    all: bool,
    sponsor: Option<String>,
    statuses: Vec<AgentStatus>,
    connections: Vec<AgentConnection>,
    vendors: Vec<String>,
    spaces: Vec<String>,
    q: Option<Vec<String>>,
    sort: AgentSort,
    resolved_requests_cursor: Option<String>,
}

impl ParsedListOptions {
    fn new(options: AgentListOptions) -> Result<Self, AgentError> {
        if !options.all && options.sponsor.is_some() {
            return Err(invalid_filter(
                "sponsor",
                message!(messages, "auth-validation-failed-agent-filter-all-sponsor"),
            ));
        }
        if !options.all && options.resolved_requests_cursor.is_some() {
            return Err(invalid_filter(
                "resolved_requests_cursor",
                message!(messages, "auth-validation-failed-agent-filter-all-cursor"),
            ));
        }
        let statuses = parse_enum_filters(
            &options.status,
            "status",
            message!(messages, "auth-validation-failed-agent-filter-status"),
        )?;
        let connections = parse_enum_filters(
            &options.connection,
            "connection",
            message!(messages, "auth-validation-failed-agent-filter-connection"),
        )?;
        let mut vendors = options.vendor;
        for vendor in &vendors {
            if !VENDORS.iter().any(|spec| spec.code == vendor) {
                return Err(invalid_filter(
                    "vendor",
                    message!(messages, "auth-validation-failed-agent-filter-vendor"),
                ));
            }
        }
        vendors.sort();
        vendors.dedup();
        let sort = options
            .sort
            .as_deref()
            .map(|raw| {
                AgentSort::try_from(raw).map_err(|()| {
                    let detail = message!(messages, "auth-validation-failed-agent-filter-sort");
                    invalid_filter("sort", detail)
                })
            })
            .transpose()?
            .unwrap_or_default();
        let q = parse_query_text(options.q)?;
        Ok(Self {
            all: options.all,
            sponsor: options.sponsor,
            statuses,
            connections,
            vendors,
            spaces: options.space,
            q,
            sort,
            resolved_requests_cursor: options.resolved_requests_cursor,
        })
    }
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct ProjectedCandidate {
    agent: agent::Model,
    disconnected: bool,
    band: u8,
    status: AgentStatus,
    connection: AgentConnection,
    state: String,
    name_folded: String,
    id: Uuid,
    sponsor_id: Uuid,
    sponsor_name: Option<String>,
    last_used_at: Option<ApiTime>,
    vendor_code: Option<String>,
    visible_space_ids: Vec<Uuid>,
}

pub(crate) async fn list(
    state: &AuthState,
    caller: &VerifiedCaller,
    options: AgentListOptions,
    (can_manage, tenant_name): (bool, &str),
) -> Result<AgentListPage, AgentError> {
    let person = caller.person()?;
    let time = projection_time(state)?;
    let cutoff = time.now.saturating_sub(30 * 24 * 60 * 60 * 1000);
    let sign_in_cutoff = retention_cutoff(state)?;
    let tenant = require_stored_id(&person.tenant_id)?;
    let sponsor = require_stored_id(&person.person_id)?;
    let library_caller = caller.library_caller();
    let resolved_binding = resolved_requests_binding(&person.tenant_id, &person.account_id);
    let ((parsed, candidates, auth_facts), core_facts) =
        load_agent_list_facts(&state.library, &library_caller, async |tx, sees_open| {
            if (options.all
                || options.sponsor.is_some()
                || options.resolved_requests_cursor.is_some())
                && !can_manage
            {
                return Err(role_not_allowed(tenant_name));
            }
            let parsed = ParsedListOptions::new(options.clone())?;
            let resolved_after = decode_resolved_requests_cursor(
                &resolved_binding,
                parsed.resolved_requests_cursor.as_deref(),
            )?;
            let (candidates, auth_facts) = load_auth_candidates(
                tx,
                (tenant, sponsor, sees_open, library_caller.token_space()),
                (parsed.all, cutoff, sign_in_cutoff),
            )
            .await?;
            let request = build_core_request(
                &candidates,
                &parsed,
                options.page.cursor.as_deref(),
                resolved_after,
            );
            Ok(((parsed, candidates, auth_facts), request))
        })
        .await?;
    let largest = state.library.settings().core.pages.largest;
    build_list_page(
        (&person.tenant_id, &person.account_id),
        (&options.page, &resolved_binding, largest),
        (&parsed, candidates, &auth_facts, &core_facts),
        time,
    )
}

fn build_list_page(
    (tenant_id, account_id): (&str, &str),
    (page_options, resolved_binding, largest): (&PageOptions, &CursorBinding, u16),
    (parsed, candidates, auth_facts, core_facts): (
        &ParsedListOptions,
        Vec<agent::Model>,
        &AgentFacts,
        &AgentListFacts,
    ),
    time: ProjectionTime<'_>,
) -> Result<AgentListPage, AgentError> {
    let binding = list_cursor_binding(tenant_id, account_id, parsed, core_facts)?;
    let after = decode_agent_cursor(&binding, page_options.cursor.as_deref())?;
    let limit = page_options.page_size.min(largest.into());
    let index = AgentFactsIndex::new(auth_facts);
    let projected = build_projected_candidates(
        candidates,
        &index,
        core_facts,
        time,
        (parsed.all, parsed.sort),
    );
    let (counts, total) = if page_options.cursor.is_none() {
        let (counts, total) = compute_live_counts(&projected, parsed.all);
        (Some(counts), Some(total))
    } else {
        (None, None)
    };
    let resolved_requests =
        map_resolved_requests_page(resolved_binding, core_facts.resolved_requests.as_ref());
    let page = filter_sort_and_paginate(projected, (parsed, core_facts), (after, limit, &binding))?;
    let items = page
        .0
        .into_iter()
        .map(|entry| materialize_listed_agent(entry, &index, core_facts, time))
        .collect::<Result<Vec<_>, DbErr>>()?;
    Ok(AgentListPage {
        items,
        counts,
        total,
        next_cursor: page.1,
        resolved_requests,
    })
}

fn role_not_allowed(tenant_name: &str) -> AgentError {
    rule_refusal(message!(
        messages,
        "auth-access-role-not-allowed-agents",
        org = MessageValue::Text(tenant_name.to_owned())
    ))
}

fn rule_refusal(sentence: impl Into<Message>) -> AgentError {
    CallerError::Refused(
        Refusal::builder()
            .kind(RefusalKind::Rule)
            .code("access.role_not_allowed")
            .sentence(sentence)
            .build(),
    )
    .into()
}

fn parse_enum_filters<T: Ord + for<'a> TryFrom<&'a str>>(
    values: &[String],
    field: &'static str,
    detail: Message,
) -> Result<Vec<T>, AgentError> {
    let mut parsed = values
        .iter()
        .map(|raw| T::try_from(raw.as_str()).map_err(|_| invalid_filter(field, detail.clone())))
        .collect::<Result<Vec<_>, _>>()?;
    parsed.sort();
    parsed.dedup();
    Ok(parsed)
}

fn parse_query_text(q: Option<String>) -> Result<Option<Vec<String>>, AgentError> {
    let Some(raw) = q else {
        return Ok(None);
    };
    if raw.contains('\0') {
        return Err(invalid_filter(
            "q",
            message!(messages, "auth-validation-failed-agent-filter-q-nul"),
        ));
    }
    Ok((!raw.trim().is_empty()).then(|| folded_words(&raw)))
}

fn invalid_filter(field: &'static str, detail: Message) -> AgentError {
    AgentError::InvalidFilter { field, detail }
}

fn invalid_page_cursor() -> AgentError {
    let detail = message!(messages, "auth-validation-failed-agent-filter-cursor");
    invalid_filter("resolved_requests_cursor", detail)
}

/// A refused agent's stored values, and the English they word with its code.
fn agent_refusal(
    catalogs: &Catalogs,
    agent: &agent::Model,
) -> (Option<String>, Option<Map<String, Value>>) {
    let values = agent.refusal_values.as_ref().and_then(Value::as_object);
    let code = agent.refusal_code.as_deref();
    let sentence = code
        .zip(values)
        .map(|(code, values)| catalogs.stored(code, values).english());
    (sentence, values.cloned())
}

async fn load_auth_candidates(
    transaction: &DatabaseTransaction,
    (tenant, reader, sees_open, token_space): (Uuid, Uuid, bool, Option<Uuid>),
    (all, cutoff, sign_in_cutoff): (bool, i64, i64),
) -> Result<(Vec<agent::Model>, AgentFacts), AgentError> {
    let repo = AgentRepository::builder().connection(transaction).build();
    let rows = if all {
        repo.in_tenant(tenant).await?
    } else {
        repo.in_sponsor(tenant, reader).await?
    };
    let candidates: Vec<agent::Model> = rows
        .into_iter()
        .filter(|agent| {
            agent
                .disconnected_at
                .is_none_or(|at| wire_time(at) >= cutoff)
        })
        .collect();
    let facts = facts_for_agents(
        transaction,
        (tenant, reader, sees_open, token_space),
        &candidates,
        sign_in_cutoff,
    )
    .await?;
    Ok((candidates, facts))
}

fn build_core_request(
    candidates: &[agent::Model],
    parsed: &ParsedListOptions,
    agent_cursor: Option<&str>,
    resolved_requests_after: Option<KeysetPosition>,
) -> AgentListFactsRequest {
    let agent_ids: Vec<Uuid> = candidates.iter().map(|agent| agent.id).collect();
    let sponsor_ids = if parsed.all {
        let mut ids: Vec<Uuid> = candidates
            .iter()
            .map(|agent| agent.sponsor_person_id)
            .collect();
        ids.sort_unstable();
        ids.dedup();
        ids
    } else {
        Vec::new()
    };
    let include_resolved_requests =
        parsed.all && (agent_cursor.is_none() || resolved_requests_after.is_some());
    AgentListFactsRequest::builder()
        .agent_ids(agent_ids)
        .sponsor_ids(sponsor_ids)
        .sponsor_filter(parsed.sponsor.clone())
        .space_filters(parsed.spaces.clone())
        .include_resolved_requests(include_resolved_requests)
        .resolved_requests_after(resolved_requests_after)
        .build()
}

fn resolved_requests_binding(tenant_id: &str, account_id: &str) -> CursorBinding {
    CursorBinding::builder()
        .list(format!("agent-resolved-requests:{tenant_id}"))
        .caller(account_id.to_owned())
        .version(1_u16)
        .build()
}

fn decode_resolved_requests_cursor(
    binding: &CursorBinding,
    cursor: Option<&str>,
) -> Result<Option<KeysetPosition>, AgentError> {
    let Some(cursor) = cursor else {
        return Ok(None);
    };
    let position = decode_keyset_cursor(binding, cursor).map_err(|_| invalid_page_cursor())?;
    let SortKey::Time(at) = position.sort_key else {
        return Err(invalid_page_cursor());
    };
    if cursor_timestamp(at).is_none() {
        return Err(invalid_page_cursor());
    }
    Ok(Some(position))
}

fn map_resolved_requests_page(
    binding: &CursorBinding,
    facts: Option<&ResolvedAgentRequestsFacts>,
) -> Option<ResolvedAgentRequestsPage> {
    facts.map(|facts| ResolvedAgentRequestsPage {
        items: facts.items.clone(),
        next_cursor: facts
            .next
            .as_ref()
            .map(|position| encode_keyset_cursor(binding, position)),
        private_spaces: facts.private_spaces,
    })
}

fn list_cursor_binding(
    tenant_id: &str,
    account_id: &str,
    parsed: &ParsedListOptions,
    core_facts: &AgentListFacts,
) -> Result<CursorBinding, DbErr> {
    let status_keys: Vec<&str> = parsed.statuses.iter().map(|s| s.as_str()).collect();
    let connection_keys: Vec<&str> = parsed.connections.iter().map(|c| c.as_str()).collect();
    let scope = serde_json::to_string(&(
        parsed.all,
        core_facts.resolved_sponsor,
        status_keys,
        connection_keys,
        &parsed.vendors,
        &core_facts.resolved_space_ids,
        &parsed.q,
        parsed.sort.as_str(),
    ))
    .map_err(|error| DbErr::Custom(error.to_string()))?;
    Ok(CursorBinding::builder()
        .list(format!("agents:{tenant_id}:{}", sha256_hex(&scope)))
        .caller(account_id.to_owned())
        .version(6_u16)
        .build())
}

fn build_projected_candidates(
    candidates: Vec<agent::Model>,
    index: &AgentFactsIndex<'_>,
    core_facts: &AgentListFacts,
    time: ProjectionTime<'_>,
    (all, sort): (bool, AgentSort),
) -> Vec<ProjectedCandidate> {
    let empty_core = AgentListItemFacts::default();
    candidates
        .into_iter()
        .map(|agent| {
            let core = core_facts.agents.get(&agent.id).unwrap_or(&empty_core);
            project_candidate(
                agent,
                index,
                (core, &core_facts.sponsors),
                time,
                (all, sort),
            )
        })
        .collect()
}

fn compute_live_counts(projected: &[ProjectedCandidate], all: bool) -> (AgentCounts, u64) {
    let mut status = AgentStatusCounts::default();
    let mut vendor: BTreeMap<String, u64> = BTreeMap::new();
    let mut sponsor: BTreeMap<String, u64> = BTreeMap::new();
    let mut total = 0_u64;
    for entry in projected {
        if entry.disconnected {
            continue;
        }
        total += 1;
        match entry.status {
            AgentStatus::WaitingOnYou => status.waiting_on_you += 1,
            AgentStatus::Failed => status.failed += 1,
            AgentStatus::Quiet => status.quiet += 1,
            AgentStatus::WaitingOn => status.waiting_on += 1,
            AgentStatus::Blocked => status.blocked += 1,
            AgentStatus::Working => status.working += 1,
            AgentStatus::Idle => status.idle += 1,
        }
        if let Some(code) = &entry.vendor_code {
            *vendor.entry(code.clone()).or_insert(0) += 1;
        }
        if all {
            *sponsor.entry(entry.sponsor_id.to_string()).or_insert(0) += 1;
        }
    }
    (
        AgentCounts {
            status,
            vendor,
            sponsor: all.then_some(sponsor),
        },
        total,
    )
}

type AgentCursorKey = (bool, u8, String, Uuid);

fn filter_sort_and_paginate(
    projected: Vec<ProjectedCandidate>,
    (parsed, core_facts): (&ParsedListOptions, &AgentListFacts),
    (after, limit, binding): (Option<AgentCursorKey>, u64, &CursorBinding),
) -> Result<(Vec<ProjectedCandidate>, Option<String>), DbErr> {
    let mut filtered: Vec<ProjectedCandidate> = projected
        .into_iter()
        .filter(|entry| matches_filters(entry, parsed, core_facts))
        .collect();
    filtered.sort_by(|a, b| {
        (a.disconnected, a.band, &a.name_folded, a.id).cmp(&(
            b.disconnected,
            b.band,
            &b.name_folded,
            b.id,
        ))
    });
    if let Some(after) = after {
        filtered.retain(|entry| {
            (entry.disconnected, entry.band, &entry.name_folded, entry.id)
                > (after.0, after.1, &after.2, after.3)
        });
    }
    let more = filtered.len() as u64 > limit;
    filtered.truncate(limit as usize);
    let next_cursor = filtered
        .last()
        .filter(|_| more)
        .map(|entry| encode_agent_cursor(binding, entry))
        .transpose()?;
    Ok((filtered, next_cursor))
}

fn matches_filters(
    entry: &ProjectedCandidate,
    parsed: &ParsedListOptions,
    core_facts: &AgentListFacts,
) -> bool {
    if let Some(sponsor_id) = core_facts.resolved_sponsor
        && entry.sponsor_id != sponsor_id
    {
        return false;
    }
    if !parsed.statuses.is_empty() && !parsed.statuses.contains(&entry.status) {
        return false;
    }
    if !parsed.connections.is_empty() && !parsed.connections.contains(&entry.connection) {
        return false;
    }
    if !parsed.vendors.is_empty()
        && !entry
            .vendor_code
            .as_ref()
            .is_some_and(|code| parsed.vendors.contains(code))
    {
        return false;
    }
    if !core_facts.resolved_space_ids.is_empty()
        && !entry
            .visible_space_ids
            .iter()
            .any(|space_id| core_facts.resolved_space_ids.contains(space_id))
    {
        return false;
    }
    if let Some(words) = &parsed.q
        && (words.is_empty()
            || !words
                .iter()
                .all(|word| entry.name_folded.contains(word.as_str())))
    {
        return false;
    }
    true
}

fn decode_agent_cursor(
    binding: &CursorBinding,
    cursor: Option<&str>,
) -> Result<Option<AgentCursorKey>, AgentError> {
    let Some(cursor) = cursor else {
        return Ok(None);
    };
    let position = decode_keyset_cursor(binding, cursor).map_err(|_| AgentError::InvalidCursor)?;
    let SortKey::Text(payload) = position.sort_key else {
        return Err(AgentError::InvalidCursor);
    };
    let (disconnected, band, name_folded) = serde_json::from_str::<(bool, u8, String)>(&payload)
        .map_err(|_| AgentError::InvalidCursor)?;
    Ok(Some((disconnected, band, name_folded, position.id)))
}

fn encode_agent_cursor(
    binding: &CursorBinding,
    entry: &ProjectedCandidate,
) -> Result<String, DbErr> {
    let payload = serde_json::to_string(&(entry.disconnected, entry.band, &entry.name_folded))
        .map_err(|error| DbErr::Custom(error.to_string()))?;
    Ok(encode_keyset_cursor(
        binding,
        &KeysetPosition::builder()
            .sort_key(SortKey::Text(payload))
            .id(entry.id)
            .build(),
    ))
}

pub(crate) async fn read_agent_detail(
    state: &AuthState,
    caller: &VerifiedCaller,
    (agent_ref, sponsor_query): (&str, Result<Option<String>, ()>),
    (can_manage, tenant_name): (bool, &str),
) -> Result<AgentDetail, AgentError> {
    let time = projection_time(state)?;
    let ((row, auth_facts), detail_facts) = read_agent_target(
        state,
        caller,
        (agent_ref, sponsor_query),
        (can_manage, tenant_name),
    )
    .await?;
    materialize_agent_detail(row, &auth_facts, &detail_facts, time).map_err(Into::into)
}

/// Call only after the write accepted the caller: this checks no access.
pub(crate) async fn read_written_agent(
    state: &AuthState,
    caller: &VerifiedCaller,
    agent_id: &str,
) -> Result<AgentDetail, AgentError> {
    let person = caller.person()?;
    let tenant = require_stored_id(&person.tenant_id)?;
    let reader = require_stored_id(&person.person_id)?;
    let id = stored_id(agent_id).ok_or(AgentError::NotFound)?;
    let sign_in_cutoff = retention_cutoff(state)?;
    let time = projection_time(state)?;
    let ((row, auth_facts), detail_facts) = read_agent_after_write(
        &state.library,
        &caller.library_caller(),
        async |tx, sees_open| -> Result<_, AgentError> {
            let row = AgentRepository::builder()
                .connection(tx)
                .build()
                .by_ids(tenant, &[id])
                .await?
                .into_iter()
                .next()
                .ok_or(AgentError::NotFound)?;
            let auth_facts = facts_for_agents(
                tx,
                (
                    tenant,
                    reader,
                    sees_open,
                    caller.library_caller().token_space(),
                ),
                from_ref(&row),
                sign_in_cutoff,
            )
            .await?;
            let (agent_id, sponsor_id) = (row.id, row.sponsor_person_id);
            Ok(((row, auth_facts), agent_id, sponsor_id))
        },
    )
    .await?;
    let mut record = materialize_agent_detail(row, &auth_facts, &detail_facts, time)?;
    record.agent.sign_ins.clear();
    Ok(record)
}

/// Returns an ID as it is, so that the write words its own refusal, and looks a name up.
pub(crate) async fn find_agent_id(
    state: &AuthState,
    caller: &VerifiedCaller,
    (agent_ref, sponsor): (&str, Option<&str>),
    (can_manage, tenant_name): (bool, &str),
) -> Result<String, AgentError> {
    if matches!(Reference::parse(agent_ref), Reference::Id(_)) {
        return Ok(agent_ref.to_owned());
    }
    // Refused before any lookup, so that the answer doesn't tell whether the agent exists.
    if let Some(sponsor) = sponsor.filter(|_| !can_manage) {
        let input = ServerWordsInput::builder()
            .agent(agent_ref)
            .sponsor(sponsor)
            .tenant(tenant_name)
            .action("disconnect")
            .build();
        let settings = state.library.settings();
        return Err(rule_refusal(sponsor_only_disconnect(
            &settings.server_words,
            &input,
        )));
    }
    let transaction = lorebay_database::begin_read(state.database.connection()).await?;
    let sponsor = sponsor.map(str::to_owned);
    let target = (agent_ref, Ok(sponsor));
    let row = find_agent_target(&transaction, caller, target, (can_manage, tenant_name)).await?;
    transaction.commit().await?;
    Ok(row.id.to_string())
}

async fn read_agent_target(
    state: &AuthState,
    caller: &VerifiedCaller,
    target: (&str, Result<Option<String>, ()>),
    access: (bool, &str),
) -> Result<((agent::Model, AgentFacts), AgentDetailFacts), AgentError> {
    let sign_in_cutoff = retention_cutoff(state)?;
    read_agent_transaction(
        &state.library,
        &caller.library_caller(),
        async |tx, sees_open| -> Result<_, AgentError> {
            let (row, auth_facts) =
                load_agent_target(tx, caller, target, access, (sign_in_cutoff, sees_open)).await?;
            let (agent_id, sponsor_id) = (row.id, row.sponsor_person_id);
            Ok(((row, auth_facts), agent_id, sponsor_id))
        },
    )
    .await
}

async fn load_agent_target(
    tx: &DatabaseTransaction,
    caller: &VerifiedCaller,
    target: (&str, Result<Option<String>, ()>),
    access: (bool, &str),
    (sign_in_cutoff, sees_open): (i64, bool),
) -> Result<(agent::Model, AgentFacts), AgentError> {
    let row = find_agent_target(tx, caller, target, access).await?;
    let reader = require_stored_id(&caller.person()?.person_id)?;
    let auth_facts = facts_for_agents(
        tx,
        (
            row.tenant_id,
            reader,
            sees_open,
            caller.library_caller().token_space(),
        ),
        from_ref(&row),
        sign_in_cutoff,
    )
    .await?;
    Ok((row, auth_facts))
}

async fn find_agent_target(
    tx: &DatabaseTransaction,
    caller: &VerifiedCaller,
    (agent_ref, sponsor_query): (&str, Result<Option<String>, ()>),
    (can_manage, tenant_name): (bool, &str),
) -> Result<agent::Model, AgentError> {
    let person = caller.person()?;
    let nul = message!(messages, "auth-validation-failed-agent-reference-nul");
    reject_nul_input("agent", agent_ref, nul)?;
    let sponsor_param = parse_sponsor_query(sponsor_query)?;
    if sponsor_param.is_some() && !can_manage {
        return Err(role_not_allowed(tenant_name));
    }
    let tenant = require_stored_id(&person.tenant_id)?;
    let caller_person_id = require_stored_id(&person.person_id)?;
    let resolved_sponsor = match sponsor_param.as_deref() {
        Some(raw) => Some(resolve_sponsor_target(tx, &person.tenant_id, raw).await?),
        None => None,
    };
    resolve_agent_target(
        tx,
        (tenant, caller_person_id),
        (agent_ref, resolved_sponsor),
        can_manage,
    )
    .await
}

type SignInKey = (bool, Reverse<i64>, Reverse<Uuid>);

fn decode_sign_in_boundary(binding: &CursorBinding, cursor: &str) -> Result<SignInKey, AgentError> {
    let position = decode_keyset_cursor(binding, cursor).map_err(|_| AgentError::InvalidCursor)?;
    let SortKey::Text(key) = position.sort_key else {
        return Err(AgentError::InvalidCursor);
    };
    let (group, used) = key.split_once(':').ok_or(AgentError::InvalidCursor)?;
    let disconnected = match group {
        "0" => false,
        "1" => true,
        _ => return Err(AgentError::InvalidCursor),
    };
    let used = used.parse().map_err(|_| AgentError::InvalidCursor)?;
    Ok((disconnected, Reverse(used), Reverse(position.id)))
}

/// Disconnected sign-ins go last; a group runs newest use first, counting creation until first use.
fn sign_in_key(row: &agent_sign_in::Model, now: i64) -> SignInKey {
    (
        !lists_as_live(row, now),
        Reverse(wire_time(row.last_used_at.unwrap_or(row.created_at))),
        Reverse(row.id),
    )
}

fn page_sign_ins<R: Borrow<agent_sign_in::Model>, C>(
    mut rows: Vec<(R, C)>,
    (binding, now): (&CursorBinding, i64),
    (options, largest): (&PageOptions, u16),
) -> Result<Page<(R, C)>, AgentError> {
    let after = options
        .cursor
        .as_deref()
        .map(|cursor| decode_sign_in_boundary(binding, cursor))
        .transpose()?;
    rows.sort_by_key(|(row, _)| sign_in_key(row.borrow(), now));
    if let Some(after) = after {
        rows.retain(|(row, _)| sign_in_key(row.borrow(), now) > after);
    }
    let limit = usize::try_from(options.page_size.min(largest.into()))
        .map_err(|_| AgentError::InvalidCursor)?;
    let more = rows.len() > limit;
    rows.truncate(limit);
    let next_cursor = rows.last().filter(|_| more).map(|(row, _)| {
        let (group, used, id) = sign_in_key(row.borrow(), now);
        encode_keyset_cursor(
            binding,
            &KeysetPosition::builder()
                .sort_key(SortKey::Text(format!("{}:{}", u8::from(group), used.0)))
                .id(id.0)
                .build(),
        )
    });
    Ok(Page {
        items: rows,
        next_cursor,
    })
}

pub(crate) async fn list_agent_sign_ins(
    state: &AuthState,
    caller: &VerifiedCaller,
    target: (&str, Result<Option<String>, ()>),
    (can_manage, tenant_name): (bool, &str),
    options: PageOptions,
) -> Result<Page<AgentSignIn>, AgentError> {
    let person = caller.person()?;
    let time = projection_time(state)?;
    let ((row, auth_facts), _) =
        read_agent_target(state, caller, target, (can_manage, tenant_name)).await?;
    let binding = CursorBinding::builder()
        .list(format!("agent-sign-ins:{}:{}", person.tenant_id, row.id))
        .caller(person.account_id.clone())
        .version(1_u16)
        .build();
    let rows = auth_facts
        .connections
        .iter()
        .map(|(row, client)| (row, client.as_ref()))
        .collect();
    let largest = state.library.settings().core.pages.largest;
    let page = page_sign_ins(rows, (&binding, time.now), (&options, largest))?;
    let index = AgentFactsIndex::new(&auth_facts);
    let items = page
        .items
        .into_iter()
        .map(|(row, client)| project_connection(row, client, &index, time))
        .collect::<Result<Vec<_>, DbErr>>()?;
    Ok(Page {
        items,
        next_cursor: page.next_cursor,
    })
}

pub(crate) async fn read_agent_prompt(
    state: &AuthState,
    caller: &VerifiedCaller,
    agent_ref: &str,
    query: Result<Vec<(String, String)>, ()>,
) -> Result<AgentPromptResponse, AgentError> {
    let library_caller = caller.library_caller();
    let mut chosen_kind = None;
    let name_limit = state.library.settings().core.texts.name;
    let prompt = read_agent_prompt_transaction(&state.library, &library_caller, async |tx| {
        let person = caller.person()?;
        let nul = message!(messages, "auth-validation-failed-agent-reference-nul");
        reject_nul_input("agent", agent_ref, nul)?;
        let parsed = parse_prompt_query(query, name_limit)?;
        chosen_kind = Some(parsed.kind);
        let tenant = require_stored_id(&person.tenant_id)?;
        let sponsor_id = require_stored_id(&person.person_id)?;
        let row = resolve_agent_target(tx, (tenant, sponsor_id), (agent_ref, None), false).await?;
        let name_taken = match parsed.name.as_deref() {
            Some(new_name) => check_prompt_name(tx, &row, new_name, name_limit).await?,
            None => false,
        };
        Ok::<_, AgentError>(
            AgentPromptInput::builder()
                .agent_id(row.id)
                .agent_name(row.name)
                .kind(parsed.kind.into_core())
                .task(parsed.task)
                .new_name(parsed.name)
                .name_taken(name_taken)
                .build(),
        )
    })
    .await?;
    let kind = chosen_kind.ok_or_else(|| anyhow::anyhow!("missing prompt kind"))?;
    Ok(AgentPromptResponse { kind, prompt })
}

/// Refuses a new name the agent can't take, and says whether another of its sponsor's has it.
async fn check_prompt_name(
    tx: &DatabaseTransaction,
    row: &agent::Model,
    new_name: &str,
    name_limit: usize,
) -> Result<bool, AgentError> {
    let owner = (row.tenant_id, row.sponsor_person_id);
    // An agent in no space is told that before its new name is compared with anyone's.
    if new_name != row.name
        && agent_has_space(tx, owner, row.id).await?
        && let Some(detail) =
            check_new_agent_name(tx, owner, new_name, &row.vendor_name, name_limit).await?
    {
        return Err(AgentError::InvalidInput {
            field: "name",
            code: "invalid",
            detail,
        });
    }
    let other = AgentRepository::builder()
        .connection(tx)
        .build()
        .by_name(
            row.tenant_id,
            row.sponsor_person_id,
            &new_name.to_lowercase(),
        )
        .await?;
    Ok(other.is_some_and(|other| other.id != row.id))
}

struct ParsedPromptQuery {
    kind: AgentPromptKind,
    task: Option<String>,
    name: Option<String>,
}

fn parse_prompt_query(
    query: Result<Vec<(String, String)>, ()>,
    name_limit: usize,
) -> Result<ParsedPromptQuery, AgentError> {
    let pairs = query.map_err(|()| AgentError::InvalidInput {
        field: "kind",
        code: "invalid",
        detail: message!(messages, "auth-validation-failed-prompt-kind"),
    })?;
    let mut kinds = Vec::new();
    let mut tasks = Vec::new();
    let mut names = Vec::new();
    for (field, value) in pairs {
        match field.as_str() {
            "kind" => kinds.push(value),
            "task" => tasks.push(value),
            "name" => names.push(value),
            _ => {}
        }
    }
    if kinds.len() > 1 {
        return Err(single_value_input("kind"));
    }
    let raw_kind = kinds
        .into_iter()
        .next()
        .filter(|value| !value.is_empty())
        .ok_or_else(|| AgentError::InvalidInput {
            field: "kind",
            code: "required",
            detail: message!(messages, "auth-validation-failed-prompt-kind"),
        })?;
    let nul = message!(messages, "auth-validation-failed-prompt-kind-nul");
    reject_nul_input("kind", &raw_kind, nul)?;
    let kind = AgentPromptKind::parse(&raw_kind).ok_or_else(|| AgentError::InvalidInput {
        field: "kind",
        code: "invalid",
        detail: message!(messages, "auth-validation-failed-prompt-kind"),
    })?;
    let task = match kind {
        AgentPromptKind::Retry => {
            if tasks.len() > 1 {
                return Err(single_value_input("task"));
            }
            Some(parse_prompt_task(tasks.into_iter().next())?)
        }
        _ => None,
    };
    let name = match kind {
        AgentPromptKind::Rename => {
            if names.len() > 1 {
                return Err(single_value_input("name"));
            }
            Some(parse_prompt_name(names.into_iter().next(), name_limit)?)
        }
        _ => None,
    };
    Ok(ParsedPromptQuery { kind, task, name })
}

fn single_value_input(field: &'static str) -> AgentError {
    AgentError::InvalidInput {
        field,
        code: "invalid",
        detail: one_value_message(field),
    }
}

fn parse_prompt_task(raw_task: Option<String>) -> Result<String, AgentError> {
    let task = raw_task.ok_or_else(|| AgentError::InvalidInput {
        field: "task",
        code: "required",
        detail: message!(messages, "auth-validation-failed-prompt-task-required"),
    })?;
    let nul = message!(messages, "auth-validation-failed-prompt-task-nul");
    reject_nul_input("task", &task, nul)?;
    if task.trim().is_empty() {
        return Err(AgentError::InvalidInput {
            field: "task",
            code: "required",
            detail: message!(messages, "auth-validation-failed-prompt-task-required"),
        });
    }
    Ok(task)
}

fn parse_prompt_name(raw_name: Option<String>, name_limit: usize) -> Result<String, AgentError> {
    let name = raw_name.ok_or_else(|| AgentError::InvalidInput {
        field: "name",
        code: "required",
        detail: message!(messages, "auth-validation-failed-prompt-name-required"),
    })?;
    let nul = message!(messages, "auth-validation-failed-prompt-name-nul");
    reject_nul_input("name", &name, nul)?;
    if name.trim().is_empty() {
        return Err(AgentError::InvalidInput {
            field: "name",
            code: "required",
            detail: message!(messages, "auth-validation-failed-prompt-name-required"),
        });
    }
    match validate_agent_name(&name, name_limit) {
        Ok(()) => Ok(name),
        Err(AuthorizationError::AgentNameTooLong(over)) => Err(AgentError::InvalidInput {
            field: "name",
            code: "too_long",
            detail: message!(
                messages,
                "auth-validation-failed-prompt-name-too-long",
                actual = MessageValue::Count(i64::try_from(over.actual).unwrap_or(i64::MAX)),
                max = MessageValue::Count(i64::try_from(over.limit).unwrap_or(i64::MAX))
            ),
        }),
        Err(_) => Err(AgentError::InvalidInput {
            field: "name",
            code: "invalid",
            detail: message!(messages, "auth-validation-failed-prompt-name-invalid"),
        }),
    }
}

fn parse_sponsor_query(
    sponsor_query: Result<Option<String>, ()>,
) -> Result<Option<String>, AgentError> {
    let sponsor = sponsor_query.map_err(|()| AgentError::InvalidInput {
        field: "sponsor",
        code: "invalid",
        detail: one_value_message("sponsor"),
    })?;
    let Some(raw) = sponsor else {
        return Ok(None);
    };
    let nul = message!(messages, "auth-validation-failed-sponsor-nul");
    reject_nul_input("sponsor", &raw, nul)?;
    if raw.trim().is_empty() {
        return Err(AgentError::InvalidInput {
            field: "sponsor",
            code: "required",
            detail: message!(messages, "auth-validation-failed-sponsor-required"),
        });
    }
    Ok(Some(raw))
}

fn reject_nul_input(field: &'static str, value: &str, detail: Message) -> Result<(), AgentError> {
    if value.contains('\0') {
        return Err(AgentError::InvalidInput {
            field,
            code: "invalid",
            detail,
        });
    }
    Ok(())
}

pub(super) async fn resolve_sponsor_target(
    tx: &DatabaseTransaction,
    tenant_id: &str,
    raw: &str,
) -> Result<Uuid, AgentError> {
    let person = match Reference::parse(raw) {
        Reference::Id(id) => person_by_id(tx, tenant_id, &id.to_string()).await?,
        Reference::Name(name) if is_id_shaped(name) => None,
        Reference::Name(name) => person_by_username(tx, tenant_id, name).await?,
    }
    .ok_or(AgentError::NotFound)?;
    require_stored_id(&person.id).map_err(Into::into)
}

pub(super) async fn resolve_agent_target(
    tx: &DatabaseTransaction,
    (tenant, caller_person_id): (Uuid, Uuid),
    (agent_ref, resolved_sponsor): (&str, Option<Uuid>),
    can_manage: bool,
) -> Result<agent::Model, AgentError> {
    let repo = AgentRepository::builder().connection(tx).build();
    let expected_sponsor = resolved_sponsor.unwrap_or(caller_person_id);
    match Reference::parse(agent_ref) {
        Reference::Id(id) => {
            let row = repo
                .by_ids(tenant, &[id])
                .await?
                .into_iter()
                .next()
                .ok_or(AgentError::NotFound)?;
            match resolved_sponsor {
                Some(sponsor_id) if row.sponsor_person_id == sponsor_id => Ok(row),
                None if can_manage || row.sponsor_person_id == caller_person_id => Ok(row),
                _ => Err(AgentError::NotFound),
            }
        }
        Reference::Name(name) if is_id_shaped(name) => Err(AgentError::NotFound),
        Reference::Name(name) => repo
            .by_name(tenant, expected_sponsor, &name.to_lowercase())
            .await?
            .ok_or(AgentError::NotFound),
    }
}

pub(crate) async fn list_sign_ins(
    state: &AuthState,
    caller: &VerifiedCaller,
    options: PageOptions,
) -> Result<Page<AgentSignIn>, AgentError> {
    let person = caller.person()?;
    let transaction = state.database.connection().begin().await?;
    let tenant = require_stored_id(&person.tenant_id)?;
    let binding = CursorBinding::builder()
        .list(format!("agent-sign-ins:{}", person.tenant_id))
        .caller(person.account_id.clone())
        .version(1_u16)
        .build();
    let time = projection_time(state)?;
    let cutoff = retention_cutoff(state)?;
    let rows = AgentSignInRepository::builder()
        .connection(&transaction)
        .build()
        .list((&person.account_id, &person.tenant_id), cutoff)
        .await?;
    let largest = state.library.settings().core.pages.largest;
    let page = page_sign_ins(rows, (&binding, time.now), (&options, largest))?;
    let sees_open = state
        .library
        .sees_open_spaces(&transaction, &caller.library_caller())
        .await?;
    let facts = facts_for_connections(
        &transaction,
        (
            tenant,
            require_stored_id(&person.person_id)?,
            sees_open,
            caller.library_caller().token_space(),
        ),
        page.items,
    )
    .await?;
    let index = AgentFactsIndex::new(&facts);
    let items = facts
        .connections
        .iter()
        .map(|(row, client)| project_connection(row, client.as_ref(), &index, time))
        .collect::<Result<Vec<_>, DbErr>>()?;
    transaction.commit().await?;
    Ok(Page {
        items,
        next_cursor: page.next_cursor,
    })
}

pub(crate) async fn read_sign_in(
    state: &AuthState,
    caller: &VerifiedCaller,
    id: &str,
    can_manage: bool,
) -> Result<AgentSignIn, AgentError> {
    let person = caller.person()?;
    let tenant = require_stored_id(&person.tenant_id)?;
    let transaction = state.database.connection().begin().await?;
    let cutoff = retention_cutoff(state)?;
    let (row, client) = AgentSignInRepository::builder()
        .connection(&transaction)
        .build()
        .by_ids_with_client(tenant, &[stored_id(id).ok_or(AgentError::NotFound)?])
        .await?
        .into_iter()
        .find(|(row, _)| can_manage || row.account_id.to_string() == person.account_id)
        .filter(|(row, _)| row.ended_at.is_none_or(|at| wire_time(at) >= cutoff))
        .ok_or(AgentError::NotFound)?;
    let sees_open = state
        .library
        .sees_open_spaces(&transaction, &caller.library_caller())
        .await?;
    let facts = facts_for_connections(
        &transaction,
        (
            tenant,
            require_stored_id(&person.person_id)?,
            sees_open,
            caller.library_caller().token_space(),
        ),
        vec![(row, client)],
    )
    .await?;
    let index = AgentFactsIndex::new(&facts);
    let (row, client) = &facts.connections[0];
    let result = project_connection(row, client.as_ref(), &index, projection_time(state)?)?;
    transaction.commit().await?;
    Ok(result)
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct AgentFactsIndex<'a> {
    reader: Uuid,
    agent_order: HashMap<Uuid, usize>,
    agents_by_id: HashMap<Uuid, &'a agent::Model>,
    connections_by_id: HashMap<Uuid, (&'a agent_sign_in::Model, Option<&'a oauth_client::Model>)>,
    links_by_agent: HashMap<Uuid, Vec<&'a agent_sign_in_agent::Model>>,
    links_by_connection: HashMap<Uuid, Vec<&'a agent_sign_in_agent::Model>>,
    spaces: &'a HashMap<Uuid, AgentTaskSpace>,
}

impl<'a> AgentFactsIndex<'a> {
    fn new(facts: &'a AgentFacts) -> Self {
        let mut agent_order = HashMap::with_capacity(facts.agents.len());
        let mut agents_by_id = HashMap::with_capacity(facts.agents.len());
        for (idx, agent) in facts.agents.iter().enumerate() {
            agent_order.insert(agent.id, idx);
            agents_by_id.insert(agent.id, agent);
        }
        let mut connections_by_id = HashMap::with_capacity(facts.connections.len());
        for (row, client) in &facts.connections {
            connections_by_id.insert(row.id, (row, client.as_ref()));
        }
        let mut links_by_agent: HashMap<Uuid, Vec<&'a agent_sign_in_agent::Model>> = HashMap::new();
        let mut links_by_connection: HashMap<Uuid, Vec<&'a agent_sign_in_agent::Model>> =
            HashMap::new();
        for link in &facts.links {
            links_by_agent.entry(link.agent_id).or_default().push(link);
            links_by_connection
                .entry(link.agent_sign_in_id)
                .or_default()
                .push(link);
        }
        Self::builder()
            .reader(facts.reader)
            .agent_order(agent_order)
            .agents_by_id(agents_by_id)
            .connections_by_id(connections_by_id)
            .links_by_agent(links_by_agent)
            .links_by_connection(links_by_connection)
            .spaces(&facts.spaces)
            .build()
    }

    fn carried_names(&self, connection: Uuid) -> Vec<CarriedAgent> {
        let Some(links) = self.links_by_connection.get(&connection) else {
            return Vec::new();
        };
        let mut by_agent: HashMap<Uuid, (usize, CarriedAgent)> = HashMap::new();
        for link in links {
            let Some(&order) = self.agent_order.get(&link.agent_id) else {
                continue;
            };
            let Some(&agent) = self.agents_by_id.get(&link.agent_id) else {
                continue;
            };
            by_agent.entry(agent.id).or_insert_with(|| {
                (
                    order,
                    CarriedAgent {
                        id: agent.id.to_string(),
                        name: agent.name.clone(),
                        ended_at: link
                            .ended_at
                            .map(|at| ApiTime(at.with_timezone(&chrono::Utc))),
                    },
                )
            });
        }
        let mut ordered: Vec<(usize, CarriedAgent)> = by_agent.into_values().collect();
        ordered.sort_by_key(|(order, _)| *order);
        ordered.into_iter().map(|(_, carried)| carried).collect()
    }

    fn summarize(&self, agent_id: Uuid, time: ProjectionTime<'_>) -> ConnectionSummary {
        let Some(links) = self.links_by_agent.get(&agent_id) else {
            return ConnectionSummary::builder()
                .usable(false)
                .all_live_unused(false)
                .last_used_at(None)
                .build();
        };
        let mut usable = false;
        let mut all_live_unused = true;
        let mut last_used_at: Option<ApiTime> = None;
        for link in links {
            let Some((row, _)) = self.connections_by_id.get(&link.agent_sign_in_id) else {
                continue;
            };
            if let Some(at) = row.last_used_at {
                let api_at = ApiTime(at.with_timezone(&chrono::Utc));
                last_used_at = Some(last_used_at.map_or(api_at, |prev| prev.max(api_at)));
            }
            if link.ended_at.is_none() && is_live_connection(row, time.now) {
                usable = true;
                all_live_unused = all_live_unused && is_unused_connection(row, time);
            }
        }
        ConnectionSummary::builder()
            .usable(usable)
            .all_live_unused(usable && all_live_unused)
            .last_used_at(last_used_at)
            .build()
    }

    fn sign_ins(
        &self,
        agent_id: Uuid,
        time: ProjectionTime<'_>,
    ) -> Result<Vec<AgentSignIn>, DbErr> {
        let Some(links) = self.links_by_agent.get(&agent_id) else {
            return Ok(Vec::new());
        };
        let mut conns: Vec<(&agent_sign_in::Model, Option<&oauth_client::Model>)> = links
            .iter()
            .filter_map(|link| self.connections_by_id.get(&link.agent_sign_in_id).copied())
            .collect();
        conns.sort_by_key(|(row, _)| sign_in_key(row, time.now));
        conns.dedup_by_key(|(row, _)| row.id);
        conns
            .into_iter()
            .map(|(row, client)| project_connection(row, client, self, time))
            .collect()
    }

    fn weakest_live_strength(&self, agent_id: Uuid, now: i64) -> Option<String> {
        let links = self.links_by_agent.get(&agent_id)?;
        let mut weakest: Option<(u8, &str)> = None;
        for link in links {
            if link.ended_at.is_some() {
                continue;
            }
            let Some((row, _)) = self.connections_by_id.get(&link.agent_sign_in_id) else {
                continue;
            };
            if !is_live_connection(row, now) {
                continue;
            }
            let rank = match row.vendor_strength.as_str() {
                "self_described" => 0,
                "declared" => 1,
                "verified" => 2,
                _ => 3,
            };
            if weakest.is_none_or(|(prev, _)| rank < prev) {
                weakest = Some((rank, row.vendor_strength.as_str()));
            }
        }
        weakest.map(|(_, strength)| strength.to_owned())
    }
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct ConnectionSummary {
    usable: bool,
    all_live_unused: bool,
    last_used_at: Option<ApiTime>,
}

pub(crate) fn is_live_connection(row: &agent_sign_in::Model, now: i64) -> bool {
    row.ended_at.is_none() && holds_current_refresh(row, now)
}

/// A run still waiting for its exchange has no refresh credential, so this is false for it.
pub(crate) fn holds_current_refresh(row: &agent_sign_in::Model, now: i64) -> bool {
    row.refresh_expires_at.is_some_and(|at| wire_time(at) > now)
}

pub(crate) fn is_unattended_run(row: &agent_sign_in::Model) -> bool {
    row.kind == SignInKind::UnattendedRun.to_value()
}

pub(super) fn is_waiting_run(row: &agent_sign_in::Model) -> bool {
    row.run_code_hash.is_some()
}

/// Lists show a waiting run as live until it ends, though nothing can use it yet.
fn lists_as_live(row: &agent_sign_in::Model, now: i64) -> bool {
    is_live_connection(row, now) || (row.ended_at.is_none() && is_waiting_run(row))
}

pub(super) fn last_use(row: &agent_sign_in::Model) -> i64 {
    wire_time(row.last_used_at.unwrap_or(row.created_at))
}

fn is_unused_connection(row: &agent_sign_in::Model, time: ProjectionTime<'_>) -> bool {
    time.now.saturating_sub(last_use(row)) >= time.unused
}

fn agent_state(agent: &agent::Model, usable: bool) -> String {
    if agent.disconnected_at.is_some() {
        "disconnected"
    } else if agent.refusal_code.is_some() {
        "refused"
    } else if usable {
        "connected"
    } else {
        "needs-sign-in"
    }
    .into()
}

fn agent_ending(agent: &agent::Model) -> Option<Ending> {
    agent
        .disconnected_at
        .zip(agent.disconnect_cause.clone())
        .map(|(at, reason)| Ending {
            at: ApiTime(at.with_timezone(&chrono::Utc)),
            reason,
            actor: agent.disconnected_by.map(|id| id.to_string()),
        })
}

fn agent_vendor(agent: &agent::Model, index: &AgentFactsIndex<'_>, now: i64) -> AgentVendor {
    AgentVendor {
        code: agent.vendor_code.clone(),
        name: oauth_tool_name(&agent.vendor_name).to_owned(),
        strength: index.weakest_live_strength(agent.id, now),
    }
}

fn project_candidate(
    agent: agent::Model,
    index: &AgentFactsIndex<'_>,
    (core, sponsors): (&AgentListItemFacts, &HashMap<Uuid, String>),
    time: ProjectionTime<'_>,
    (all, sort): (bool, AgentSort),
) -> ProjectedCandidate {
    let summary = index.summarize(agent.id, time);
    let disconnected = agent.disconnected_at.is_some();
    let status = derive_status(core);
    let connection = derive_connection(disconnected, &summary, core);
    let band = sort_band(sort, disconnected, status);
    let sponsor_name = all.then(|| {
        sponsors
            .get(&agent.sponsor_person_id)
            .cloned()
            .unwrap_or_default()
    });
    let state = agent_state(&agent, summary.usable);
    let id = agent.id;
    let sponsor_id = agent.sponsor_person_id;
    let name_folded = fold_letters(&agent.name);
    let vendor_code = agent.vendor_code.clone();
    ProjectedCandidate::builder()
        .agent(agent)
        .disconnected(disconnected)
        .band(band)
        .status(status)
        .connection(connection)
        .state(state)
        .name_folded(name_folded)
        .id(id)
        .sponsor_id(sponsor_id)
        .sponsor_name(sponsor_name)
        .last_used_at(all.then_some(summary.last_used_at).flatten())
        .vendor_code(vendor_code)
        .visible_space_ids(core.spaces.visible_ids.clone())
        .build()
}

fn materialize_listed_agent(
    entry: ProjectedCandidate,
    index: &AgentFactsIndex<'_>,
    core_facts: &AgentListFacts,
    time: ProjectionTime<'_>,
) -> Result<ListedAgent, DbErr> {
    let empty_core = AgentListItemFacts::default();
    let core = core_facts.agents.get(&entry.id).unwrap_or(&empty_core);
    build_listed_agent(
        entry.agent,
        index,
        core,
        time,
        (
            entry.state,
            entry.status,
            entry.connection,
            entry.sponsor_name,
            entry.last_used_at,
        ),
    )
}

fn materialize_agent_detail(
    agent: agent::Model,
    auth_facts: &AgentFacts,
    detail: &AgentDetailFacts,
    time: ProjectionTime<'_>,
) -> Result<AgentDetail, DbErr> {
    let index = AgentFactsIndex::new(auth_facts);
    let summary = index.summarize(agent.id, time);
    let state = agent_state(&agent, summary.usable);
    let status = derive_status(&detail.agent);
    let connection = derive_connection(agent.disconnected_at.is_some(), &summary, &detail.agent);
    let listed = build_listed_agent(
        agent,
        &index,
        &detail.agent,
        time,
        (state, status, connection, None, None),
    )?;
    let waiting = detail.waiting.iter().map(map_waiting_proposal).collect();
    Ok(AgentDetail {
        agent: listed,
        waiting,
    })
}

fn map_waiting_proposal(item: &WaitingProposal) -> AgentWaitingRequest {
    AgentWaitingRequest {
        id: item.id.clone(),
        key: item.key.clone(),
        kind: item.kind.clone(),
        short_link: item.short_link.clone(),
    }
}

fn build_listed_agent(
    agent: agent::Model,
    index: &AgentFactsIndex<'_>,
    core: &AgentListItemFacts,
    time: ProjectionTime<'_>,
    (state, status, connection, sponsor_name, last_used_at): (
        String,
        AgentStatus,
        AgentConnection,
        Option<String>,
        Option<ApiTime>,
    ),
) -> Result<ListedAgent, DbErr> {
    let sign_ins = index.sign_ins(agent.id, time)?;
    let last_task_at = map_optional_time(core.tasks.last_ended_at)?;
    let last_write_at = map_optional_time(
        (status == AgentStatus::Quiet)
            .then_some(core.tasks.last_write_at)
            .flatten(),
    )?;
    let (waiting_on, waiting_on_name) = if status == AgentStatus::WaitingOn {
        (core.waiting_on_id.clone(), core.waiting_on_name.clone())
    } else {
        (None, None)
    };
    let spaces = map_agent_spaces(core);
    let status_task = match status {
        AgentStatus::Blocked => core.tasks.blocked_by.as_ref(),
        AgentStatus::Failed => core.tasks.failed_task.as_ref(),
        _ => None,
    }
    .map(map_task_ref);
    let current_task = match status {
        AgentStatus::Failed => core.tasks.failed_task.as_ref(),
        _ => core.tasks.current.as_ref(),
    }
    .map(map_task_ref);
    let finished_tasks = map_finished_tasks(&core.tasks.finished)?;
    let vendor = agent_vendor(&agent, index, time.now);
    let (refusal, refusal_values) = agent_refusal(time.catalogs, &agent);
    Ok(ListedAgent {
        id: agent.id.to_string(),
        name: agent.name.clone(),
        state,
        status,
        status_task,
        last_write_at,
        waiting_on,
        waiting_on_name,
        connection,
        disconnected: agent_ending(&agent),
        sponsor: agent.sponsor_person_id.to_string(),
        sponsor_name,
        last_used_at,
        vendor,
        spaces,
        private_spaces: core.spaces.private_count,
        current_task,
        finished_tasks,
        last_task_at,
        joined_at: ApiTime(agent.created_at.with_timezone(&chrono::Utc)),
        awaiting_first_space: core.awaiting_first_space,
        refusal,
        refusal_code: agent.refusal_code,
        refusal_values,
        sign_ins,
    })
}

fn map_optional_time(millis: Option<i64>) -> Result<Option<ApiTime>, DbErr> {
    millis.map(map_time).transpose()
}

fn map_time(millis: i64) -> Result<ApiTime, DbErr> {
    DateTime::from_timestamp_millis(millis)
        .map(ApiTime)
        .ok_or_else(|| DbErr::Type(format!("Invalid timestamp millis: {millis}")))
}

fn map_finished_tasks(items: &[AgentFinishedTaskFacts]) -> Result<Vec<AgentFinishedTask>, DbErr> {
    items
        .iter()
        .map(|item| {
            Ok(AgentFinishedTask {
                task: map_task_ref(&item.task),
                ended_at: map_time(item.ended_at)?,
            })
        })
        .collect()
}

fn map_agent_spaces(core: &AgentListItemFacts) -> Vec<AgentSpace> {
    core.spaces
        .visible
        .iter()
        .map(|space| AgentSpace {
            id: space.id.clone(),
            slug: space.slug.clone(),
            name: space.name.clone(),
            role: space.role.into(),
        })
        .collect()
}

fn map_task_ref(task: &AgentTaskFacts) -> AgentTaskRef {
    AgentTaskRef {
        task_id: task.task_id.clone(),
        key: task.key.clone(),
        title: task.title.clone(),
        short_link: task.short_link.clone(),
        space: AgentTaskSpace {
            id: task.space_id.clone(),
            slug: task.space_slug.clone(),
            name: task.space_name.clone(),
        },
    }
}

fn derive_status(core: &AgentListItemFacts) -> AgentStatus {
    if core.waiting_on_you {
        AgentStatus::WaitingOnYou
    } else if core.tasks.failed_task.is_some() {
        AgentStatus::Failed
    } else if core.tasks.quiet {
        AgentStatus::Quiet
    } else if core.waiting_on {
        AgentStatus::WaitingOn
    } else if core.tasks.blocked {
        AgentStatus::Blocked
    } else if core.tasks.active {
        AgentStatus::Working
    } else {
        AgentStatus::Idle
    }
}

fn derive_connection(
    disconnected: bool,
    summary: &ConnectionSummary,
    core: &AgentListItemFacts,
) -> AgentConnection {
    if disconnected {
        AgentConnection::Disconnected
    } else if !core.spaces.has_active() && core.pending_join_approval {
        AgentConnection::WaitingForOk
    } else if !summary.usable {
        AgentConnection::NeedsSignIn
    } else if summary.all_live_unused {
        AgentConnection::Unused
    } else if core.spaces.reads_only {
        AgentConnection::ReadsOnly
    } else {
        AgentConnection::Connected
    }
}

fn sort_band(sort: AgentSort, disconnected: bool, status: AgentStatus) -> u8 {
    match sort {
        AgentSort::Attention => {
            if disconnected {
                4
            } else {
                match status {
                    AgentStatus::WaitingOnYou => 0,
                    AgentStatus::Failed | AgentStatus::Quiet => 1,
                    AgentStatus::Blocked | AgentStatus::Working | AgentStatus::WaitingOn => 2,
                    AgentStatus::Idle => 3,
                }
            }
        }
        AgentSort::Name => u8::from(disconnected),
    }
}

fn project_connection(
    row: &agent_sign_in::Model,
    client: Option<&oauth_client::Model>,
    index: &AgentFactsIndex<'_>,
    time: ProjectionTime<'_>,
) -> Result<AgentSignIn, DbErr> {
    let client = client.ok_or_else(|| DbErr::Type("Missing retained OAuth client".into()))?;
    let ending = row
        .ended_at
        .zip(row.end_reason.as_ref())
        .map(|(at, reason)| Ending {
            at: ApiTime(at.with_timezone(&chrono::Utc)),
            reason: reason.clone(),
            actor: row.end_actor_id.map(|id| id.to_string()),
        });
    let state = if !lists_as_live(row, time.now) {
        "disconnected"
    } else if !is_waiting_run(row) && is_unused_connection(row, time) {
        "unused"
    } else {
        "live"
    };
    let disconnects_at = (state == "unused")
        .then(|| disconnect_time(row, time.timers))
        .transpose()?;
    let name = oauth_tool_name(&row.tool_name);
    Ok(AgentSignIn {
        id: row.id.to_string(),
        sponsor: row.sponsor_person_id.to_string(),
        client_id: wire_client_id(client),
        tool: Tool {
            name: name.to_owned(),
            reported_name: (name != row.tool_name).then(|| row.tool_name.clone()),
            software_id: row.tool_code.clone(),
            version: row.software_version.clone(),
        },
        vendor: Vendor {
            code: row.vendor_code.clone(),
            name: oauth_tool_name(&row.vendor_name).to_owned(),
            strength: row.vendor_strength.clone(),
        },
        kind: row.kind.clone(),
        space: row.space_id.and_then(|id| index.spaces.get(&id)).cloned(),
        posts: row.posts,
        posts_set_by: row.posts_source.clone(),
        receives_personal_context: (row.sponsor_person_id == index.reader)
            .then(|| is_live_connection(row, time.now) && is_personal_tool(row)),
        agents: index.carried_names(row.id),
        created_at: ApiTime(row.created_at.with_timezone(&chrono::Utc)),
        first_used_at: row
            .first_used_at
            .map(|at| ApiTime(at.with_timezone(&chrono::Utc))),
        last_used_at: row
            .last_used_at
            .map(|at| ApiTime(at.with_timezone(&chrono::Utc))),
        state: state.into(),
        ending,
        disconnects_at,
        plugin_request: (state == "live"
            && row.sponsor_person_id == index.reader
            && awaits_plugin(row))
        .then(|| sign_in_tool(row))
        .flatten()
        .map(|tool| lorebay_core::plugin_request(tool, time.source_ref)),
    })
}

/// The inactivity cleanup ends a sign-in at this same time.
fn disconnect_time(
    row: &agent_sign_in::Model,
    timers: &AgentSignInTimers,
) -> Result<ApiTime, DbErr> {
    let deadline = timers
        .deadline(last_use(row))
        .map_err(|error| DbErr::Custom(error.to_string()))?;
    Ok(ApiTime(stored_time(deadline)?.with_timezone(&chrono::Utc)))
}
