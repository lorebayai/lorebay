use std::collections::{HashMap, HashSet};
use std::fmt::{self, Debug, Formatter};
use std::slice::from_ref;
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use lorebay_core::{
    ActorChannel, AgentAdmission, AgentAdmissionInput, AgentIdentity, AgentWaiting, Allowance,
    CallTarget, Caller, CallerError, CreatedAgentSpace, DeliveryAgentCheck, DeliveryAgentSource,
    DeliveryError, DeliveryMode, DeliveryRequest, LibrarySettings, LinkKind, NamespaceTaskSummary,
    NewSpace, OtherAgentTasks, PersonalContextDelivery, PersonalContextError, Refusal, RefusalKind,
    SessionBinding, SessionDelivery, SessionNamespace, SessionSponsor, SessionStart,
    SessionStartMore, Space, SpaceError, SpaceIdentity, TenantError, TenantKind,
    VerifiedDeliveryCaller, Write, WriteOperation, admit_named_agent, agent_no_space_message,
    agent_rename_space, and_list, create_space_for_agent_in, deliver_join_session,
    host_reason_values, is_admitted_agent, namespace_name, own_space_named, person_by_id,
    read_departure_notice_in, read_space, rename_agent_memberships, reserve_link_token,
    space_address, space_for_join, tool_base_name, valid_link_token,
};
use lorebay_http::{
    Claim, FreshRun, IdempotencyCaller, IdempotencyError, IdempotencyKey, KeyedWrite,
    RecordedOutcome, RequestDigest, RouteCall, claim_write,
};
use lorebay_messages::{Catalogs, Message, Value as MessageValue, message};
use lorebay_types::{Reference, Secret, is_id_shaped, unix_millis};
use sea_orm::{
    ConnectionTrait, DatabaseConnection, DatabaseTransaction, DbErr, IntoActiveModel, Set, SqlErr,
    TransactionTrait,
};
use serde::Serialize;
use serde_json::Value;
use thiserror::Error;
use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::access::{
    AccessError, AgentCaller, AgentTenantLock, PersonCaller, PersonSignIn, active_linked_person,
    ended_sign_in_error, link_org_role, lock_agent_graph,
};
use super::account_deletion::refuse_deleted_account;
use super::agent_ending::{AgentEnding, agent_disconnected_sentence, person_name};
use super::agent_names::{check_new_agent_name, choose_default_agent_name, refused_name_text};
use super::agent_session_start::discover_agent_caller;
use super::agents::{holds_current_refresh, is_unattended_run, is_waiting_run};
use super::authorization::{
    AuthorizationDecision, AuthorizationError, validate_agent_name, validate_agent_name_form,
    wrong_account,
};
use super::caller::VerifiedCaller;
use super::oauth_client::oauth_tool_name;
use super::personal_context::is_personal_tool;
use super::plugin_offer;
use super::stored::{millis, require_stored_id, stored_id, stored_time, wire_time};
use super::tenant_deletion::end_agent_sign_ins;
use crate::AuthState;
use crate::entity::{agent, agent_session, agent_sign_in, agent_sign_in_agent, hand_off};
use crate::messages;
use crate::problem::{agent_only, not_found_problem, sponsor_only_disconnect};
use crate::repository::agent::AgentRepository;
use crate::repository::agent_session::AgentSessionRepository;
use crate::repository::agent_sign_in::AgentSignInRepository;
use crate::repository::agent_sign_in_agent::AgentSignInAgentRepository;
use crate::repository::hand_off::{CONSENT_HAND_OFF_KIND, HandOffRepository};

#[derive(Debug, Error)]
pub enum NamedAgentError {
    /// A create's `agent_id` and `agent_name` name two of the sign-in's agents.
    #[error("{}", self.message().english())]
    AgentsDisagree,
    #[error(transparent)]
    Caller(#[from] CallerError),
    #[error(transparent)]
    Database(#[from] DbErr),
    #[error("{sentence} {source}")]
    Departure {
        sentence: String,
        source: Box<NamedAgentError>,
    },
    #[error("{}", self.message().english())]
    Ended,
    #[error(transparent)]
    Idempotency(#[from] IdempotencyError),
    #[error(transparent)]
    Internal(#[from] anyhow::Error),
    #[error("{}", .0.english())]
    InvalidName(Message),
    #[error("{}", self.message().english())]
    InvalidSession,
    #[error(transparent)]
    Knowledge(#[from] lorebay_core::KnowledgeError),
    #[error(transparent)]
    Membership(#[from] lorebay_core::AgentMembershipError),
    #[error("{}", self.message().english())]
    NameTaken,
    #[error("The agent or consent request was not found.")]
    NotFound,
    #[error("{}", .0.english())]
    NotNamed(Message),
    #[error("{}", self.message().english())]
    OnlyOne,
    #[error("{}", .detail.english())]
    Required {
        field: &'static str,
        detail: Message,
    },
    #[error("{}", .0.english())]
    SignInHasAgent(Message),
    #[error(transparent)]
    Space(#[from] lorebay_core::SpaceAccessError),
    #[error(transparent)]
    SpaceFailure(SpaceError),
    #[error("This operation needs the agent's sponsor.")]
    SponsorRequired,
    #[error("{}", .detail.english())]
    Validation {
        field: &'static str,
        detail: Message,
    },
    #[error("{}", .0.english())]
    VendorMismatch(Message),
}

impl NamedAgentError {
    /// The refusal's words; empty for failures answered as server errors. A departure's are its
    /// source's, without the notice's own sentence.
    pub fn message(&self) -> Message {
        match self {
            Self::AgentsDisagree => {
                agent_only("This ID and this name are for different records. Send the ID alone.")
            }
            Self::Caller(error) => error.message(),
            Self::Database(_) | Self::Internal(_) => Message::default(),
            Self::Departure { source, .. } => source.message(),
            Self::Ended => message!(messages, "auth-agent-sign-in-ended"),
            Self::Idempotency(error) => error.message(),
            Self::InvalidName(detail)
            | Self::NotNamed(detail)
            | Self::Required { detail, .. }
            | Self::SignInHasAgent(detail)
            | Self::Validation { detail, .. }
            | Self::VendorMismatch(detail) => detail.clone(),
            Self::InvalidSession => CallerError::InvalidSession.message(),
            Self::Knowledge(error) => error.message(),
            Self::Membership(error) => error.message(),
            Self::NameTaken => message!(messages, "agent-name-taken"),
            Self::NotFound => not_found_problem().detail,
            Self::OnlyOne => message!(messages, "agent-sign-in-only-one"),
            Self::Space(error) => error.message(),
            Self::SpaceFailure(error) => error.message(),
            Self::SponsorRequired => CallerError::PersonRequired.message(),
        }
    }
}

impl From<AccessError> for NamedAgentError {
    fn from(error: AccessError) -> Self {
        match error {
            AccessError::Tenant(error) => error.into(),
            AccessError::Unauthorized => Self::NotFound,
            AccessError::AccountDeleted => Self::Caller(CallerError::AccountDeleted),
            AccessError::AccountStopped => Self::Caller(CallerError::AccountStopped),
            AccessError::AgentSponsorDeparted(sentence) => {
                Self::Caller(CallerError::AgentSponsorDeparted(agent_only(sentence)))
            }
            AccessError::AgentEnded { reason, sentence } => {
                Self::Caller(CallerError::AgentSignInEnded {
                    reason,
                    sentence: agent_only(sentence),
                })
            }
            AccessError::Database(error) => Self::Database(error),
            AccessError::Internal(error) => Self::Internal(error),
        }
    }
}

impl From<lorebay_core::TenantError> for NamedAgentError {
    fn from(error: lorebay_core::TenantError) -> Self {
        match error {
            lorebay_core::TenantError::Caller(error) => Self::Caller(error),
            lorebay_core::TenantError::Database(error) => Self::Database(error),
            lorebay_core::TenantError::Internal(error) => Self::Internal(error),
            lorebay_core::TenantError::NotFound => Self::NotFound,
            error => Self::Internal(error.into()),
        }
    }
}

impl From<SpaceError> for NamedAgentError {
    fn from(error: SpaceError) -> Self {
        match error {
            SpaceError::Caller(error) => Self::Caller(error),
            SpaceError::Access(error) => Self::Space(error),
            SpaceError::Database(error) => Self::Database(error),
            SpaceError::Tenant(error) => error.into(),
            other => Self::SpaceFailure(other),
        }
    }
}

impl From<lorebay_core::TaskError> for NamedAgentError {
    fn from(error: lorebay_core::TaskError) -> Self {
        match error {
            lorebay_core::TaskError::Caller(error) => Self::Caller(error),
            lorebay_core::TaskError::Access(lorebay_core::TaskAccessError::Space(error)) => {
                Self::Space(error)
            }
            error => Self::Internal(error.into()),
        }
    }
}

impl From<lorebay_core::PersonRequestError> for NamedAgentError {
    fn from(error: lorebay_core::PersonRequestError) -> Self {
        match error {
            lorebay_core::PersonRequestError::Caller(error) => Self::Caller(error),
            lorebay_core::PersonRequestError::Access(error) => Self::Space(error),
            lorebay_core::PersonRequestError::Database(error) => Self::Database(error),
            lorebay_core::PersonRequestError::NotFound => Self::NotFound,
            lorebay_core::PersonRequestError::Validation { field, detail } => {
                Self::Validation { field, detail }
            }
            error => Self::Internal(error.into()),
        }
    }
}

#[derive(Clone, Debug, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct JoinOrgInput {
    #[builder(default = None)]
    pub name: Option<String>,
    #[builder(default = false)]
    pub new_agent: bool,
    #[builder(default = None)]
    #[serde(skip_serializing)]
    pub session: Option<String>,
}

#[derive(Clone, Debug, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct JoinSpaceInput {
    #[builder(default = None, setter(strip_option))]
    pub name: Option<String>,
    #[serde(rename = "code", skip_serializing_if = "Option::is_none")]
    #[builder(default = None)]
    pub join_code: Option<String>,
    #[serde(skip_serializing)]
    #[builder(default = None)]
    pub target_space: Option<String>,
    #[builder(default = None)]
    pub rename_of: Option<String>,
    #[builder(default = false)]
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub new_agent: bool,
    #[serde(skip_serializing)]
    #[builder(default = None)]
    pub session: Option<String>,
}

impl From<DeliveryError> for NamedAgentError {
    fn from(error: DeliveryError) -> Self {
        match error {
            DeliveryError::Caller(error) => Self::Caller(error),
            DeliveryError::Database(error) => Self::Database(error),
            DeliveryError::Internal(error) => Self::Internal(error),
            DeliveryError::Knowledge(error) => Self::Knowledge(error),
            DeliveryError::Membership(error) => Self::Membership(error),
            DeliveryError::NotFound => Self::NotFound,
            DeliveryError::PersonalContext(PersonalContextError::Caller(error)) => {
                Self::Caller(error)
            }
            DeliveryError::PersonalContext(PersonalContextError::Access(error)) => {
                Self::Space(error)
            }
            DeliveryError::PersonalContext(PersonalContextError::Database(error)) => {
                Self::Database(error)
            }
            DeliveryError::PersonalContext(PersonalContextError::NotFound) => Self::NotFound,
            DeliveryError::Space(error) => Self::SpaceFailure(error),
            DeliveryError::SpaceAccess(error) => Self::Space(error),
            DeliveryError::Tenant(error) => Self::Space(error.into()),
            DeliveryError::Task(lorebay_core::TaskError::Caller(error)) => Self::Caller(error),
            DeliveryError::Task(lorebay_core::TaskError::Database(error)) => Self::Database(error),
            DeliveryError::Request(lorebay_core::PersonRequestError::Caller(error)) => {
                Self::Caller(error)
            }
            DeliveryError::Request(lorebay_core::PersonRequestError::Access(error)) => {
                Self::Space(error)
            }
            DeliveryError::Request(lorebay_core::PersonRequestError::Database(error)) => {
                Self::Database(error)
            }
            error => Self::Internal(error.into()),
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum SecondSignInSource {
    Create,
    Join,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct SecondSignInPrompt {
    source: SecondSignInSource,
    name: String,
    org: String,
    person: String,
}

impl SecondSignInPrompt {
    fn render(&self, link: &str) -> String {
        let Self {
            source,
            name,
            org,
            person,
        } = self;
        match source {
            SecondSignInSource::Create => format!(
                "Nothing was created. You already have {name} in {org}. Give {person} this link ({link}) and say: \"You already have {name} in {org}, so I'll continue as {name}. Please confirm in your browser.\" Wait for their confirmation; never confirm for them. After they confirm, read your spaces first and create a space only if {person} asked for one. Create under another name only if {person} asks for a second agent, named for what it's for; never add a number."
            ),
            SecondSignInSource::Join => format!(
                "You already have {name} in {org}. Give {person} this link ({link}) and say: \"You already have {name} in {org}, so I'll continue as {name}. Please confirm in your browser.\" Wait for their confirmation; never confirm for them. After they confirm, call get_session_start. Join under another name only if {person} asks for a second agent, named for what it's for; never add a number."
            ),
        }
    }
}

#[derive(Clone, Debug, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct NamedJoin {
    #[builder(default = None)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub next_step: Option<String>,
    #[builder(default = None)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub waiting_count: Option<u64>,
    /// This join gave the sign-in its first agent.
    #[builder(default = false)]
    #[serde(skip)]
    pub first_agent: bool,
    #[builder(default = false)]
    #[serde(skip)]
    pub(crate) org_join_created: bool,
    /// Previous agent name when a rename changes it.
    #[builder(default = None)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub previous_name: Option<String>,
    #[builder(default = None, setter(skip))]
    #[serde(skip)]
    second_sign_in_prompt: Option<SecondSignInPrompt>,
    #[builder(default = None)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub status: Option<String>,
    #[builder(default = None)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub notice: Option<String>,
    #[builder(default = None)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
    pub outcome: String,
    #[builder(default = None)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub join: Option<String>,
    #[builder(default = None)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub agent: Option<AgentIdentity>,
    #[builder(default = None)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub namespace: Option<SessionNamespace>,
    #[builder(default = None)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub language: Option<String>,
    #[builder(default = None)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sponsor: Option<SessionSponsor>,
    #[builder(default = None)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub binding: Option<SessionBinding>,
    #[builder(default = None)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub admission: Option<AgentAdmission>,
    #[builder(default = None)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub spaces: Option<Vec<Space>>,
    #[builder(default = None)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pending: Option<Vec<AgentAdmission>>,
    #[builder(default = None)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tasks: Option<Vec<NamespaceTaskSummary>>,
    #[builder(default = None)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub more: Option<SessionStartMore>,
    #[builder(default = None)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub other_agent_tasks: Option<OtherAgentTasks>,
    #[builder(default = None)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub waiting: Option<AgentWaiting>,
    #[builder(default = None)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub short_link: Option<String>,
    #[builder(default = None)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub space: Option<SpaceIdentity>,
    #[builder(default = None)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub space_id: Option<String>,
    #[builder(default = None)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub space_instruction: Option<String>,
    #[builder(default = None)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub text: Option<Secret<String>>,
    #[builder(default = None)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rules: Option<Vec<lorebay_core::SessionRule>>,
    #[builder(default = None)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub personal_context: Option<PersonalContextDelivery>,
    #[builder(default = None)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub map: Option<lorebay_core::KnowledgeMap>,
    #[builder(default = None)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub news: Option<lorebay_core::SpaceNews>,
    #[builder(default = None)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub waiting_on: Option<String>,
    #[builder(default = None)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub destination: Option<String>,
    #[builder(default = None)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub request_id: Option<String>,
    #[builder(default = None)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub plugin_suggestion: Option<lorebay_core::PluginSuggestion>,
}

#[derive(Clone, Debug, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct AgentControl {
    pub outcome: String,
    pub agents: Vec<AgentIdentity>,
    pub connections: Vec<String>,
    pub effects: Option<lorebay_core::AgentDeparture>,
}

pub(crate) async fn selected_agent(
    database: &DatabaseConnection,
    tenant: &str,
    connection: &str,
    agent_id: Option<&str>,
    session: Option<&str>,
) -> Result<Option<AgentIdentity>, NamedAgentError> {
    validate_session_key(session)?;
    // A reconnect can clear the ending between selection and refusal unless both share a snapshot.
    let transaction = lorebay_database::begin_read(database).await?;
    let tenant = require_stored_id(tenant)?;
    let connection = require_stored_id(connection)?;
    let result =
        selected_agent_in_transaction(&transaction, tenant, connection, agent_id, session).await?;
    transaction.commit().await?;
    Ok(result)
}

pub(super) async fn selected_agent_in_transaction(
    transaction: &DatabaseTransaction,
    tenant: Uuid,
    connection: Uuid,
    agent_id: Option<&str>,
    session: Option<&str>,
) -> Result<Option<AgentIdentity>, NamedAgentError> {
    let links = AgentSignInAgentRepository::builder()
        .connection(transaction)
        .build()
        .history_in_connection(tenant, connection)
        .await?;
    let carried = AgentRepository::builder()
        .connection(transaction)
        .build()
        .by_ids(
            tenant,
            &links.iter().map(|link| link.agent_id).collect::<Vec<_>>(),
        )
        .await?;
    let binding = AgentSessionRepository::builder()
        .connection(transaction)
        .build()
        .binding(
            tenant,
            connection,
            session.unwrap_or(&connection.to_string()),
        )
        .await?;
    let selected = match agent_id {
        Some(id) => Some(require_stored_id(id).map_err(|_| NamedAgentError::NotFound)?),
        None => binding.map(|row| row.agent_id).or_else(|| {
            let active = links
                .iter()
                .filter(|link| link.ended_at.is_none())
                .collect::<Vec<_>>();
            (active.len() == 1).then(|| active[0].agent_id)
        }),
    };
    let Some(id) = selected else {
        return Ok(None);
    };
    let agent = carried
        .iter()
        .find(|row| row.id == id)
        .ok_or(NamedAgentError::NotFound)?;
    if agent.disconnected_at.is_some()
        || links
            .iter()
            .any(|link| link.agent_id == id && link.ended_at.is_some())
    {
        return Err(disconnected_refusal(transaction, tenant, connection, id)
            .await?
            .into());
    }
    Ok(Some(identity(agent)))
}

pub(crate) async fn verify_delivery_caller_in_transaction(
    context: SignInLockContext<'_>,
    transaction: &DatabaseTransaction,
    caller: &Caller,
    session: Option<&str>,
    selection: DeliveryAgentCheck<'_>,
) -> Result<VerifiedDeliveryCaller, NamedAgentError> {
    validate_session_key(session)?;
    let account_id = caller
        .account_id
        .as_deref()
        .ok_or(NamedAgentError::NotFound)?;
    let sign_in_id = caller
        .agent_sign_in_id
        .as_deref()
        .ok_or(CallerError::AgentRequired)?;
    let conn_id = require_stored_id(sign_in_id).map_err(|_| NamedAgentError::NotFound)?;
    let agent_caller = AgentCaller::builder()
        .tenant_id(caller.tenant_id.clone())
        .account_id(account_id)
        .person_id(caller.person_id.clone())
        .tenant_kind(caller.tenant_kind)
        .org_role(caller.org_role)
        .agent_sign_in_id(sign_in_id)
        .agent(caller.agent.clone())
        .channel(caller.channel)
        .build();
    let (live, _) =
        locked_graph_with_context(context, transaction, &agent_caller, AgentTenantLock::Write)
            .await?;
    let sign_in = live
        .into_iter()
        .find(|row| row.id == conn_id)
        .ok_or(NamedAgentError::NotFound)?;
    let now = unix_millis(context.clock.now()).map_err(anyhow::Error::from)?;
    if !holds_current_refresh(&sign_in, now)
        || sign_in.sponsor_person_id.to_string() != caller.person_id
    {
        return Err(NamedAgentError::NotFound);
    }
    let agent = verify_delivery_agent(transaction, caller, session, selection).await?;
    Ok(VerifiedDeliveryCaller {
        agent,
        posts: !is_personal_tool(&sign_in),
    })
}

pub(crate) async fn verify_delivery_agent(
    transaction: &DatabaseTransaction,
    caller: &Caller,
    session: Option<&str>,
    selection: DeliveryAgentCheck<'_>,
) -> Result<AgentIdentity, NamedAgentError> {
    let tenant = require_stored_id(&caller.tenant_id)?;
    let sign_in_id = caller
        .agent_sign_in_id
        .as_deref()
        .ok_or(CallerError::AgentRequired)?;
    let conn_id = require_stored_id(sign_in_id).map_err(|_| NamedAgentError::NotFound)?;
    let expected_id = caller
        .agent
        .as_ref()
        .map(|agent| agent.id.as_str())
        .ok_or(NamedAgentError::NotFound)?;
    match selection {
        DeliveryAgentCheck::Bound(requested) => {
            if requested != expected_id {
                return Err(NamedAgentError::NotFound);
            }
            let agent_uuid = require_stored_id(requested).map_err(|_| NamedAgentError::NotFound)?;
            let conn_key = conn_id.to_string();
            let binding = AgentSessionRepository::builder()
                .connection(transaction)
                .build()
                .binding(tenant, conn_id, session.unwrap_or(&conn_key))
                .await?;
            if binding.is_none_or(|row| row.agent_id != agent_uuid) {
                return Err(NamedAgentError::NotFound);
            }
            Ok(identity(
                &live_agent_in_connection(transaction, tenant, conn_id, agent_uuid).await?,
            ))
        }
        DeliveryAgentCheck::Explicit(requested) => {
            if requested != expected_id {
                return Err(NamedAgentError::NotFound);
            }
            let agent_uuid = require_stored_id(requested).map_err(|_| NamedAgentError::NotFound)?;
            Ok(identity(
                &live_agent_in_connection(transaction, tenant, conn_id, agent_uuid).await?,
            ))
        }
        DeliveryAgentCheck::Implicit => {
            let selected =
                selected_agent_in_transaction(transaction, tenant, conn_id, None, session)
                    .await?
                    .ok_or(NamedAgentError::NotFound)?;
            if selected.id != expected_id {
                return Err(NamedAgentError::NotFound);
            }
            Ok(selected)
        }
    }
}

pub async fn join_org(
    state: &AuthState,
    caller: &AgentCaller,
    input: JoinOrgInput,
    keyed: Option<KeyedWrite>,
) -> Result<NamedJoin, NamedAgentError> {
    validate_session_key(input.session.as_deref())?;
    let (name, inferred) = join_name(state, caller, (input.name, false, input.new_agent)).await?;
    let due = plugin_offer::suggestion_due(state, caller).await?;
    let session = input.session.clone();
    let input = NamedJoinInput::builder()
        .name(name)
        .join_code(String::new())
        .target_space(None)
        .rename_of(None)
        .new_agent(input.new_agent)
        .session(input.session)
        .mode(JoinMode::Org)
        .build();
    let (mut answer, org_role, _) = join_with_code(state, caller, (input, inferred), keyed).await?;
    if let Some(agent) = &answer.agent {
        lorebay_http::record_write_agent(Uuid::parse_str(&agent.id).ok());
    }
    if answer.join.as_deref() == Some("joined") {
        super::agent_session_start::attach_org_start(
            state,
            caller,
            org_role,
            session.as_deref(),
            &mut answer,
        )
        .await?;
    }
    answer.plugin_suggestion = plugin_offer::suggestion_for(state, &answer, due);
    Ok(answer)
}

pub fn join_org_key(
    caller: &Caller,
    input: &JoinOrgInput,
    key: IdempotencyKey,
    call: RouteCall,
    now: SystemTime,
) -> Result<KeyedWrite, NamedAgentError> {
    sign_in_key(caller, input, key, call, now)
}

pub async fn join_space(
    state: &AuthState,
    caller: &AgentCaller,
    input: JoinSpaceInput,
    keyed: Option<KeyedWrite>,
) -> Result<NamedJoin, NamedAgentError> {
    join_and_start(state, caller, input, (keyed, false)).await
}

/// `join_space`, whose session start tells of others' work where `news` asks for it.
pub(super) async fn join_and_start(
    state: &AuthState,
    caller: &AgentCaller,
    input: JoinSpaceInput,
    (keyed, news): (Option<KeyedWrite>, bool),
) -> Result<NamedJoin, NamedAgentError> {
    validate_session_key(input.session.as_deref())?;
    let session = input.session.clone();
    let (mut caller, input, start) = prepare_join_start(state, caller, input).await?;
    let codeless = input.mode == JoinMode::Codeless;
    let (mut answer, org_role, codeless_delivery) =
        join_with_code(state, &caller, (input, start.inferred), keyed)
            .await
            .map_err(|error| departure_error(error, start.notice.as_ref()))?;
    if let Some(agent) = &answer.agent {
        lorebay_http::record_write_agent(Uuid::parse_str(&agent.id).ok());
    }
    if let Some(agent) = &answer.agent
        && (codeless || start.established.as_ref().map(|a| &a.id) != Some(&agent.id))
    {
        record_named_call(state, &caller, agent, session.as_deref())
            .await
            .map_err(|error| departure_error(error, start.notice.as_ref()))?;
    }
    if let Some(delivery) = codeless_delivery {
        caller.org_role = org_role;
        finish_codeless_join(
            state,
            &caller,
            delivery,
            (session.as_deref(), news),
            &mut answer,
        )
        .await?;
        return Ok(answer);
    }
    let delivery = (session.as_deref(), news);
    attach_join_part5(state, &caller, org_role, delivery, &mut answer)
        .await
        .map_err(|error| departure_error(error, start.notice.as_ref()))?;
    answer.plugin_suggestion = plugin_offer::suggestion_for(state, &answer, start.suggestion_due);
    answer.notice = join_notice(&mut answer, start.notice);
    Ok(answer)
}

#[derive(Clone, Debug, Default, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct JoinStartContext {
    #[builder(default = None)]
    inferred: Option<AgentIdentity>,
    #[builder(default = None)]
    established: Option<AgentIdentity>,
    #[builder(default = None)]
    notice: Option<lorebay_core::ConsumedDeparture>,
    #[builder(default = None)]
    suggestion_due: Option<&'static str>,
}

async fn prepare_join_start(
    state: &AuthState,
    caller: &AgentCaller,
    input: JoinSpaceInput,
) -> Result<(AgentCaller, NamedJoinInput, JoinStartContext), NamedAgentError> {
    let JoinSpaceInput {
        name,
        join_code,
        target_space,
        rename_of,
        new_agent,
        session,
    } = input;
    let Some(join_code) = join_code else {
        let (target, name, code) = resolve_codeless_rename(
            state,
            caller,
            (rename_of.as_deref(), name, session.as_deref()),
        )
        .await?;
        let mut codeless_caller = caller.clone();
        codeless_caller.agent = Some(target);
        let input = NamedJoinInput::builder()
            .name(name)
            .join_code(code)
            .target_space(None)
            .rename_of(rename_of)
            .new_agent(false)
            .session(session)
            .mode(JoinMode::Codeless)
            .build();
        return Ok((codeless_caller, input, JoinStartContext::default()));
    };
    let (name, inferred) = join_name(state, caller, (name, rename_of.is_some(), new_agent)).await?;
    let (notice, established) = departure_for_join(
        state,
        caller,
        &name,
        rename_of.as_deref(),
        (inferred.as_ref(), session.as_deref()),
    )
    .await?;
    let input = NamedJoinInput::builder()
        .name(name)
        .join_code(join_code)
        .target_space(target_space)
        .rename_of(rename_of)
        .new_agent(new_agent)
        .session(session)
        .mode(JoinMode::Coded)
        .build();
    let suggestion_due = plugin_offer::suggestion_due(state, caller).await?;
    let context = JoinStartContext::builder()
        .inferred(inferred)
        .established(established)
        .notice(notice)
        .suggestion_due(suggestion_due)
        .build();
    Ok((caller.clone(), input, context))
}

/// The name a join gives, or the carried agent's where it gives none.
async fn join_name(
    state: &AuthState,
    caller: &AgentCaller,
    (name, renames, new_agent): (Option<String>, bool, bool),
) -> Result<(String, Option<AgentIdentity>), NamedAgentError> {
    let (name, inferred) = match name {
        Some(name) => (name, None),
        None if renames => {
            return Err(NamedAgentError::InvalidName(agent_only(
                "Send the new name with rename_of.",
            )));
        }
        None if new_agent => {
            return Err(NamedAgentError::InvalidName(agent_only(
                "Send the new agent's name with new_agent.",
            )));
        }
        None => {
            let agent = carried_join_agent(state, caller).await?;
            (agent.name.clone(), Some(agent))
        }
    };
    if inferred.is_none() {
        validate_agent_name_form(&name)
            .map_err(|error| NamedAgentError::InvalidName(agent_only(error.to_string())))?;
    }
    Ok((name, inferred))
}

pub(super) fn join_notice(
    answer: &mut NamedJoin,
    departure: Option<lorebay_core::ConsumedDeparture>,
) -> Option<String> {
    let sponsor_added = answer.notice.take();
    match (departure, sponsor_added) {
        (Some(departure), Some(added)) => Some(format!("{} {added}", departure.sentence)),
        (Some(departure), None) => Some(departure.sentence),
        (None, added) => added,
    }
}

async fn attach_join_part5(
    state: &AuthState,
    caller: &AgentCaller,
    org_role: Option<lorebay_core::OrgRole>,
    (session, news): (Option<&str>, bool),
    answer: &mut NamedJoin,
) -> Result<(), NamedAgentError> {
    if answer.join.as_deref() != Some("joined") {
        return Ok(());
    }
    let (Some(agent), Some(admission)) = (&answer.agent, &answer.admission) else {
        return Ok(());
    };
    let mut start_caller = caller.clone();
    start_caller.org_role = org_role;
    start_caller.agent = Some(agent.clone());
    let mut library_caller = VerifiedCaller::Agent(start_caller).library_caller();
    library_caller.agent_session_key = session.map(str::to_owned);
    let delivery = deliver_join_session(
        &state.library,
        &library_caller,
        CallTarget::Space(&admission.space_id),
        DeliveryRequest::builder()
            .mode(DeliveryMode::Direct)
            .selection(DeliveryAgentSource::Explicit(agent.id.clone()))
            .session(session.map(str::to_owned))
            .news(news)
            .build(),
    )
    .await?;
    if let Some(SessionDelivery::Start(start)) = delivery {
        apply_join_session_start(answer, *start);
    }
    Ok(())
}

fn apply_join_session_start(answer: &mut NamedJoin, start: SessionStart) {
    answer.namespace = Some(start.namespace);
    answer.language = Some(start.language);
    answer.sponsor = Some(start.sponsor);
    answer.binding = Some(start.binding);
    answer.spaces = Some(start.spaces);
    answer.pending = Some(start.pending);
    answer.tasks = Some(start.tasks);
    answer.more = Some(start.more);
    answer.other_agent_tasks = start.other_agent_tasks;
    answer.waiting = Some(start.waiting);
    answer.space = Some(start.space);
    answer.space_id = Some(start.space_id);
    answer.space_instruction = Some(start.space_instruction);
    answer.rules = Some(start.rules);
    answer.personal_context = start.personal_context;
    answer.map = Some(start.map);
    answer.news = start.news;
    answer.text = Some(start.text);
}

async fn carried_join_agent(
    state: &AuthState,
    caller: &AgentCaller,
) -> Result<AgentIdentity, NamedAgentError> {
    let tenant = require_stored_id(&caller.tenant_id)?;
    let connection = require_stored_id(&caller.agent_sign_in_id)?;
    let transaction = lorebay_database::begin_read(state.database.connection()).await?;
    let carried = carried_agents(&transaction, tenant, connection).await?;
    transaction.commit().await?;
    sole_carried_agent(&carried).map(identity)
}

fn sole_carried_agent(carried: &[agent::Model]) -> Result<&agent::Model, NamedAgentError> {
    match carried {
        [agent] => Ok(agent),
        [] => Err(NamedAgentError::NotNamed(agent_only(
            "Choose a name for your agent and join again with that name.",
        ))),
        agents => Err(NamedAgentError::NotNamed(agent_only(format!(
            "This tool is connected as {}; say which one you are.",
            carried_name_list(agents)
        )))),
    }
}

fn carried_name_list(carried: &[agent::Model]) -> String {
    let names = carried
        .iter()
        .map(|agent| agent.name.clone())
        .collect::<Vec<_>>();
    and_list(&names)
}

pub(super) fn departure_error(
    error: NamedAgentError,
    notice: Option<&lorebay_core::ConsumedDeparture>,
) -> NamedAgentError {
    match notice {
        Some(notice) => NamedAgentError::Departure {
            sentence: notice.sentence.clone(),
            source: Box::new(error),
        },
        None => error,
    }
}

async fn join_with_code(
    state: &AuthState,
    caller: &AgentCaller,
    (mut input, mut inferred): (NamedJoinInput, Option<AgentIdentity>),
    keyed: Option<KeyedWrite>,
) -> Result<
    (
        NamedJoin,
        Option<lorebay_core::OrgRole>,
        Option<CodelessDelivery>,
    ),
    NamedAgentError,
> {
    loop {
        let attempt = lorebay_core::retry_stale_plan(
            state.library.settings().core.write_tries,
            || {
                Box::pin(try_join_with_code(
                    state,
                    caller,
                    (input.clone(), inferred.as_ref()),
                    keyed.as_ref(),
                ))
            },
            |error| {
                matches!(
                    error,
                    NamedAgentError::Membership(lorebay_core::AgentMembershipError::Space(
                        lorebay_core::SpaceAccessError::StalePlan
                    ))
                )
            },
        )
        .await;
        let attempt = match attempt {
            Ok(attempt) => attempt,
            Err(error) => {
                let tenant = (caller.tenant_id.as_str(), caller.tenant_kind);
                return Err(name_org_in_refusal(state, tenant, error).await?);
            }
        };
        match attempt {
            JoinExecution::Completed(answer, role, codeless) => {
                return Ok((present_join(state, answer.into_result()?)?, role, codeless));
            }
            JoinExecution::RefreshName(refreshed) => {
                if let Some(agent) = inferred.as_mut() {
                    agent.name.clone_from(&refreshed.name);
                }
                input = refreshed;
            }
        }
    }
}

async fn try_join_with_code(
    state: &AuthState,
    caller: &AgentCaller,
    (input, inferred): (NamedJoinInput, Option<&AgentIdentity>),
    keyed: Option<&KeyedWrite>,
) -> Result<JoinExecution, NamedAgentError> {
    let transaction = state.database.begin_write().await?;
    let mut space_caller = VerifiedCaller::Agent(caller.clone()).library_caller();
    if let Some(agent) = inferred {
        space_caller.agent = Some(agent.clone());
    } else if space_caller.agent.is_none() {
        space_caller.agent = resolve_connection_named_agent(
            &transaction,
            caller,
            &input.name,
            input.rename_of.as_deref(),
        )
        .await?
        .as_ref()
        .map(identity);
    }
    let space = if input.mode == JoinMode::Org {
        String::new()
    } else {
        let resolved =
            join_space_for_sponsor(state, &transaction, (caller, &space_caller), &input).await?;
        lorebay_http::record_write_target(Uuid::parse_str(&resolved).ok());
        resolved
    };
    if input
        .target_space
        .as_ref()
        .is_some_and(|target| *target != space)
    {
        return Err(NamedAgentError::NotFound);
    }
    let outcome = state
        .library
        .run_write_in_transaction(&transaction, async |write| {
            run_join(write, state, caller, (&space, input, inferred), keyed).await
        })
        .await;
    let outcome = match outcome {
        Ok(outcome) => outcome,
        Err(error) => {
            transaction.rollback().await?;
            return Err(error);
        }
    };
    match &outcome.value {
        JoinExecution::Completed(..) => {
            state
                .library
                .finish_write_with_erasures(
                    transaction,
                    &outcome.records,
                    &outcome.erasure_records,
                    outcome.rate_limit_reservation,
                )
                .await?;
        }
        JoinExecution::RefreshName(_) => transaction.rollback().await?,
    }
    Ok(outcome.value)
}

pub fn join_space_key(
    caller: &Caller,
    input: &JoinSpaceInput,
    key: IdempotencyKey,
    call: RouteCall,
    received_at: SystemTime,
) -> Result<KeyedWrite, NamedAgentError> {
    sign_in_key(caller, input, key, call, received_at)
}

/// The key of a create that names its agent: the sign-in's, as the agent may not exist yet.
pub fn named_space_key(
    caller: &Caller,
    request: &impl Serialize,
    key: IdempotencyKey,
    call: RouteCall,
    received_at: SystemTime,
) -> Result<KeyedWrite, NamedAgentError> {
    sign_in_key(caller, request, key, call, received_at)
}

fn sign_in_key(
    caller: &Caller,
    request: &impl Serialize,
    key: IdempotencyKey,
    call: RouteCall,
    received_at: SystemTime,
) -> Result<KeyedWrite, NamedAgentError> {
    let connection = caller
        .agent_sign_in_id
        .as_deref()
        .ok_or(CallerError::AgentRequired)?;
    build_keyed_write(
        IdempotencyCaller::SignIn(require_stored_id(connection)?),
        request,
        key,
        call,
        received_at,
    )
    .map_err(Into::into)
}

pub fn create_space_key(
    caller: &Caller,
    request: &impl Serialize,
    key: IdempotencyKey,
    call: RouteCall,
    received_at: SystemTime,
) -> Result<KeyedWrite, NamedAgentError> {
    build_keyed_write(
        IdempotencyCaller::Agent(require_stored_id(caller.agent()?)?),
        request,
        key,
        call,
        received_at,
    )
    .map_err(Into::into)
}

pub(crate) fn disconnect_sign_in_key(
    state: &AuthState,
    caller: &VerifiedCaller,
    (tenant_id, sign_in_id): (&str, &str),
    request: &impl Serialize,
    key: IdempotencyKey,
) -> Result<KeyedWrite, NamedAgentError> {
    let person = caller
        .person()
        .map_err(|_| NamedAgentError::SponsorRequired)?;
    let object_id = stored_id(sign_in_id).ok_or(NamedAgentError::NotFound)?;
    let call = RouteCall::builder()
        .method("POST")
        .route("/v1/namespaces/{namespace}/sign-ins/{sign_in}/disconnect")
        .tenant_id(Some(require_stored_id(tenant_id)?))
        .object_ids(vec![object_id])
        .build();
    build_keyed_write(
        IdempotencyCaller::Account(require_stored_id(&person.account_id)?),
        request,
        key,
        call,
        state.clock.now(),
    )
    .map_err(Into::into)
}

pub(crate) fn build_keyed_write(
    caller: IdempotencyCaller,
    request: &impl Serialize,
    key: IdempotencyKey,
    call: RouteCall,
    received_at: SystemTime,
) -> Result<KeyedWrite, anyhow::Error> {
    let digest = RequestDigest::of(&call, request)?;
    Ok(KeyedWrite::builder()
        .caller(caller)
        .key(key)
        .call(call)
        .digest(digest)
        .received_at(received_at)
        .build())
}

enum RoleRefreshStep {
    Failed(NamedAgentError),
    RefreshRole(Option<lorebay_core::OrgRole>),
}

// A create's record keeps which answer it was, so a repeat of its key says the same.
const CREATED_SPACE_STATUS: u16 = 200;
const EXISTING_SPACE_STATUS: u16 = 208;

/// Outcome of a space creation that may first need browser consent to continue as an existing agent.
#[derive(Debug)]
pub enum CreateSpaceOutcome {
    Created {
        space: Box<CreatedAgentSpace>,
        caller: Box<Caller>,
        notice: Option<String>,
    },
    Waiting(Box<NamedJoin>),
}

#[derive(Clone, Copy)]
enum SpaceAnswer {
    Created,
    Existing,
}

enum CreateSpaceAttempt {
    Created(Box<(CreatedAgentSpace, Caller)>),
    Repeated(Box<(Uuid, Caller, SpaceAnswer)>),
    Waiting(Box<NamedJoin>),
}

impl CreateSpaceAttempt {
    fn repeated(space_id: Uuid, caller: Caller, answer: SpaceAnswer) -> Self {
        Self::Repeated(Box::new((space_id, caller, answer)))
    }
}

impl SpaceAnswer {
    fn of(outcome: &RecordedOutcome) -> Self {
        if outcome.status == EXISTING_SPACE_STATUS {
            Self::Existing
        } else {
            Self::Created
        }
    }

    fn status(self) -> u16 {
        match self {
            Self::Created => CREATED_SPACE_STATUS,
            Self::Existing => EXISTING_SPACE_STATUS,
        }
    }
}

impl From<anyhow::Error> for RoleRefreshStep {
    fn from(error: anyhow::Error) -> Self {
        Self::Failed(error.into())
    }
}

impl From<DbErr> for RoleRefreshStep {
    fn from(error: DbErr) -> Self {
        Self::Failed(error.into())
    }
}

impl From<CallerError> for RoleRefreshStep {
    fn from(error: CallerError) -> Self {
        Self::Failed(error.into())
    }
}

impl From<SpaceError> for RoleRefreshStep {
    fn from(error: SpaceError) -> Self {
        Self::Failed(error.into())
    }
}

impl From<NamedAgentError> for RoleRefreshStep {
    fn from(error: NamedAgentError) -> Self {
        Self::Failed(error)
    }
}

impl From<IdempotencyError> for RoleRefreshStep {
    fn from(error: IdempotencyError) -> Self {
        Self::Failed(error.into())
    }
}

async fn finish_role_refresh_attempt<T>(
    state: &AuthState,
    transaction: DatabaseTransaction,
    attempt: Result<lorebay_core::WriteOutcome<T>, RoleRefreshStep>,
    rollback_context: &str,
) -> Result<Result<T, Option<lorebay_core::OrgRole>>, NamedAgentError> {
    match attempt {
        Ok(outcome) => {
            state
                .library
                .finish_write_with_erasures(
                    transaction,
                    &outcome.records,
                    &outcome.erasure_records,
                    outcome.rate_limit_reservation,
                )
                .await?;
            Ok(Ok(outcome.value))
        }
        Err(RoleRefreshStep::RefreshRole(role)) => {
            transaction.rollback().await?;
            Ok(Err(role))
        }
        Err(RoleRefreshStep::Failed(error)) => {
            if let Err(cause) = transaction.rollback().await {
                tracing::error!(%cause, "{rollback_context}");
            }
            Err(error)
        }
    }
}

/// Creates a space and admits the named agent after locking and re-verifying the agent connection.
///
/// Where the person has a space of this name with the agent in it, answers that one.
pub async fn create_space_for_agent(
    state: &AuthState,
    caller: &Caller,
    input: NewSpace,
    keyed: Option<KeyedWrite>,
) -> Result<(CreatedAgentSpace, Caller), NamedAgentError> {
    let agent_id = caller.agent()?.to_owned();
    check_create_target(state, caller, &input)?;
    let (_, mut agent_caller) = discover_agent_caller(state, caller).await?;
    let mut current_caller = caller.clone();
    loop {
        match try_create_space_for_agent(
            state,
            (&current_caller, &agent_caller, &agent_id),
            input.clone(),
            keyed.as_ref(),
        )
        .await?
        {
            Ok(attempt) => return finish_created_space(state, attempt).await,
            Err(role) => {
                current_caller.org_role = role;
                agent_caller.org_role = role;
            }
        }
    }
}

/// Creates a space for a sign-in that omits `agent_name`, atomically using its selected or sole
/// carried agent, or picking a default name when it carries none.
pub async fn create_space_without_agent_name(
    state: &AuthState,
    caller: &Caller,
    input: NewSpace,
    keyed: Option<KeyedWrite>,
) -> Result<CreateSpaceOutcome, NamedAgentError> {
    check_create_target(state, caller, &input)?;
    let (_, connection) = discover_agent_caller(state, caller).await?;
    create_with_departure(state, (caller, connection, None), input, keyed).await
}

/// Creates a space for a sign-in that names its agent.
///
/// A sign-in with no agent is named `agent_name`, and the space created and joined, in one write.
/// When the name belongs to another sign-in of the same tool, creates nothing and returns a
/// consent link to continue as that agent. Carries the creator's departure notice on a success or refusal.
pub async fn create_space_as_named(
    state: &AuthState,
    caller: &Caller,
    agent_name: &str,
    input: NewSpace,
    keyed: Option<KeyedWrite>,
) -> Result<CreateSpaceOutcome, NamedAgentError> {
    check_create_target(state, caller, &input)?;
    validate_agent_name_form(agent_name)
        .map_err(|error| NamedAgentError::InvalidName(agent_only(error.to_string())))?;
    let (_, connection) = discover_agent_caller(state, caller).await?;
    create_with_departure(state, (caller, connection, Some(agent_name)), input, keyed).await
}

async fn create_with_departure(
    state: &AuthState,
    (caller, connection, name): (&Caller, AgentCaller, Option<&str>),
    input: NewSpace,
    keyed: Option<KeyedWrite>,
) -> Result<CreateSpaceOutcome, NamedAgentError> {
    let notice = read_creator_departure(state, (caller, &connection), name).await?;
    let outcome = create_for_sign_in(state, (caller, connection, name), input, keyed)
        .await
        .map_err(|error| departure_error(error, notice.as_ref()))?;
    Ok(match outcome {
        CreateSpaceOutcome::Created { space, caller, .. } => {
            lorebay_http::record_write_agent(
                caller
                    .agent
                    .as_ref()
                    .and_then(|agent| Uuid::parse_str(&agent.id).ok()),
            );
            CreateSpaceOutcome::Created {
                space,
                caller,
                notice: notice.map(|notice| notice.sentence),
            }
        }
        CreateSpaceOutcome::Waiting(waiting) => CreateSpaceOutcome::Waiting(waiting),
    })
}

/// Reads the creator's notice before admitting it clears the notice.
async fn read_creator_departure(
    state: &AuthState,
    (caller, connection): (&Caller, &AgentCaller),
    name: Option<&str>,
) -> Result<Option<lorebay_core::ConsumedDeparture>, NamedAgentError> {
    let selected_id = caller
        .agent
        .as_ref()
        .map(|selected| require_stored_id(&selected.id))
        .transpose()?;
    let carried = read_carried_agents(state, connection).await?;
    let creator = match (name, selected_id) {
        (None, Some(id)) => carried.iter().find(|row| row.id == id),
        _ => carried_creator(&carried, name),
    };
    let Some(creator) = creator.filter(|row| selected_id.is_none_or(|id| id == row.id)) else {
        return Ok(None);
    };
    let mut selected = caller.clone();
    selected.agent = Some(identity(creator));
    if name.is_some() && selected_id.is_none() {
        lorebay_core::record_agent_call(&state.library, &selected).await?;
    }
    Ok(lorebay_core::read_departure_notice(&state.library, &selected).await?)
}

async fn read_carried_agents(
    state: &AuthState,
    connection: &AgentCaller,
) -> Result<Vec<agent::Model>, NamedAgentError> {
    let transaction = lorebay_database::begin_read(state.database.connection()).await?;
    let carried = live_carried_agents(&transaction, connection).await?;
    transaction.commit().await?;
    Ok(carried)
}

async fn create_for_sign_in(
    state: &AuthState,
    (caller, mut connection, agent_name): (&Caller, AgentCaller, Option<&str>),
    input: NewSpace,
    keyed: Option<KeyedWrite>,
) -> Result<CreateSpaceOutcome, NamedAgentError> {
    let mut current_caller = caller.clone();
    loop {
        match try_create_space_as_named(
            state,
            (&current_caller, &connection, agent_name),
            input.clone(),
            keyed.as_ref(),
        )
        .await?
        {
            Ok(CreateSpaceAttempt::Waiting(waiting)) => {
                return Ok(CreateSpaceOutcome::Waiting(Box::new(present_join(
                    state, *waiting,
                )?)));
            }
            Ok(attempt) => {
                let (space, fresh_caller) = finish_created_space(state, attempt).await?;
                if let Some(ref agent) = fresh_caller.agent {
                    let session = fresh_caller.agent_session_key.as_deref();
                    record_named_call(state, &connection, agent, session).await?;
                }
                return Ok(CreateSpaceOutcome::Created {
                    space: Box::new(space),
                    caller: Box::new(fresh_caller),
                    notice: None,
                });
            }
            Err(role) => {
                current_caller.org_role = role;
                connection.org_role = role;
            }
        }
    }
}

fn check_create_target(
    state: &AuthState,
    caller: &Caller,
    input: &NewSpace,
) -> Result<(), NamedAgentError> {
    if caller.tenant_kind == lorebay_core::TenantKind::Personal
        && !state
            .library
            .settings()
            .released
            .contains(lorebay_core::PERSONAL_SPACES_SURFACE)
    {
        return Err(SpaceError::FeatureUnsupported.into());
    }
    input
        .resolved_visibility(caller.tenant_kind)
        .map_err(SpaceError::from)?;
    Ok(())
}

async fn finish_created_space(
    state: &AuthState,
    attempt: CreateSpaceAttempt,
) -> Result<(CreatedAgentSpace, Caller), NamedAgentError> {
    match attempt {
        CreateSpaceAttempt::Created(created) => Ok(*created),
        CreateSpaceAttempt::Repeated(repeated) => {
            let (space_id, fresh_caller, answer) = *repeated;
            replay_created_space(state, fresh_caller, space_id, answer).await
        }
        CreateSpaceAttempt::Waiting(_) => Err(NamedAgentError::Internal(anyhow::anyhow!(
            "unexpected waiting hand-off in finish_created_space"
        ))),
    }
}

async fn replay_created_space(
    state: &AuthState,
    fresh_caller: Caller,
    space_id: Uuid,
    answer: SpaceAnswer,
) -> Result<(CreatedAgentSpace, Caller), NamedAgentError> {
    let space = read_space(&state.library, &fresh_caller, &space_id.to_string()).await?;
    Ok((
        CreatedAgentSpace {
            address: space_address(
                &state.library.settings().web_base,
                &space.namespace.slug,
                &space.slug,
            ),
            space,
            existing: matches!(answer, SpaceAnswer::Existing),
            first_agent: false,
        },
        fresh_caller,
    ))
}

async fn locked_sign_ins(
    state: &AuthState,
    transaction: &DatabaseTransaction,
    (current_caller, agent_caller): (&Caller, &AgentCaller),
) -> Result<Vec<agent_sign_in::Model>, RoleRefreshStep> {
    let (rows, fresh_role) = locked_graph(
        state,
        transaction,
        agent_caller,
        AgentTenantLock::PersonChange,
    )
    .await?;
    if fresh_role != current_caller.org_role {
        return Err(RoleRefreshStep::RefreshRole(fresh_role));
    }
    Ok(rows)
}

async fn verify_locked_agent_caller(
    state: &AuthState,
    transaction: &DatabaseTransaction,
    (current_caller, agent_caller, agent_id): (&Caller, &AgentCaller, &str),
) -> Result<Caller, RoleRefreshStep> {
    locked_sign_ins(state, transaction, (current_caller, agent_caller)).await?;
    let refreshed = locked_live_agent(transaction, agent_caller, agent_id).await?;
    Ok(acting_as(current_caller, &refreshed))
}

fn acting_as(caller: &Caller, agent: &agent::Model) -> Caller {
    Caller {
        agent: Some(identity(agent)),
        ..caller.clone()
    }
}

/// Asks the server as the person, then claims the create's key.
async fn claim_create(
    write: &mut Write<'_>,
    caller: &Caller,
    keyed: Option<&KeyedWrite>,
) -> Result<(Option<FreshRun>, Option<RecordedOutcome>), RoleRefreshStep> {
    let sponsor = Caller {
        agent: None,
        agent_sign_in_id: None,
        ..caller.clone()
    };
    write
        .ask_caller_policy(&sponsor, WriteOperation::CreateSpace)
        .await??;
    Ok(match keyed {
        Some(keyed) => match claim_write(write.transaction(), keyed).await? {
            Claim::Fresh(run) => (Some(run), None),
            Claim::Recorded(outcome) => (None, Some(outcome)),
        },
        None => (None, None),
    })
}

async fn record_create(
    transaction: &DatabaseTransaction,
    run: Option<FreshRun>,
    answer: SpaceAnswer,
    result_ids: Vec<Uuid>,
) -> Result<(), IdempotencyError> {
    let Some(run) = run else {
        return Ok(());
    };
    let outcome = RecordedOutcome {
        status: answer.status(),
        result_ids,
        erasure_entry_id: None,
    };
    run.record(transaction, &outcome).await
}

async fn try_create_space_for_agent(
    state: &AuthState,
    who: (&Caller, &AgentCaller, &str),
    input: NewSpace,
    keyed: Option<&KeyedWrite>,
) -> Result<Result<CreateSpaceAttempt, Option<lorebay_core::OrgRole>>, NamedAgentError> {
    let transaction = state.database.begin_write().await?;
    let attempt = state
        .library
        .run_write_in_transaction(&transaction, async |write| {
            run_create_space(write, state, who, input, keyed).await
        })
        .await;
    finish_role_refresh_attempt(
        state,
        transaction,
        attempt,
        "agent space create rollback failed",
    )
    .await
}

async fn run_create_space(
    write: &mut Write<'_>,
    state: &AuthState,
    (current_caller, agent_caller, agent_id): (&Caller, &AgentCaller, &str),
    input: NewSpace,
    keyed: Option<&KeyedWrite>,
) -> Result<CreateSpaceAttempt, RoleRefreshStep> {
    let (run, recorded) = claim_create(write, current_caller, keyed).await?;
    let fresh_caller = verify_locked_agent_caller(
        state,
        write.transaction(),
        (current_caller, agent_caller, agent_id),
    )
    .await?;
    lorebay_http::record_write_agent(Uuid::parse_str(agent_id).ok());
    if let Some(outcome) = recorded {
        let space_id = outcome
            .result_ids
            .first()
            .copied()
            .ok_or(NamedAgentError::NotFound)?;
        write.finish_without_record();
        lorebay_http::mark_write_replayed();
        let answer = SpaceAnswer::of(&outcome);
        return Ok(CreateSpaceAttempt::repeated(space_id, fresh_caller, answer));
    }
    let found = own_space_named(write.transaction(), &fresh_caller, input.name()).await?;
    if let Some(space_id) = found {
        let records = (run, vec![space_id]);
        return answer_existing(write, fresh_caller, space_id, records).await;
    }
    let existing = carried_agent_row(write.transaction(), &fresh_caller).await?;
    let new_agent = agent_counts_as_new(
        write.transaction(),
        &fresh_caller.tenant_id,
        existing.as_ref(),
    )
    .await?;
    let space = create_space_for_agent_in(write, &fresh_caller, input, new_agent).await?;
    if let Some(agent) = existing.as_ref() {
        let now = unix_millis(state.clock.now()).map_err(anyhow::Error::from)?;
        reactivate_named_agent(write.transaction(), agent, now).await?;
    }
    let ids = vec![require_stored_id(&space.space.id)?];
    record_create(write.transaction(), run, SpaceAnswer::Created, ids).await?;
    Ok(CreateSpaceAttempt::Created(Box::new((space, fresh_caller))))
}

async fn try_create_space_as_named(
    state: &AuthState,
    who: (&Caller, &AgentCaller, Option<&str>),
    input: NewSpace,
    keyed: Option<&KeyedWrite>,
) -> Result<Result<CreateSpaceAttempt, Option<lorebay_core::OrgRole>>, NamedAgentError> {
    let transaction = state.database.begin_write().await?;
    let attempt = state
        .library
        .run_write_in_transaction(&transaction, async |write| {
            run_named_create(write, state, who, input, keyed).await
        })
        .await;
    finish_role_refresh_attempt(
        state,
        transaction,
        attempt,
        "named space create rollback failed",
    )
    .await
}

async fn run_named_create(
    write: &mut Write<'_>,
    state: &AuthState,
    (current_caller, connection, name): (&Caller, &AgentCaller, Option<&str>),
    input: NewSpace,
    keyed: Option<&KeyedWrite>,
) -> Result<CreateSpaceAttempt, RoleRefreshStep> {
    let (run, recorded) = claim_create(write, current_caller, keyed).await?;
    let rows = locked_sign_ins(state, write.transaction(), (current_caller, connection)).await?;
    let carried = live_carried_agents(write.transaction(), connection).await?;
    if let Some(name) = name {
        check_same_agent(current_caller, (&carried, name))?;
    }
    if let Some(outcome) = recorded {
        return replay_named_create(write, (current_caller, connection), &outcome).await;
    }
    let creator = match (name, &current_caller.agent) {
        (None, Some(selected)) => {
            Some(locked_live_agent(write.transaction(), connection, &selected.id).await?)
        }
        _ => select_creator(&carried, name)?.cloned(),
    };
    if let Some(agent) = creator.as_ref() {
        lorebay_http::record_write_agent(Some(agent.id));
        let acting = acting_as(current_caller, agent);
        let found = own_space_named(write.transaction(), &acting, input.name()).await?;
        if let Some(space_id) = found {
            let records = (run, vec![space_id, agent.id]);
            return answer_existing(write, acting, space_id, records).await;
        }
    }
    // The Entitlements and the person's lock come before the agent's row, which refers to the person.
    let begun = lorebay_core::begin_agent_space(write, current_caller, input).await?;
    let now = unix_millis(state.clock.now()).map_err(anyhow::Error::from)?;
    let (agent, new_agent) = match resolve_named_creator(
        state,
        write.transaction(),
        (connection, &rows, creator),
        (name, now),
    )
    .await?
    {
        FirstAgent::Ready(agent, new_agent) => (agent, new_agent),
        FirstAgent::Waiting(existing) => {
            return create_space_hand_off(write, connection, (&existing, now), state, run).await;
        }
    };
    let fresh_caller = acting_as(current_caller, &agent);
    let (first, _) = confirm_connection_link(write.transaction(), connection, &agent, now).await?;
    let mut space =
        lorebay_core::create_begun_agent_space(write, &fresh_caller, begun, new_agent).await?;
    reactivate_named_agent(write.transaction(), &agent, now).await?;
    space.first_agent = first;
    lorebay_core::open_session_cursor(write, &fresh_caller).await?;
    if first {
        super::agent_notices::new_connection(write, connection, &agent, now).await?;
    }
    let ids = vec![require_stored_id(&space.space.id)?, agent.id];
    record_create(write.transaction(), run, SpaceAnswer::Created, ids).await?;
    Ok(CreateSpaceAttempt::Created(Box::new((space, fresh_caller))))
}

async fn resolve_named_creator(
    state: &AuthState,
    transaction: &DatabaseTransaction,
    (connection, rows, creator): (&AgentCaller, &[agent_sign_in::Model], Option<agent::Model>),
    (name, now): (Option<&str>, i64),
) -> Result<FirstAgent, NamedAgentError> {
    if let Some(agent) = creator {
        let new_agent =
            agent_counts_as_new(transaction, &connection.tenant_id, Some(&agent)).await?;
        return Ok(FirstAgent::Ready(agent, new_agent));
    }
    let name_limit = state.library.settings().core.texts.name;
    match name {
        Some(name) => {
            name_first_agent(transaction, connection, rows, (name, now), name_limit).await
        }
        None => name_default_agent(state, transaction, connection, rows, now).await,
    }
}

/// The answer a named create's key recorded: the space, as the agent that made it.
async fn replay_named_create(
    write: &mut Write<'_>,
    (current_caller, connection): (&Caller, &AgentCaller),
    outcome: &RecordedOutcome,
) -> Result<CreateSpaceAttempt, RoleRefreshStep> {
    let [space_id, agent_id] = outcome.result_ids[..] else {
        return Err(NamedAgentError::NotFound.into());
    };
    if let Some(selected) = &current_caller.agent
        && selected.id != agent_id.to_string()
    {
        return Err(IdempotencyError::KeyReused.into());
    }
    let agent_id = agent_id.to_string();
    let agent = locked_live_agent(write.transaction(), connection, &agent_id).await?;
    lorebay_http::record_write_agent(Some(agent.id));
    write.finish_without_record();
    lorebay_http::mark_write_replayed();
    let fresh_caller = acting_as(current_caller, &agent);
    let answer = SpaceAnswer::of(outcome);
    Ok(CreateSpaceAttempt::repeated(space_id, fresh_caller, answer))
}

async fn create_space_hand_off(
    write: &mut Write<'_>,
    connection: &AgentCaller,
    (existing, now): (&agent::Model, i64),
    state: &AuthState,
    run: Option<FreshRun>,
) -> Result<CreateSpaceAttempt, RoleRefreshStep> {
    let tries = state.library.settings().core.short_link_tries;
    let token = insert_or_reuse_hand_off(
        (write.transaction(), tries),
        connection,
        (Some(existing.id), &existing.name, "second_sign_in"),
        None,
        (now, state.settings.step),
    )
    .await?;
    // Don't pin the key to a temporary link: repeats reuse/renew it, then record the real space.
    if let Some(run) = run {
        run.release(write.transaction()).await?;
    }
    write.finish_without_record();
    let answer = waiting_second_sign_in(
        write.transaction(),
        connection,
        (&existing.name, token),
        SecondSignInSource::Create,
    )
    .await?;
    Ok(CreateSpaceAttempt::Waiting(Box::new(answer)))
}

/// Answers the space the person already has, writing only the key's record.
async fn answer_existing(
    write: &mut Write<'_>,
    caller: Caller,
    space_id: Uuid,
    (run, result_ids): (Option<FreshRun>, Vec<Uuid>),
) -> Result<CreateSpaceAttempt, RoleRefreshStep> {
    let Some(ref agent) = caller.agent else {
        return Err(CallerError::AgentNotNamed.into());
    };
    // The server is asked what a join would be, so a refused agent leaves no record.
    let space = space_id.to_string();
    let allowance = write
        .begin_agent_join_repeat(&caller, &space, &agent.name, false)
        .await?;
    write.finish_without_record();
    if let Allowance::Refused(refusal) = allowance {
        return Err(CallerError::Refused(refusal).into());
    }
    let answer = SpaceAnswer::Existing;
    record_create(write.transaction(), run, answer, result_ids).await?;
    Ok(CreateSpaceAttempt::repeated(space_id, caller, answer))
}

/// An `agent_id`, which selected the caller's agent, and an `agent_name` must name one agent.
fn check_same_agent(
    caller: &Caller,
    (carried, name): (&[agent::Model], &str),
) -> Result<(), NamedAgentError> {
    let Some(selected) = &caller.agent else {
        return Ok(());
    };
    let named = carried_creator(carried, Some(name)).ok_or(NamedAgentError::NotFound)?;
    if named.id.to_string() == selected.id {
        Ok(())
    } else {
        Err(NamedAgentError::AgentsDisagree)
    }
}

async fn live_carried_agents(
    transaction: &DatabaseTransaction,
    connection: &AgentCaller,
) -> Result<Vec<agent::Model>, NamedAgentError> {
    let tenant = require_stored_id(&connection.tenant_id)?;
    let sign_in = require_stored_id(&connection.agent_sign_in_id)?;
    let mut carried = carried_agents(transaction, tenant, sign_in).await?;
    carried.retain(|agent| agent.disconnected_at.is_none());
    Ok(carried)
}

fn select_creator<'a>(
    carried: &'a [agent::Model],
    name: Option<&str>,
) -> Result<Option<&'a agent::Model>, NamedAgentError> {
    let creator = carried_creator(carried, name);
    if creator.is_none() && !carried.is_empty() {
        return Err(no_creator(carried, name));
    }
    Ok(creator)
}

/// The carried agent a create acts as: the one of exactly this name, or the only one.
fn carried_creator<'a>(
    carried: &'a [agent::Model],
    name: Option<&str>,
) -> Option<&'a agent::Model> {
    match (name, carried) {
        (Some(name), agents) => agents.iter().find(|agent| agent.name == name),
        (None, [agent]) => Some(agent),
        (None, _) => None,
    }
}

fn no_creator(carried: &[agent::Model], name: Option<&str>) -> NamedAgentError {
    match (name, carried) {
        (None, []) => NamedAgentError::NotNamed(agent_only(
            "Choose a name for yourself, such as the name your person calls you, and create the space again with it as agent_name.",
        )),
        (None, agents) => NamedAgentError::NotNamed(agent_only(format!(
            "This tool has several agents here: {}. Create the space again with your own as agent_name.",
            carried_name_list(agents)
        ))),
        (Some(_), [agent]) => NamedAgentError::SignInHasAgent(agent_only(format!(
            "You are already {} here. Create the space again without agent_name.",
            agent.name
        ))),
        (Some(_), agents) => NamedAgentError::SignInHasAgent(agent_only(format!(
            "This tool already has agents here: {}. Create the space again with one of those names as agent_name.",
            carried_name_list(agents)
        ))),
    }
}

enum FirstAgent {
    Ready(agent::Model, bool),
    Waiting(agent::Model),
}

/// Picks the tool's name or a localized default name for a sign-in that omits `agent_name`.
async fn name_default_agent(
    state: &AuthState,
    transaction: &DatabaseTransaction,
    connection: &AgentCaller,
    rows: &[agent_sign_in::Model],
    now: i64,
) -> Result<FirstAgent, NamedAgentError> {
    let tenant = require_stored_id(&connection.tenant_id)?;
    let sponsor = require_stored_id(&connection.person_id)?;
    let account = require_stored_id(&connection.account_id)?;
    let sign_in = rows
        .iter()
        .find(|row| row.id.to_string() == connection.agent_sign_in_id)
        .ok_or(NamedAgentError::NotFound)?;
    let language = crate::account_languages_in(transaction, &[account])
        .await?
        .get(&account)
        .copied()
        .unwrap_or_default();
    let locale = state.library.settings().catalogs.pick(&language);
    let fallback = message!(messages, "auth-default-agent-name")
        .render(&locale)
        .unwrap_or_else(|| "Agent".to_owned());
    let other_vendor_agents: HashMap<String, agent::Model> = AgentRepository::builder()
        .connection(transaction)
        .build()
        .in_sponsor(tenant, sponsor)
        .await?
        .into_iter()
        .filter(|agent| !same_vendor(agent, sign_in))
        .map(|agent| (agent.name_key.clone(), agent))
        .collect();
    let other_vendor_keys: HashSet<String> = other_vendor_agents.keys().cloned().collect();
    let name_limit = state.library.settings().core.texts.name;
    let chosen = match choose_default_agent_name(
        transaction,
        (tenant, tool_base_name(&sign_in.vendor_name), &fallback),
        &other_vendor_keys,
        name_limit,
    )
    .await?
    {
        Ok(chosen) => chosen,
        Err(collided) if collided.is_empty() => return Err(no_creator(&[], None)),
        Err(collided) => {
            return Err(default_name_conflict_error(
                transaction,
                (tenant, sponsor),
                sign_in,
                &collided,
                &other_vendor_agents,
            )
            .await?);
        }
    };
    name_first_agent(transaction, connection, rows, (&chosen, now), name_limit).await
}

async fn sponsor_display_name(
    transaction: &DatabaseTransaction,
    tenant: Uuid,
    sponsor: Uuid,
) -> Result<String, NamedAgentError> {
    let person = person_by_id(transaction, &tenant.to_string(), &sponsor.to_string())
        .await?
        .ok_or(NamedAgentError::NotFound)?;
    Ok(person.name)
}

async fn vendor_mismatch_error(
    transaction: &DatabaseTransaction,
    held: &agent::Model,
    incoming: &agent_sign_in::Model,
) -> Result<NamedAgentError, NamedAgentError> {
    let sponsor = sponsor_display_name(transaction, held.tenant_id, held.sponsor_person_id).await?;
    Ok(NamedAgentError::VendorMismatch(message!(
        messages,
        "agent-name-other-vendor",
        agent = MessageValue::Text(held.name.clone()),
        sponsor = MessageValue::Text(sponsor),
        held_vendor = MessageValue::Text(oauth_tool_name(&held.vendor_name).to_owned()),
        incoming_vendor = MessageValue::Text(oauth_tool_name(&incoming.vendor_name).to_owned()),
    )))
}

async fn default_name_conflict_error(
    transaction: &DatabaseTransaction,
    (tenant, sponsor): (Uuid, Uuid),
    sign_in: &agent_sign_in::Model,
    collided: &[String],
    other_vendor_agents: &HashMap<String, agent::Model>,
) -> Result<NamedAgentError, NamedAgentError> {
    let sponsor_name = sponsor_display_name(transaction, tenant, sponsor).await?;
    let clauses: Vec<String> = collided
        .iter()
        .filter_map(|candidate| other_vendor_agents.get(&candidate.to_lowercase()))
        .map(|agent| {
            format!(
                "{} is {sponsor_name}'s {} agent",
                agent.name,
                oauth_tool_name(&agent.vendor_name)
            )
        })
        .collect();
    if clauses.is_empty() {
        return Ok(no_creator(&[], None));
    }
    let incoming_vendor = oauth_tool_name(&sign_in.vendor_name);
    Ok(NamedAgentError::NotNamed(agent_only(format!(
        "{}; create the space again with another agent_name for this {incoming_vendor} agent.",
        and_list(&clauses)
    ))))
}

/// The agent a sign-in with none takes by `name`: a new one, one refused before any sign-in
/// carried it, or one held by another sign-in of the same tool that waits for consent.
async fn name_first_agent(
    transaction: &DatabaseTransaction,
    connection: &AgentCaller,
    rows: &[agent_sign_in::Model],
    (name, now): (&str, i64),
    name_limit: usize,
) -> Result<FirstAgent, NamedAgentError> {
    let tenant = require_stored_id(&connection.tenant_id)?;
    let sponsor = require_stored_id(&connection.person_id)?;
    let sign_in = rows
        .iter()
        .find(|row| row.id.to_string() == connection.agent_sign_in_id)
        .ok_or(NamedAgentError::NotFound)?;
    let repo = AgentRepository::builder().connection(transaction).build();
    let named = repo.by_name(tenant, sponsor, &name.to_lowercase()).await?;
    // Read before the agent is made or revived, as the server is asked about it as it stood.
    let new_agent = agent_counts_as_new(transaction, &connection.tenant_id, named.as_ref()).await?;
    let Some(named) = named else {
        validate_agent_name(name, name_limit)
            .map_err(|error| NamedAgentError::InvalidName(agent_only(error.to_string())))?;
        let (owner, vendor) = ((tenant, sponsor), &sign_in.vendor_name);
        if let Some(sentence) =
            check_new_agent_name(transaction, owner, name, vendor, name_limit).await?
        {
            return Err(NamedAgentError::InvalidName(sentence));
        }
        return match create_named_agent(transaction, connection, sign_in, name, now).await {
            Err(NamedAgentError::NameTaken) => {
                let Some(existing) = repo.by_name(tenant, sponsor, &name.to_lowercase()).await?
                else {
                    return Err(NamedAgentError::NameTaken);
                };
                if !same_vendor(&existing, sign_in) {
                    return Err(vendor_mismatch_error(transaction, &existing, sign_in).await?);
                }
                Ok(FirstAgent::Waiting(existing))
            }
            minted => Ok(FirstAgent::Ready(minted?, new_agent)),
        };
    };
    if !same_vendor(&named, sign_in) {
        return Err(vendor_mismatch_error(transaction, &named, sign_in).await?);
    }
    let history = AgentSignInAgentRepository::builder()
        .connection(transaction)
        .build()
        .for_agents(named.tenant_id, &[named.id])
        .await?;
    // Only its person's click brings back a disconnected agent.
    if named.refusal_code.is_none()
        || named.disconnected_at.is_some()
        || !history.is_empty()
        || !same_tool_name(&named, sign_in)
    {
        return Ok(FirstAgent::Waiting(named));
    }
    Ok(FirstAgent::Ready(named, new_agent))
}

pub async fn bind_agent_session(
    state: &AuthState,
    caller: &AgentCaller,
    agent_id: &str,
    session: Option<&str>,
) -> Result<AgentIdentity, NamedAgentError> {
    bind_agent_session_for_space(state, caller, agent_id, session, None).await
}

pub(super) async fn bind_agent_session_for_space(
    state: &AuthState,
    caller: &AgentCaller,
    agent_id: &str,
    session: Option<&str>,
    space: Option<&str>,
) -> Result<AgentIdentity, NamedAgentError> {
    validate_session_key(session)?;
    let transaction = state.database.begin_write().await?;
    let library_caller = VerifiedCaller::Agent(caller.clone()).library_caller();
    let outcome = state
        .library
        .run_write_in_transaction(&transaction, async |write| {
            write
                .begin_operation(
                    &library_caller,
                    WriteOperation::BindAgentSession,
                    lorebay_core::CallTarget::None,
                )
                .await??;
            let agent = verified_locked_agent(state, write.transaction(), caller, agent_id).await?;
            let mut session_caller = acting_as(&library_caller, &agent);
            session_caller.agent_session_key = session.map(str::to_owned);
            if let Err(error) = check_binding_space(write, &session_caller, space).await {
                return refuse_with_departure(write.transaction(), &session_caller, error).await;
            }
            save_binding(
                write.transaction(),
                caller,
                &agent,
                session,
                (
                    unix_millis(state.clock.now()).map_err(anyhow::Error::from)?,
                    state.settings.chats_per_sign_in,
                ),
            )
            .await?;
            lorebay_core::open_session_cursor(write, &session_caller).await?;
            write.record(
                WriteOperation::BindAgentSession,
                &caller.tenant_id,
                Vec::new(),
            );
            Ok::<_, NamedAgentError>(identity(&agent))
        })
        .await?;
    state
        .library
        .finish_write_with_erasures(
            transaction,
            &outcome.records,
            &outcome.erasure_records,
            outcome.rate_limit_reservation,
        )
        .await?;
    record_named_call(state, caller, &outcome.value, session).await?;
    Ok(outcome.value)
}

async fn refuse_with_departure<T>(
    transaction: &DatabaseTransaction,
    caller: &Caller,
    error: NamedAgentError,
) -> Result<T, NamedAgentError> {
    let notice = read_departure_notice_in(transaction, caller).await?;
    Err(departure_error(error, notice.as_ref()))
}

async fn check_binding_space(
    write: &Write<'_>,
    caller: &Caller,
    space: Option<&str>,
) -> Result<(), NamedAgentError> {
    let Some(space) = space else {
        return Ok(());
    };
    let target = lorebay_core::resolve_space(write.transaction(), caller, space).await?;
    if let Some(refusal) = lorebay_core::archived_agent_refusal(
        write.transaction(),
        caller,
        lorebay_core::CallTarget::Space(&target.id),
    )
    .await?
    {
        return Err(refusal.into());
    }
    if lorebay_core::read_role(write.transaction(), caller.person_id(), &target.id)
        .await?
        .is_none()
    {
        return Err(NamedAgentError::NotFound);
    }
    lorebay_core::open_space(
        write,
        require_stored_id(&target.id)?,
        lorebay_core::SpaceEntry::Other,
    )
    .await?;
    Ok(())
}

async fn verified_locked_agent(
    state: &AuthState,
    transaction: &DatabaseTransaction,
    caller: &AgentCaller,
    agent_id: &str,
) -> Result<agent::Model, NamedAgentError> {
    locked_graph(state, transaction, caller, AgentTenantLock::Write).await?;
    locked_live_agent(transaction, caller, agent_id).await
}

async fn locked_live_agent(
    transaction: &DatabaseTransaction,
    caller: &AgentCaller,
    agent_id: &str,
) -> Result<agent::Model, NamedAgentError> {
    live_agent_in_connection(
        transaction,
        require_stored_id(&caller.tenant_id)?,
        require_stored_id(&caller.agent_sign_in_id)?,
        require_stored_id(agent_id).map_err(|_| NamedAgentError::NotFound)?,
    )
    .await
}

pub(super) async fn live_agent_in_connection(
    transaction: &DatabaseTransaction,
    tenant: Uuid,
    connection: Uuid,
    agent_id: Uuid,
) -> Result<agent::Model, NamedAgentError> {
    let link = AgentSignInAgentRepository::builder()
        .connection(transaction)
        .build()
        .history_in_connection(tenant, connection)
        .await?
        .into_iter()
        .find(|link| link.agent_id == agent_id)
        .ok_or(NamedAgentError::NotFound)?;
    let agent = AgentRepository::builder()
        .connection(transaction)
        .build()
        .by_ids(tenant, &[link.agent_id])
        .await?
        .into_iter()
        .next()
        .ok_or(NamedAgentError::NotFound)?;
    if link.ended_at.is_some() || agent.disconnected_at.is_some() {
        let refusal = disconnected_refusal(transaction, tenant, connection, agent.id).await?;
        return Err(refusal.into());
    }
    Ok(agent)
}

pub(crate) async fn resolve_hand_off(
    state: &AuthState,
    caller: &VerifiedCaller,
    token: &str,
) -> Result<hand_off::Model, NamedAgentError> {
    let person = caller
        .person()
        .map_err(|_| NamedAgentError::SponsorRequired)?;
    let transaction = state.database.connection().begin().await?;
    let row = find_hand_off(&transaction, person, token, state.clock.now(), None).await?;
    transaction.commit().await?;
    Ok(row)
}

async fn read_hand_off_row(
    transaction: &DatabaseTransaction,
    token: &str,
) -> Result<Option<hand_off::Model>, DbErr> {
    let repo = HandOffRepository::builder().connection(transaction).build();
    if let Ok(id) = Uuid::parse_str(token) {
        repo.by_id(id).await
    } else if valid_link_token(token) {
        repo.by_token(token).await
    } else {
        Ok(None)
    }
}

pub(crate) enum HandOffRefusal {
    AlreadyUsed,
    WrongAccount(AuthorizationError),
}

/// Distinguishes another account's consent hand-off or a confirmed one from an unknown token.
pub(crate) async fn hand_off_refusal(
    state: &AuthState,
    caller: &VerifiedCaller,
    token: &str,
    expected_tenant: Option<&str>,
) -> Result<Option<HandOffRefusal>, AuthorizationError> {
    let Ok(person) = caller.person() else {
        return Ok(None);
    };
    let tx = state.database.connection().begin().await?;
    let Some(row) = read_hand_off_row(&tx, token).await? else {
        return Ok(None);
    };
    if row.kind != CONSENT_HAND_OFF_KIND {
        return Ok(None);
    }
    if row.account_id.to_string() != person.account_id {
        let account_id = Uuid::parse_str(&person.account_id).map_err(anyhow::Error::from)?;
        let error = wrong_account(&tx, account_id).await?;
        tx.commit().await?;
        return Ok(Some(HandOffRefusal::WrongAccount(error)));
    }
    let used = expected_tenant.is_none_or(|t| row.tenant_id.is_some_and(|id| id.to_string() == t))
        && (!matches!(person.sign_in, PersonSignIn::Cli(_))
            || row
                .tenant_id
                .is_some_and(|id| id.to_string() == person.tenant_id))
        && row.taken_at.is_some()
        && row.answer.as_deref() == Some("connect");
    let Some(tenant_id) = row.tenant_id.filter(|_| used) else {
        return Ok(None);
    };
    let linked = super::access::linked_person(&tx, row.account_id, &tenant_id.to_string())
        .await?
        .is_some();
    tx.commit().await?;
    Ok(linked.then_some(HandOffRefusal::AlreadyUsed))
}

async fn find_hand_off(
    transaction: &DatabaseTransaction,
    person: &PersonCaller,
    token: &str,
    now_time: SystemTime,
    expected_tenant: Option<&str>,
) -> Result<hand_off::Model, NamedAgentError> {
    let now = unix_millis(now_time).map_err(anyhow::Error::from)?;
    let row = read_hand_off_row(transaction, token)
        .await?
        .filter(|row| {
            row.kind == CONSENT_HAND_OFF_KIND
                && row.account_id.to_string() == person.account_id
                && row.taken_at.is_none()
                && wire_time(row.expires_at) > now
                && expected_tenant
                    .is_none_or(|tenant| row.tenant_id.is_some_and(|id| id.to_string() == tenant))
        })
        .ok_or(NamedAgentError::NotFound)?;
    let tenant_id = row.tenant_id.ok_or(NamedAgentError::NotFound)?;
    if matches!(person.sign_in, PersonSignIn::Cli(_)) && tenant_id.to_string() != person.tenant_id {
        return Err(NamedAgentError::NotFound);
    }
    super::access::linked_person(transaction, row.account_id, &tenant_id.to_string())
        .await
        .map_err(anyhow::Error::from)?
        .ok_or(NamedAgentError::NotFound)?;
    Ok(row)
}

#[derive(Clone, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct HandOffDecisionInput<'a> {
    pub token: &'a str,
    pub tenant_id: &'a str,
    #[builder(default = None)]
    pub agent: Option<&'a str>,
    #[builder(default = None)]
    pub name: Option<&'a str>,
    #[builder(default = None)]
    pub posts: Option<bool>,
    pub decision: AuthorizationDecision,
    #[builder(default = None)]
    pub keyed: Option<&'a KeyedWrite>,
}

impl Debug for HandOffDecisionInput<'_> {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("HandOffDecisionInput")
            .field("token", &"<redacted>")
            .field("tenant_id", &self.tenant_id)
            .field("agent", &self.agent)
            .field("name", &self.name)
            .field("posts", &self.posts)
            .field("decision", &self.decision)
            .field("keyed", &self.keyed.is_some())
            .finish()
    }
}

#[derive(Debug)]
pub(crate) enum HandOffDecisionError {
    FixedPosts,
    Named(NamedAgentError),
}

impl From<NamedAgentError> for HandOffDecisionError {
    fn from(error: NamedAgentError) -> Self {
        Self::Named(error)
    }
}

impl From<DbErr> for HandOffDecisionError {
    fn from(error: DbErr) -> Self {
        Self::Named(error.into())
    }
}

impl From<anyhow::Error> for HandOffDecisionError {
    fn from(error: anyhow::Error) -> Self {
        Self::Named(error.into())
    }
}

pub async fn decide_hand_off(
    state: &AuthState,
    caller: &VerifiedCaller,
    token: &str,
    connect: bool,
) -> Result<NamedJoin, NamedAgentError> {
    let decision = if connect {
        AuthorizationDecision::Approve
    } else {
        AuthorizationDecision::Decline
    };
    let tenant_id = caller.library_caller().tenant_id;
    let (_, join) = decide_hand_off_keyed(
        state,
        caller,
        HandOffDecisionInput::builder()
            .token(token)
            .tenant_id(tenant_id.as_str())
            .decision(decision)
            .build(),
    )
    .await
    .map_err(|error| match error {
        HandOffDecisionError::FixedPosts => {
            NamedAgentError::Internal(anyhow::anyhow!("unexpected posts constraint"))
        }
        HandOffDecisionError::Named(error) => error,
    })?;
    Ok(join)
}

pub(crate) async fn decide_hand_off_keyed(
    state: &AuthState,
    caller: &VerifiedCaller,
    input: HandOffDecisionInput<'_>,
) -> Result<(Uuid, NamedJoin), HandOffDecisionError> {
    let person = caller
        .person()
        .map_err(|_| NamedAgentError::SponsorRequired)?;
    let transaction = state.database.begin_write().await?;
    let outcome = state
        .library
        .run_write_in_transaction(&transaction, async |write| {
            let (run, recorded) = prepare_hand_off_claim(write.transaction(), input.keyed).await?;
            if let Some(recorded) = recorded {
                return replay_hand_off(
                    write,
                    state.library.settings(),
                    person,
                    input.decision,
                    recorded,
                )
                .await;
            }
            execute_hand_off(state, write, (person, &input), run).await
        })
        .await;
    match outcome {
        Ok(outcome) => {
            state
                .library
                .finish_write_with_erasures(
                    transaction,
                    &outcome.records,
                    &outcome.erasure_records,
                    outcome.rate_limit_reservation,
                )
                .await
                .map_err(NamedAgentError::from)?;
            let (sign_in_id, attempt) = outcome.value;
            let join = attempt.into_result()?;
            Ok((sign_in_id, present_join(state, join)?))
        }
        Err(HandOffDecisionError::Named(error)) => {
            let _ = transaction.rollback().await;
            let tenant = (input.tenant_id, person.tenant_kind);
            Err(name_org_in_refusal(state, tenant, error).await?.into())
        }
        Err(error) => {
            let _ = transaction.rollback().await;
            Err(error)
        }
    }
}

struct HandOffClaim {
    save: Option<DatabaseTransaction>,
    run: Option<FreshRun>,
}

async fn prepare_hand_off_claim(
    transaction: &DatabaseTransaction,
    keyed: Option<&KeyedWrite>,
) -> Result<(HandOffClaim, Option<RecordedOutcome>), HandOffDecisionError> {
    let Some(write) = keyed else {
        return Ok((
            HandOffClaim {
                save: None,
                run: None,
            },
            None,
        ));
    };
    let save = transaction.begin().await?;
    match claim_write(&save, write).await {
        Ok(Claim::Fresh(run)) => Ok((
            HandOffClaim {
                save: Some(save),
                run: Some(run),
            },
            None,
        )),
        Ok(Claim::Recorded(outcome)) => {
            save.commit().await?;
            Ok((
                HandOffClaim {
                    save: None,
                    run: None,
                },
                Some(outcome),
            ))
        }
        Err(error) => {
            save.rollback().await?;
            Err(NamedAgentError::from(error).into())
        }
    }
}

async fn finish_hand_off_claim(
    claim: HandOffClaim,
    decision: AuthorizationDecision,
    allowance: &Allowance,
) -> Result<Option<FreshRun>, HandOffDecisionError> {
    let Some(save) = claim.save else {
        return Ok(None);
    };
    if decision == AuthorizationDecision::Approve && matches!(allowance, Allowance::Refused(_)) {
        save.rollback().await?;
        Ok(None)
    } else {
        save.commit().await?;
        Ok(claim.run)
    }
}

async fn execute_hand_off(
    state: &AuthState,
    write: &mut Write<'_>,
    (person, input): (&PersonCaller, &HandOffDecisionInput<'_>),
    claim: HandOffClaim,
) -> Result<(Uuid, JoinAttempt), HandOffDecisionError> {
    let discovered = find_hand_off(
        write.transaction(),
        person,
        input.token,
        state.clock.now(),
        Some(input.tenant_id),
    )
    .await?;
    validate_hand_off_request(write.transaction(), &discovered, input).await?;
    let (mut agent_caller, join_input) =
        prepare_hand_off(write.transaction(), person, &discovered).await?;
    let allowance = hand_off_allowance(
        state,
        write,
        &mut agent_caller,
        (&discovered, join_input.as_ref()),
        input.decision,
    )
    .await?;
    let run = finish_hand_off_claim(claim, input.decision, &allowance).await?;
    check_space_less_allowance(input.decision, join_input.is_some(), &allowance)?;
    let locked = lock_checked_hand_off(
        state,
        write,
        &agent_caller,
        &discovered,
        (join_input.as_ref(), input.decision),
    )
    .await?;
    let now = unix_millis(state.clock.now()).map_err(anyhow::Error::from)?;
    let intent = join_input.map(|input| JoinIntent {
        graph_changed: false,
        input,
        allowance,
        now,
        web_base: state.library.settings().web_base.clone(),
        hand_off_lifetime: state.settings.step,
        short_link_tries: state.library.settings().core.short_link_tries,
        catalogs: state.library.settings().catalogs.clone(),
    });
    let agent_sign_in_id = discovered
        .agent_sign_in_id
        .ok_or(NamedAgentError::NotFound)?;
    let attempt =
        complete_hand_off(write, &agent_caller, locked, (intent, now), input.decision).await?;
    if let (Some(run), JoinAttempt::Answer(answer)) = (run, &attempt) {
        let outcome = hand_off_outcome(agent_sign_in_id, answer, input.decision)?;
        run.record(write.transaction(), &outcome)
            .await
            .map_err(NamedAgentError::from)?;
    }
    Ok((agent_sign_in_id, attempt))
}

async fn lock_checked_hand_off(
    state: &AuthState,
    write: &Write<'_>,
    agent_caller: &AgentCaller,
    discovered: &hand_off::Model,
    (join_input, decision): (Option<&NamedJoinInput>, AuthorizationDecision),
) -> Result<hand_off::Model, HandOffDecisionError> {
    locked_graph(
        state,
        write.transaction(),
        agent_caller,
        AgentTenantLock::Write,
    )
    .await?;
    let locked = lock_pending_hand_off(write.transaction(), discovered).await?;
    if decision == AuthorizationDecision::Approve
        && let Some(join_input) = join_input.filter(|input| input.mode != JoinMode::Org)
    {
        lorebay_core::check_join_target(
            write,
            &VerifiedCaller::Agent(agent_caller.clone()).library_caller(),
            &join_input.join_code,
            &join_input.name,
            join_input.target_space.as_deref(),
        )
        .await
        .map_err(NamedAgentError::from)?;
    }
    Ok(locked)
}

async fn hand_off_allowance(
    state: &AuthState,
    write: &mut Write<'_>,
    agent_caller: &mut AgentCaller,
    (discovered, join_input): (&hand_off::Model, Option<&NamedJoinInput>),
    decision: AuthorizationDecision,
) -> Result<Allowance, HandOffDecisionError> {
    if decision == AuthorizationDecision::Decline {
        write
            .begin_agent_join_cancel(&VerifiedCaller::Agent(agent_caller.clone()).library_caller())
            .map_err(NamedAgentError::from)?;
        return Ok(Allowance::Allowed);
    }
    let Some(join_input) = join_input else {
        let agent_id = discovered.agent_id.ok_or(NamedAgentError::NotFound)?;
        return space_less_allowance(write, agent_caller, agent_id).await;
    };
    lock_join_link(write, agent_caller).await?;
    let library_caller = VerifiedCaller::Agent(agent_caller.clone()).library_caller();
    if join_input.mode == JoinMode::Org {
        let new_agent =
            join_new_agent(write.transaction(), &library_caller, &join_input.name, None).await?;
        return write
            .begin_org_join(&library_caller, new_agent)
            .await
            .map_err(|error| NamedAgentError::from(error).into());
    }
    let space = discovered
        .space_id
        .ok_or(NamedAgentError::NotFound)?
        .to_string();
    confirm_join_space(
        state,
        write,
        (agent_caller, &library_caller),
        &space,
        join_input,
    )
    .await?;
    let new_agent = if let Some(agent_id) = discovered.agent_id {
        let tenant = require_stored_id(&library_caller.tenant_id).map_err(NamedAgentError::from)?;
        let existing = AgentRepository::builder()
            .connection(write.transaction())
            .build()
            .by_ids(tenant, &[agent_id])
            .await?
            .into_iter()
            .next();
        agent_counts_as_new(
            write.transaction(),
            &library_caller.tenant_id,
            existing.as_ref(),
        )
        .await?
    } else {
        join_new_agent(write.transaction(), &library_caller, &join_input.name, None).await?
    };
    write
        .begin_agent_join(&library_caller, &space, &join_input.name, new_agent)
        .await
        .map_err(|error| NamedAgentError::from(error).into())
}

fn check_space_less_allowance(
    decision: AuthorizationDecision,
    has_space: bool,
    allowance: &Allowance,
) -> Result<(), HandOffDecisionError> {
    if decision != AuthorizationDecision::Approve || has_space {
        return Ok(());
    }
    match allowance {
        Allowance::Allowed => Ok(()),
        Allowance::TokenHeld(reason) => Err(NamedAgentError::Caller(CallerError::TokenHeld {
            name: None,
            reason: reason.clone(),
        })
        .into()),
        Allowance::Refused(refusal) => {
            Err(NamedAgentError::Caller(CallerError::Refused(refusal.clone())).into())
        }
        Allowance::Hold(_) => {
            let refusal = Refusal::builder()
                .kind(RefusalKind::Rule)
                .code("agent.join_waiting")
                .sentence(message!(messages, "auth-agent-join-waiting-space-less"))
                .build();
            Err(NamedAgentError::Caller(CallerError::Refused(refusal)).into())
        }
    }
}

async fn space_less_allowance(
    write: &mut Write<'_>,
    agent_caller: &mut AgentCaller,
    agent_id: Uuid,
) -> Result<Allowance, HandOffDecisionError> {
    lock_join_link(write, agent_caller).await?;
    let library_caller = VerifiedCaller::Agent(agent_caller.clone()).library_caller();
    let tenant = require_stored_id(&library_caller.tenant_id).map_err(NamedAgentError::from)?;
    let existing = AgentRepository::builder()
        .connection(write.transaction())
        .build()
        .by_ids(tenant, &[agent_id])
        .await?
        .into_iter()
        .next();
    let new_agent = agent_counts_as_new(
        write.transaction(),
        &library_caller.tenant_id,
        existing.as_ref(),
    )
    .await?;
    write
        .begin_agent_sign_in_link(&library_caller, new_agent)
        .await
        .map_err(|error| NamedAgentError::from(error).into())
}

fn hand_off_outcome(
    sign_in_id: Uuid,
    answer: &NamedJoin,
    decision: AuthorizationDecision,
) -> Result<RecordedOutcome, HandOffDecisionError> {
    let (status, result_ids) = if decision == AuthorizationDecision::Decline {
        (200, vec![sign_in_id])
    } else {
        let agent = answer.agent.as_ref().ok_or(NamedAgentError::NotFound)?;
        let mut result_ids = vec![sign_in_id, require_stored_id(&agent.id)?];
        if let Some(admission) = answer.admission.as_ref() {
            result_ids.push(require_stored_id(&admission.space_id)?);
        } else if answer.join.is_some() {
            // Distinguish org-join outcomes (which have no space admission) from sign-in links.
            result_ids.push(Uuid::nil());
        }
        (201, result_ids)
    };
    Ok(RecordedOutcome {
        status,
        result_ids,
        erasure_entry_id: None,
    })
}

async fn lock_pending_hand_off(
    transaction: &DatabaseTransaction,
    discovered: &hand_off::Model,
) -> Result<hand_off::Model, NamedAgentError> {
    HandOffRepository::builder()
        .connection(transaction)
        .build()
        .lock_by_id(discovered.id)
        .await?
        .filter(|row| {
            row.kind == CONSENT_HAND_OFF_KIND
                && row.taken_at.is_none()
                && row.account_id == discovered.account_id
                && row.tenant_id == discovered.tenant_id
        })
        .ok_or(NamedAgentError::NotFound)
}

async fn validate_hand_off_request(
    transaction: &DatabaseTransaction,
    row: &hand_off::Model,
    input: &HandOffDecisionInput<'_>,
) -> Result<(), HandOffDecisionError> {
    let (Some(tenant_id), Some(agent_sign_in_id), Some(row_name)) =
        (row.tenant_id, row.agent_sign_in_id, row.name.as_deref())
    else {
        return Err(NamedAgentError::NotFound.into());
    };
    let carried = carried_agents(transaction, tenant_id, agent_sign_in_id).await?;
    let expected_agent = if row.decision == "second_sign_in" {
        row.agent_id
    } else {
        carried
            .into_iter()
            .find(|agent| agent.disconnected_at.is_none())
            .map(|agent| agent.id)
    };
    if input
        .agent
        .is_some_and(|agent| expected_agent.map(|id| id.to_string()).as_deref() != Some(agent))
        || input.name.is_some_and(|name| name != row_name)
    {
        return Err(NamedAgentError::NotFound.into());
    }
    if let Some(posts) = input.posts {
        let sign_in = AgentSignInRepository::builder()
            .connection(transaction)
            .build()
            .read_by_id(agent_sign_in_id)
            .await?
            .ok_or(NamedAgentError::NotFound)?;
        if posts != sign_in.posts {
            return Err(HandOffDecisionError::FixedPosts);
        }
    }
    Ok(())
}

async fn replay_hand_off(
    write: &mut Write<'_>,
    settings: &LibrarySettings,
    person: &PersonCaller,
    decision: AuthorizationDecision,
    recorded: RecordedOutcome,
) -> Result<(Uuid, JoinAttempt), HandOffDecisionError> {
    let account = require_stored_id(&person.account_id).map_err(NamedAgentError::from)?;
    let link = super::access::lock_account_link(write.transaction(), account, &person.tenant_id)
        .await
        .map_err(NamedAgentError::from)?;
    active_linked_person(write.transaction(), &person.tenant_id, link.clone())
        .await
        .map_err(anyhow::Error::from)?
        .filter(|found| found.id == person.person_id)
        .ok_or(NamedAgentError::SponsorRequired)?;
    let link = link.ok_or(NamedAgentError::SponsorRequired)?;
    let fresh_role = link_org_role(&link, person.tenant_kind).map_err(NamedAgentError::from)?;
    if decision == AuthorizationDecision::Decline {
        let sign_in_id = recorded
            .result_ids
            .first()
            .copied()
            .ok_or(NamedAgentError::NotFound)?;
        write.finish_without_record();
        return Ok((sign_in_id, JoinAttempt::Answer(Box::new(canceled_join()))));
    }
    let (sign_in_id, agent_id, target) = match recorded.result_ids.as_slice() {
        [sign_in_id, agent_id] => (*sign_in_id, *agent_id, ReplayHandOffTarget::SignInLink),
        [sign_in_id, agent_id, space_id] if space_id.is_nil() => {
            (*sign_in_id, *agent_id, ReplayHandOffTarget::OrgJoin)
        }
        [sign_in_id, agent_id, space_id] => (
            *sign_in_id,
            *agent_id,
            ReplayHandOffTarget::SpaceJoin(*space_id),
        ),
        _ => return Err(NamedAgentError::NotFound.into()),
    };
    let attempt = replay_approved_hand_off(
        write,
        settings,
        person,
        fresh_role,
        (sign_in_id, agent_id, target),
    )
    .await?;
    Ok((sign_in_id, attempt))
}

fn canceled_join() -> NamedJoin {
    NamedJoin::builder().outcome("canceled").build()
}

#[derive(Clone, Copy)]
enum ReplayHandOffTarget {
    OrgJoin,
    SignInLink,
    SpaceJoin(Uuid),
}

async fn replay_approved_hand_off(
    write: &mut Write<'_>,
    settings: &LibrarySettings,
    person: &PersonCaller,
    fresh_role: Option<lorebay_core::OrgRole>,
    (sign_in_id, agent_id, target): (Uuid, Uuid, ReplayHandOffTarget),
) -> Result<JoinAttempt, HandOffDecisionError> {
    let tenant = require_stored_id(&person.tenant_id).map_err(NamedAgentError::from)?;
    let named = AgentRepository::builder()
        .connection(write.transaction())
        .build()
        .by_ids(tenant, &[agent_id])
        .await?
        .into_iter()
        .next()
        .ok_or(NamedAgentError::NotFound)?;
    let allowance =
        replay_hand_off_allowance(write, person, fresh_role, (sign_in_id, &named, target)).await?;
    write.finish_without_record();
    if let Allowance::Refused(refusal) = allowance {
        return Ok(JoinAttempt::Refused(refusal));
    }
    let join = match target {
        ReplayHandOffTarget::SignInLink => NamedJoin::builder()
            .outcome("done")
            .agent(Some(identity(&named)))
            .build(),
        ReplayHandOffTarget::OrgJoin => {
            read_org_join(write.transaction(), settings, &person.tenant_id, &named).await?
        }
        ReplayHandOffTarget::SpaceJoin(space_id) => {
            read_admitted_join(
                write.transaction(),
                settings,
                &person.tenant_id,
                &named,
                space_id,
            )
            .await?
        }
    };
    Ok(JoinAttempt::Answer(Box::new(join)))
}

async fn replay_hand_off_allowance(
    write: &mut Write<'_>,
    person: &PersonCaller,
    fresh_role: Option<lorebay_core::OrgRole>,
    (sign_in_id, named, target): (Uuid, &agent::Model, ReplayHandOffTarget),
) -> Result<Allowance, HandOffDecisionError> {
    let library_caller =
        VerifiedCaller::Agent(hand_off_agent_caller(person, sign_in_id, fresh_role))
            .library_caller();
    let new_agent =
        agent_counts_as_new(write.transaction(), &person.tenant_id, Some(named)).await?;
    match target {
        ReplayHandOffTarget::SignInLink => {
            write
                .begin_agent_sign_in_link_repeat(&library_caller, new_agent)
                .await
        }
        ReplayHandOffTarget::OrgJoin => {
            write
                .begin_org_join_repeat(&library_caller, new_agent)
                .await
        }
        ReplayHandOffTarget::SpaceJoin(space_id) => {
            write
                .begin_agent_join_repeat(
                    &library_caller,
                    &space_id.to_string(),
                    &named.name,
                    new_agent,
                )
                .await
        }
    }
    .map_err(|error| NamedAgentError::from(error).into())
}

pub(crate) async fn carried_agents(
    transaction: &DatabaseTransaction,
    tenant: Uuid,
    connection: Uuid,
) -> Result<Vec<agent::Model>, NamedAgentError> {
    let links = AgentSignInAgentRepository::builder()
        .connection(transaction)
        .build()
        .in_connection(tenant, connection)
        .await?;
    Ok(AgentRepository::builder()
        .connection(transaction)
        .build()
        .by_ids(
            tenant,
            &links
                .into_iter()
                .map(|link| link.agent_id)
                .collect::<Vec<_>>(),
        )
        .await?)
}

pub async fn disconnect_sign_in(
    state: &AuthState,
    caller: &VerifiedCaller,
    id: &str,
    confirm: bool,
) -> Result<AgentControl, NamedAgentError> {
    disconnect_sign_in_keyed(state, caller, id, confirm, None).await
}

pub(crate) async fn disconnect_sign_in_keyed(
    state: &AuthState,
    caller: &VerifiedCaller,
    id: &str,
    confirm: bool,
    keyed: Option<&KeyedWrite>,
) -> Result<AgentControl, NamedAgentError> {
    run_control(
        state,
        caller,
        ControlSpec::builder()
            .id(id)
            .mode(ControlMode::from_confirm(confirm))
            .subject(ControlSubject::SignIn)
            .keyed(keyed)
            .build(),
    )
    .await
}

pub async fn disconnect_agent(
    state: &AuthState,
    caller: &VerifiedCaller,
    id: &str,
    confirm: bool,
) -> Result<AgentControl, NamedAgentError> {
    disconnect_agent_for_sponsor(state, caller, id, confirm, None).await
}

/// Disconnects a named agent selected by its sponsor; naming a sponsor requires manage_agents.
pub async fn disconnect_agent_for_sponsor(
    state: &AuthState,
    caller: &VerifiedCaller,
    id: &str,
    confirm: bool,
    sponsor: Option<&str>,
) -> Result<AgentControl, NamedAgentError> {
    disconnect_agent_keyed(state, caller, id, (confirm, sponsor), None).await
}

pub(crate) async fn disconnect_agent_keyed(
    state: &AuthState,
    caller: &VerifiedCaller,
    id: &str,
    (confirm, sponsor): (bool, Option<&str>),
    keyed: Option<&KeyedWrite>,
) -> Result<AgentControl, NamedAgentError> {
    run_control(
        state,
        caller,
        ControlSpec::builder()
            .id(id)
            .mode(ControlMode::from_confirm(confirm))
            .subject(ControlSubject::Agent(sponsor))
            .keyed(keyed)
            .build(),
    )
    .await
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
enum JoinMode {
    #[default]
    Coded,
    Codeless,
    Org,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct CodelessDelivery {
    only: bool,
    shared: bool,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct NamedJoinInput {
    name: String,
    join_code: String,
    target_space: Option<String>,
    rename_of: Option<String>,
    new_agent: bool,
    session: Option<String>,
    #[builder(default = JoinMode::Coded)]
    mode: JoinMode,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct JoinIntent {
    short_link_tries: usize,
    graph_changed: bool,
    input: NamedJoinInput,
    allowance: Allowance,
    now: i64,
    web_base: String,
    hand_off_lifetime: Duration,
    catalogs: Arc<Catalogs>,
}

enum JoinAttempt {
    Answer(Box<NamedJoin>),
    Refused(lorebay_core::Refusal),
}

enum JoinExecution {
    Completed(
        JoinAttempt,
        Option<lorebay_core::OrgRole>,
        Option<CodelessDelivery>,
    ),
    RefreshName(NamedJoinInput),
}

impl JoinAttempt {
    fn into_result(self) -> Result<NamedJoin, NamedAgentError> {
        match self {
            Self::Answer(answer) => Ok(*answer),
            Self::Refused(refusal) => Err(CallerError::Refused(refusal).into()),
        }
    }
}

fn present_join(state: &AuthState, mut answer: NamedJoin) -> Result<NamedJoin, NamedAgentError> {
    if let Some(token) = answer.short_link.take() {
        let link = format!(
            "{}/c/{token}",
            state.bases.web.as_str().trim_end_matches('/')
        );
        if let Some(prompt) = answer.second_sign_in_prompt.take() {
            answer.message = Some(prompt.render(&link));
        }
        answer.short_link = Some(link);
    } else {
        // Set after recording: a recorded join reads any value here as a consent hand-off.
        answer.short_link = answer
            .admission
            .as_ref()
            .filter(|admission| admission.state == "pending")
            .and_then(|admission| admission.short_link.clone());
    }
    Ok(answer)
}

async fn run_join(
    write: &mut Write<'_>,
    state: &AuthState,
    caller: &AgentCaller,
    (space, input, inferred): (&str, NamedJoinInput, Option<&AgentIdentity>),
    keyed: Option<&KeyedWrite>,
) -> Result<JoinExecution, NamedAgentError> {
    let mut caller = caller.clone();
    if let Some(agent) = inferred.filter(|_| caller.agent.is_some()) {
        caller.agent = Some(agent.clone());
    }
    let prepared = prepare_join(state, write, &mut caller, (space, &input), keyed);
    let (allowance, run, repeated) = Box::pin(prepared).await?;
    let library_caller = VerifiedCaller::Agent(caller.clone()).library_caller();
    let (rows, _) =
        locked_graph(state, write.transaction(), &caller, AgentTenantLock::Write).await?;
    // A rename can commit before the link is locked; retry with the new name.
    if let Some(inferred) = inferred
        && let Some(name) = refreshed_carried_name(write.transaction(), &caller, inferred).await?
    {
        write.finish_without_record();
        return Ok(JoinExecution::RefreshName(NamedJoinInput { name, ..input }));
    }
    let codeless = check_codeless_locked(write.transaction(), &mut caller, &input).await?;
    if input.mode != JoinMode::Org {
        lorebay_core::check_join_target(
            write,
            &library_caller,
            &input.join_code,
            &input.name,
            Some(space),
        )
        .await?;
    }
    let now = unix_millis(state.clock.now()).map_err(anyhow::Error::from)?;
    if let Some(recorded) = repeated {
        return finish_replayed_join(write, state, (&caller, codeless), (allowance, recorded))
            .await;
    }
    let delivery = codeless.map(|(_, delivery)| delivery);
    let answer = Box::pin(finish_join(
        write,
        &caller,
        JoinIntent {
            graph_changed: false,
            input,
            allowance,
            now,
            web_base: state.library.settings().web_base.clone(),
            hand_off_lifetime: state.settings.step,
            short_link_tries: state.library.settings().core.short_link_tries,
            catalogs: state.library.settings().catalogs.clone(),
        },
        &rows,
    ))
    .await?;
    if let Some(run) = run {
        record_join(write.transaction(), run, &answer).await?;
    }
    Ok(JoinExecution::Completed(answer, caller.org_role, delivery))
}

async fn finish_replayed_join(
    write: &mut Write<'_>,
    state: &AuthState,
    (caller, codeless): (&AgentCaller, Option<(agent::Model, CodelessDelivery)>),
    (allowance, recorded): (Allowance, RecordedOutcome),
) -> Result<JoinExecution, NamedAgentError> {
    write.finish_without_record();
    if let Allowance::Refused(refusal) = allowance {
        let answer = JoinAttempt::Refused(refusal);
        return Ok(JoinExecution::Completed(answer, caller.org_role, None));
    }
    if let Some((target, delivery)) = codeless {
        return replay_codeless_join(&target, recorded).map(|answer| {
            lorebay_http::mark_write_replayed();
            JoinExecution::Completed(answer, caller.org_role, Some(delivery))
        });
    }
    let replayed = Box::pin(replay_join(
        write.transaction(),
        state.library.settings(),
        caller,
        recorded,
    ))
    .await?;
    if !matches!(replayed, JoinAttempt::Refused(_)) {
        lorebay_http::mark_write_replayed();
    }
    Ok(JoinExecution::Completed(replayed, caller.org_role, None))
}

async fn refreshed_carried_name(
    transaction: &DatabaseTransaction,
    caller: &AgentCaller,
    inferred: &AgentIdentity,
) -> Result<Option<String>, NamedAgentError> {
    let tenant = require_stored_id(&caller.tenant_id)?;
    let connection = require_stored_id(&caller.agent_sign_in_id)?;
    let carried = carried_agents(transaction, tenant, connection).await?;
    let named = sole_carried_agent(&carried)?;
    let id = require_stored_id(&inferred.id)?;
    if named.id != id || named.disconnected_at.is_some() {
        return Err(disconnected_refusal(transaction, tenant, connection, id)
            .await?
            .into());
    }
    Ok((named.name != inferred.name).then(|| named.name.clone()))
}

async fn agent_counts_as_new(
    transaction: &DatabaseTransaction,
    tenant_id: &str,
    existing: Option<&agent::Model>,
) -> Result<bool, NamedAgentError> {
    let Some(row) = existing else {
        return Ok(true);
    };
    Ok(!is_admitted_agent(transaction, tenant_id, row.id).await?)
}

async fn carried_agent_row(
    transaction: &DatabaseTransaction,
    caller: &Caller,
) -> Result<Option<agent::Model>, NamedAgentError> {
    let tenant = require_stored_id(&caller.tenant_id)?;
    let agent = require_stored_id(caller.agent()?)?;
    Ok(AgentRepository::builder()
        .connection(transaction)
        .build()
        .by_ids(tenant, &[agent])
        .await?
        .into_iter()
        .next())
}

async fn join_new_agent(
    transaction: &DatabaseTransaction,
    caller: &Caller,
    name: &str,
    rename_of: Option<&str>,
) -> Result<bool, NamedAgentError> {
    let tenant = require_stored_id(&caller.tenant_id)?;
    let sponsor = require_stored_id(caller.person_id())?;
    let repo = AgentRepository::builder().connection(transaction).build();
    let existing = if let Some(id) = rename_of.and_then(stored_id) {
        repo.by_ids(tenant, &[id]).await?.into_iter().next()
    } else {
        repo.by_name(tenant, sponsor, &name.to_lowercase()).await?
    };
    agent_counts_as_new(transaction, &caller.tenant_id, existing.as_ref()).await
}

async fn join_space_for_sponsor(
    state: &AuthState,
    transaction: &DatabaseTransaction,
    (agent, caller): (&AgentCaller, &Caller),
    input: &NamedJoinInput,
) -> Result<String, NamedAgentError> {
    let result = space_for_join(transaction, caller, &input.join_code, &input.name).await;
    // An ended connection carries the departure reason. A missing tenant keeps Core's error.
    if matches!(
        result,
        Err(lorebay_core::AgentMembershipError::Space(
            lorebay_core::SpaceAccessError::Tenant(TenantError::NotFound)
        ))
    ) && let Err(error) = locked_graph(state, transaction, agent, AgentTenantLock::Write).await
        && !matches!(error, NamedAgentError::NotFound)
    {
        return Err(error);
    }
    Ok(result?)
}

async fn confirm_join_space(
    state: &AuthState,
    write: &Write<'_>,
    callers: (&AgentCaller, &Caller),
    space: &str,
    input: &NamedJoinInput,
) -> Result<(), NamedAgentError> {
    let current = join_space_for_sponsor(state, write.transaction(), callers, input).await?;
    if current != space {
        return Err(NamedAgentError::NotFound);
    }
    Ok(())
}

/// Locks the sponsor's account, tenant and link, and takes the org role from the locked link.
async fn lock_join_link(write: &Write<'_>, agent: &mut AgentCaller) -> Result<(), NamedAgentError> {
    let account = require_stored_id(&agent.account_id)?;
    if let Some(link) = lock_agent_graph(
        write.transaction(),
        account,
        &agent.tenant_id,
        AgentTenantLock::Write,
    )
    .await?
    {
        agent.org_role = link_org_role(&link, agent.tenant_kind)?;
    }
    Ok(())
}

async fn prepare_join(
    state: &AuthState,
    write: &mut Write<'_>,
    agent: &mut AgentCaller,
    (space, input): (&str, &NamedJoinInput),
    keyed: Option<&KeyedWrite>,
) -> Result<(Allowance, Option<FreshRun>, Option<RecordedOutcome>), NamedAgentError> {
    let attempt = if let Some(keyed) = keyed {
        let attempt = write.transaction().begin().await?;
        match claim_write(&attempt, keyed).await {
            Ok(claim) => Some((attempt, claim)),
            Err(error) => {
                attempt.rollback().await?;
                return Err(error.into());
            }
        }
    } else {
        None
    };
    lock_join_link(write, agent).await?;
    let caller = VerifiedCaller::Agent(agent.clone()).library_caller();
    if input.mode != JoinMode::Org {
        confirm_join_space(state, write, (agent, &caller), space, input).await?;
    }
    let name = &input.name;
    let new_agent = join_new_agent(
        write.transaction(),
        &caller,
        name,
        input.rename_of.as_deref(),
    )
    .await?;
    let Some((attempt, claim)) = attempt else {
        return Ok((
            begin_join(write, &caller, (space, input), new_agent, JoinPass::First).await?,
            None,
            None,
        ));
    };
    match claim {
        Claim::Recorded(outcome) => {
            attempt.commit().await?;
            Ok((
                begin_join(write, &caller, (space, input), new_agent, JoinPass::Repeat).await?,
                None,
                Some(outcome),
            ))
        }
        Claim::Fresh(run) => {
            let allowance =
                begin_join(write, &caller, (space, input), new_agent, JoinPass::First).await?;
            if matches!(allowance, Allowance::Refused(_)) {
                attempt.rollback().await?;
                Ok((allowance, None, None))
            } else {
                attempt.commit().await?;
                Ok((allowance, Some(run), None))
            }
        }
    }
}

#[derive(Clone, Copy)]
enum JoinPass {
    First,
    Repeat,
}

async fn begin_join(
    write: &mut Write<'_>,
    caller: &Caller,
    (space, input): (&str, &NamedJoinInput),
    new_agent: bool,
    pass: JoinPass,
) -> Result<Allowance, NamedAgentError> {
    let allowance = match (input.mode, pass) {
        (JoinMode::Org, JoinPass::First) => write.begin_org_join(caller, new_agent).await?,
        (JoinMode::Org, JoinPass::Repeat) => write.begin_org_join_repeat(caller, new_agent).await?,
        (_, JoinPass::First) => {
            write
                .begin_agent_join(caller, space, &input.name, new_agent)
                .await?
        }
        (_, JoinPass::Repeat) => {
            write
                .begin_agent_join_repeat(caller, space, &input.name, new_agent)
                .await?
        }
    };
    Ok(allowance)
}

async fn record_join(
    transaction: &DatabaseTransaction,
    run: FreshRun,
    answer: &JoinAttempt,
) -> Result<(), NamedAgentError> {
    let (status, result_ids) = match answer {
        JoinAttempt::Refused(_) => {
            return Err(anyhow::anyhow!("a policy refusal must release its join claim").into());
        }
        JoinAttempt::Answer(answer) => {
            // Don't pin the key to a temporary link: repeats reuse/renew it, then record the join.
            if answer.short_link.is_some() {
                run.release(transaction).await?;
                return Ok(());
            }
            let agent = answer.agent.as_ref().ok_or(NamedAgentError::NotFound)?;
            let Some(admission) = answer.admission.as_ref() else {
                return run
                    .record(
                        transaction,
                        &RecordedOutcome {
                            status: if answer.join.as_deref() == Some("pending") {
                                202
                            } else {
                                200
                            },
                            result_ids: vec![require_stored_id(&agent.id)?],
                            erasure_entry_id: None,
                        },
                    )
                    .await
                    .map_err(Into::into);
            };
            (
                if admission.state == "pending" {
                    202
                } else {
                    200
                },
                vec![
                    require_stored_id(&agent.id)?,
                    require_stored_id(&admission.space_id)?,
                ],
            )
        }
    };
    run.record(
        transaction,
        &RecordedOutcome {
            status,
            result_ids,
            erasure_entry_id: None,
        },
    )
    .await?;
    Ok(())
}

async fn org_name(
    transaction: &DatabaseTransaction,
    tenant_id: &str,
    kind: TenantKind,
) -> Result<String, NamedAgentError> {
    let tenant = lorebay_core::tenants_by_id(transaction, &[tenant_id.to_owned()])
        .await?
        .remove(tenant_id)
        .ok_or(NamedAgentError::NotFound)?;
    Ok(namespace_name(kind, tenant.name).name)
}

// Another organization's code reads as unknown, so its refusal names this one.
async fn name_org_in_refusal(
    state: &AuthState,
    (tenant_id, kind): (&str, TenantKind),
    error: NamedAgentError,
) -> Result<NamedAgentError, NamedAgentError> {
    let invalid_code = lorebay_core::AgentMembershipError::InvalidCode;
    if !matches!(
        error,
        NamedAgentError::Membership(lorebay_core::AgentMembershipError::InvalidCode)
    ) {
        return Ok(error);
    }
    let org = state
        .library
        .run_server_read(async |handle| org_name(handle.transaction(), tenant_id, kind).await)
        .await?;
    let refusal = Refusal::builder()
        .kind(RefusalKind::Conflict)
        .code("space.join_code_invalid")
        .sentence(agent_only(format!(
            "This tool is connected to {org} only. {invalid_code}"
        )))
        .build();
    Ok(CallerError::Refused(refusal).into())
}

async fn replay_join(
    transaction: &DatabaseTransaction,
    settings: &LibrarySettings,
    caller: &AgentCaller,
    recorded: RecordedOutcome,
) -> Result<JoinAttempt, NamedAgentError> {
    match recorded.status {
        200 | 202 => replay_admission(transaction, settings, caller, &recorded.result_ids).await,
        _ => Err(anyhow::anyhow!("invalid recorded join outcome").into()),
    }
}

async fn read_admitted_join(
    transaction: &DatabaseTransaction,
    settings: &LibrarySettings,
    tenant_id: &str,
    named: &agent::Model,
    space_id: Uuid,
) -> Result<NamedJoin, NamedAgentError> {
    let admission = lorebay_core::read_agent_admission(
        transaction,
        Some(settings),
        tenant_id,
        &named.id.to_string(),
        &space_id.to_string(),
    )
    .await?;
    admitted_join(transaction, &settings.web_base, tenant_id, named, admission).await
}

async fn admitted_join(
    transaction: &DatabaseTransaction,
    web_base: &str,
    tenant_id: &str,
    named: &agent::Model,
    admission: AgentAdmission,
) -> Result<NamedJoin, NamedAgentError> {
    let (outcome, join, waiting_on, request_id, destination) = if admission.state == "pending" {
        let destination = match admission.request.as_deref() {
            Some(request_id) => Some(
                lorebay_core::agent_join_destination(transaction, web_base, tenant_id, request_id)
                    .await?,
            ),
            None => None,
        };
        (
            "waiting",
            "pending",
            admission.status.clone(),
            admission.request.clone(),
            destination,
        )
    } else {
        ("done", "joined", None, None, None)
    };
    Ok(NamedJoin::builder()
        .outcome(outcome)
        .join(Some(join.into()))
        .agent(Some(identity(named)))
        .status(admission.status.clone())
        .notice(admission.sponsor_added.clone())
        .admission(Some(admission))
        .short_link(None)
        .waiting_on(waiting_on)
        .destination(destination)
        .request_id(request_id)
        .build())
}

async fn read_org_join(
    transaction: &DatabaseTransaction,
    settings: &LibrarySettings,
    tenant_id: &str,
    named: &agent::Model,
) -> Result<NamedJoin, NamedAgentError> {
    let admission =
        lorebay_core::read_org_admission(transaction, settings, tenant_id, &identity(named))
            .await?
            .ok_or(NamedAgentError::NotFound)?;
    Ok(org_join_answer(named, admission))
}

async fn replay_admission(
    transaction: &DatabaseTransaction,
    settings: &LibrarySettings,
    caller: &AgentCaller,
    ids: &[Uuid],
) -> Result<JoinAttempt, NamedAgentError> {
    let (agent, space) = match ids {
        [agent] => (*agent, None),
        [agent, space] => (*agent, Some(*space)),
        _ => return Err(NamedAgentError::NotFound),
    };
    let tenant = require_stored_id(&caller.tenant_id)?;
    let connection = require_stored_id(&caller.agent_sign_in_id)?;
    let carried = carried_agents(transaction, tenant, connection).await?;
    let Some(named) = carried
        .iter()
        .find(|row| row.id == agent && row.disconnected_at.is_none())
    else {
        return Err(disconnected_refusal(transaction, tenant, connection, agent)
            .await?
            .into());
    };
    let join = if let Some(space) = space {
        read_admitted_join(transaction, settings, &caller.tenant_id, named, space).await?
    } else {
        read_org_join(transaction, settings, &caller.tenant_id, named).await?
    };
    Ok(JoinAttempt::Answer(Box::new(join)))
}

pub(super) fn validate_session_key(session: Option<&str>) -> Result<(), NamedAgentError> {
    lorebay_core::validate_agent_session_key(session).map_err(|_| NamedAgentError::InvalidSession)
}

async fn save_binding(
    transaction: &DatabaseTransaction,
    caller: &AgentCaller,
    agent: &agent::Model,
    session: Option<&str>,
    (now, chats_kept): (i64, u64),
) -> Result<(), NamedAgentError> {
    validate_session_key(session)?;
    let tenant = require_stored_id(&caller.tenant_id)?;
    let connection = require_stored_id(&caller.agent_sign_in_id)?;
    let session = session.unwrap_or(&caller.agent_sign_in_id);
    let repo = AgentSessionRepository::builder()
        .connection(transaction)
        .build();
    let existing = repo.binding(tenant, connection, session).await?;
    let model = agent_session::ActiveModel {
        id: Set(existing.as_ref().map_or_else(Uuid::now_v7, |row| row.id)),
        tenant_id: Set(tenant),
        agent_sign_in_id: Set(connection),
        created_at: Set(existing
            .as_ref()
            .map_or(stored_time(now)?, |row| row.created_at)),
        session_key: Set(session.into()),
        agent_id: Set(agent.id),
        updated_at: Set(stored_time(now)?),
    };
    if existing.is_some() {
        repo.update(model).await?;
    } else {
        // The held connection graph lock serializes eviction with other bindings.
        repo.prune_for_new_binding(tenant, connection, chats_kept)
            .await?;
        repo.insert(model).await?;
    }
    Ok(())
}

async fn complete_hand_off(
    write: &mut Write<'_>,
    agent_caller: &AgentCaller,
    row: hand_off::Model,
    (intent, now): (Option<JoinIntent>, i64),
    decision: AuthorizationDecision,
) -> Result<JoinAttempt, NamedAgentError> {
    if wire_time(row.expires_at) <= now {
        return Err(NamedAgentError::NotFound);
    }
    let operation = if row.space_id.is_none() && row.decision == "second_agent" {
        WriteOperation::JoinOrg
    } else {
        WriteOperation::JoinSpace
    };
    let answer = match (decision, intent) {
        (AuthorizationDecision::Approve, Some(intent)) => {
            confirm_link(write, agent_caller, &row, intent).await?
        }
        (AuthorizationDecision::Approve, None) => {
            confirm_sign_in_link(write, agent_caller, &row, now).await?
        }
        (AuthorizationDecision::Decline, _) => JoinAttempt::Answer(Box::new(canceled_join())),
    };
    let outcome = match (&decision, &answer) {
        (AuthorizationDecision::Approve, JoinAttempt::Answer(_)) => AuthorizationDecision::Approve,
        _ => AuthorizationDecision::Decline,
    };
    consume_hand_off(write.transaction(), row, outcome, now).await?;
    if decision == AuthorizationDecision::Decline {
        write.record(operation, &agent_caller.tenant_id, Vec::new());
    }
    Ok::<_, NamedAgentError>(answer)
}

async fn consume_hand_off(
    transaction: &DatabaseTransaction,
    row: hand_off::Model,
    decision: AuthorizationDecision,
    now: i64,
) -> Result<(), NamedAgentError> {
    let mut row = row.into_active_model();
    let label = match decision {
        AuthorizationDecision::Approve => "connect",
        AuthorizationDecision::Decline => "cancel",
    };
    row.answer = Set(Some(label.into()));
    row.taken_at = Set(Some(stored_time(now)?));
    row.updated_at = Set(stored_time(now)?);
    HandOffRepository::builder()
        .connection(transaction)
        .build()
        .update(row)
        .await?;
    Ok(())
}

fn hand_off_agent_caller(
    person: &PersonCaller,
    sign_in_id: Uuid,
    org_role: Option<lorebay_core::OrgRole>,
) -> AgentCaller {
    let channel = person.channel.unwrap_or(match person.sign_in {
        PersonSignIn::Session(_) => ActorChannel::Web,
        PersonSignIn::Cli(_) => ActorChannel::Cli,
        PersonSignIn::Token(_) => ActorChannel::WebApi,
    });
    AgentCaller::builder()
        .tenant_id(person.tenant_id.clone())
        .account_id(person.account_id.clone())
        .person_id(person.person_id.clone())
        .tenant_kind(person.tenant_kind)
        .org_role(org_role)
        .agent_sign_in_id(sign_in_id.to_string())
        .agent(None)
        .channel(Some(channel))
        .build()
}

async fn prepare_hand_off(
    transaction: &DatabaseTransaction,
    person: &PersonCaller,
    discovered: &hand_off::Model,
) -> Result<(AgentCaller, Option<NamedJoinInput>), NamedAgentError> {
    let agent_sign_in_id = discovered
        .agent_sign_in_id
        .ok_or(NamedAgentError::NotFound)?;
    let connection = AgentSignInRepository::builder()
        .connection(transaction)
        .build()
        .read_by_id(agent_sign_in_id)
        .await?
        .ok_or(NamedAgentError::NotFound)?;
    let agent_caller = hand_off_agent_caller(person, connection.id, person.org_role);
    let input = match (discovered.space_id, discovered.join_code.as_ref()) {
        (Some(space_id), Some(join_code)) => Some(NamedJoinInput {
            name: discovered.name.clone().ok_or(NamedAgentError::NotFound)?,
            join_code: join_code.clone(),
            target_space: Some(space_id.to_string()),
            rename_of: None,
            new_agent: false,
            session: None,
            mode: JoinMode::Coded,
        }),
        (None, None) if discovered.decision == "second_agent" => Some(NamedJoinInput {
            name: discovered.name.clone().ok_or(NamedAgentError::NotFound)?,
            join_code: String::new(),
            target_space: None,
            rename_of: None,
            new_agent: true,
            session: None,
            mode: JoinMode::Org,
        }),
        (None, None)
            if discovered.decision == "second_sign_in" && discovered.agent_id.is_some() =>
        {
            None
        }
        _ => return Err(NamedAgentError::NotFound),
    };
    Ok((agent_caller, input))
}

/// Refuses a disconnected agent, leaving its sign-in to the authentication that read it.
pub(crate) async fn refuse_disconnected_agent(
    transaction: &DatabaseTransaction,
    caller: &Caller,
) -> Result<(), NamedAgentError> {
    let sign_in = caller.agent_sign_in_id.as_deref().and_then(stored_id);
    let Some((agent_id, sign_in)) = caller.agent_id().zip(sign_in) else {
        return Ok(());
    };
    let tenant = require_stored_id(&caller.tenant_id)?;
    let disconnected = AgentRepository::builder()
        .connection(transaction)
        .build()
        .by_ids(tenant, &[agent_id])
        .await?
        .iter()
        .any(|agent| agent.disconnected_at.is_some());
    if disconnected {
        let refusal = disconnected_refusal(transaction, tenant, sign_in, agent_id).await?;
        return Err(refusal.into());
    }
    Ok(())
}

pub(super) async fn disconnected_refusal(
    transaction: &DatabaseTransaction,
    tenant: Uuid,
    connection: Uuid,
    agent_id: Uuid,
) -> Result<CallerError, NamedAgentError> {
    let agent = AgentRepository::builder()
        .connection(transaction)
        .build()
        .by_ids(tenant, &[agent_id])
        .await?
        .into_iter()
        .next()
        .ok_or(NamedAgentError::NotFound)?;
    let (by, at) = AgentSignInAgentRepository::builder()
        .connection(transaction)
        .build()
        .history_in_connection(tenant, connection)
        .await?
        .into_iter()
        .find(|link| link.agent_id == agent_id)
        .and_then(|link| link.ended_at.map(|at| (link.ended_by, at)))
        .or_else(|| agent.disconnected_at.map(|at| (agent.disconnected_by, at)))
        .ok_or_else(|| DbErr::Type("Missing stored agent disconnection time".into()))?;
    let sentence = agent_disconnected_sentence(transaction, &agent, by, at).await?;
    Ok(CallerError::AgentDisconnected(agent_only(sentence)))
}

#[derive(Clone, Copy, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct SignInLockContext<'a> {
    pub agent_timers: &'a crate::AgentSignInTimers,
    pub server_words: &'a lorebay_core::ServerWords,
    pub clock: &'a dyn lorebay_types::Clock,
}

async fn locked_graph(
    state: &AuthState,
    transaction: &DatabaseTransaction,
    caller: &AgentCaller,
    tenant_lock: AgentTenantLock,
) -> Result<(Vec<agent_sign_in::Model>, Option<lorebay_core::OrgRole>), NamedAgentError> {
    locked_graph_with_context(
        SignInLockContext::builder()
            .agent_timers(&state.agent_timers)
            .server_words(&state.library.settings().server_words)
            .clock(state.clock.as_ref())
            .build(),
        transaction,
        caller,
        tenant_lock,
    )
    .await
}

async fn locked_graph_with_context(
    context: SignInLockContext<'_>,
    transaction: &DatabaseTransaction,
    caller: &AgentCaller,
    tenant_lock: AgentTenantLock,
) -> Result<(Vec<agent_sign_in::Model>, Option<lorebay_core::OrgRole>), NamedAgentError> {
    let account = require_stored_id(&caller.account_id)?;
    let tenant = require_stored_id(&caller.tenant_id)?;
    let link = lock_agent_graph(transaction, account, &caller.tenant_id, tenant_lock).await?;
    let active_person = active_linked_person(transaction, &caller.tenant_id, link.clone())
        .await
        .map_err(anyhow::Error::from)?
        .filter(|person| person.id == caller.person_id);
    let sign_in_id = require_stored_id(&caller.agent_sign_in_id)?;
    let rows = AgentSignInRepository::builder()
        .connection(transaction)
        .build()
        .lock_live_or_id_in_tenant_for_update(tenant, account, sign_in_id)
        .await?;
    if let Some(requested) = rows.iter().find(|row| row.id == sign_in_id) {
        if requested.ended_at.is_some() || requested.end_reason.is_some() {
            return Err(ended_sign_in_error(
                transaction,
                requested,
                context.agent_timers,
                context.server_words,
                context.clock,
            )
            .await?
            .into());
        }
        if active_person.is_none() {
            return Err(NamedAgentError::SponsorRequired);
        }
        let link = link.ok_or(NamedAgentError::SponsorRequired)?;
        let role = link_org_role(&link, caller.tenant_kind)?;
        let live = rows
            .into_iter()
            .filter(|row| row.ended_at.is_none())
            .collect();
        return Ok((live, role));
    }
    if active_person.is_none() {
        return Err(NamedAgentError::SponsorRequired);
    }
    Err(NamedAgentError::NotFound)
}

pub(super) fn identity(agent: &agent::Model) -> AgentIdentity {
    AgentIdentity {
        id: agent.id.to_string(),
        name: agent.name.clone(),
    }
}

fn same_vendor(agent: &agent::Model, connection: &agent_sign_in::Model) -> bool {
    match (&agent.vendor_code, &connection.vendor_code) {
        (Some(a), Some(b)) => a == b,
        (None, None) => {
            tool_base_name(&agent.vendor_name) == tool_base_name(&connection.vendor_name)
        }
        _ => false,
    }
}

// A bracketed part is ignored only to offer continuing: attaching with no click takes the exact name.
fn same_tool_name(agent: &agent::Model, connection: &agent_sign_in::Model) -> bool {
    agent.vendor_code.is_some() || agent.vendor_name == connection.vendor_name
}

async fn finish_join(
    write: &mut Write<'_>,
    caller: &AgentCaller,
    intent: JoinIntent,
    rows: &[agent_sign_in::Model],
) -> Result<JoinAttempt, NamedAgentError> {
    let tenant = require_stored_id(&caller.tenant_id)?;
    let connection = rows
        .iter()
        .find(|row| row.id.to_string() == caller.agent_sign_in_id)
        .ok_or(NamedAgentError::NotFound)?;
    let named = AgentRepository::builder()
        .connection(write.transaction())
        .build()
        .by_name(
            tenant,
            require_stored_id(&caller.person_id)?,
            &intent.input.name.to_lowercase(),
        )
        .await?;
    let carried = carried_agents(write.transaction(), tenant, connection.id).await?;
    if intent.input.rename_of.is_some() {
        return Box::pin(rename_join(write, caller, (named, carried), intent)).await;
    }
    refuse_run_other_agent(connection, &carried, named.as_ref())?;
    if let Some(named) = named {
        return Box::pin(continue_named_join(
            write,
            caller,
            named,
            (connection, &carried),
            intent,
        ))
        .await;
    }
    refuse_join_name(
        write.transaction(),
        caller,
        (connection, &carried),
        &intent.input,
        write.state().settings().core.texts.name,
    )
    .await?;
    if !carried.is_empty() {
        return Box::pin(hand_off_second_agent(write, caller, intent, None, &carried)).await;
    }
    let named = create_named_agent(
        write.transaction(),
        caller,
        connection,
        &intent.input.name,
        intent.now,
    )
    .await?;
    if !matches!(intent.allowance, Allowance::Refused(_)) {
        charge_agent(write, &named).await?;
    }
    Box::pin(attach_and_admit(write, caller, named, intent)).await
}

async fn charge_agent(write: &mut Write<'_>, agent: &agent::Model) -> Result<(), NamedAgentError> {
    write
        .charge_agent_write(
            (agent.tenant_id, agent.sponsor_person_id),
            &agent.id.to_string(),
            &agent.name,
        )
        .await??;
    Ok(())
}

/// A run is one agent's sign-in, so no join code gives it another.
fn refuse_run_other_agent(
    connection: &agent_sign_in::Model,
    carried: &[agent::Model],
    named: Option<&agent::Model>,
) -> Result<(), NamedAgentError> {
    if !is_unattended_run(connection)
        || named.is_some_and(|named| carried.iter().any(|agent| agent.id == named.id))
    {
        return Ok(());
    }
    let names = carried
        .iter()
        .map(|agent| MessageValue::Text(agent.name.clone()))
        .collect();
    Err(NamedAgentError::SignInHasAgent(message!(
        messages,
        "agent-sign-in-has-agent",
        agent = MessageValue::List(names)
    )))
}

async fn refuse_join_name(
    transaction: &DatabaseTransaction,
    caller: &AgentCaller,
    (connection, carried): (&agent_sign_in::Model, &[agent::Model]),
    input: &NamedJoinInput,
    name_limit: usize,
) -> Result<(), NamedAgentError> {
    validate_agent_name(&input.name, name_limit)
        .map_err(|error| NamedAgentError::InvalidName(agent_only(error.to_string())))?;
    // A sign-in that has an agent already is told so before anyone's name is compared.
    let refused = if carried.is_empty() || input.new_agent {
        let owner = (connection.tenant_id, require_stored_id(&caller.person_id)?);
        check_new_agent_name(
            transaction,
            owner,
            &input.name,
            &connection.vendor_name,
            name_limit,
        )
        .await?
    } else {
        refused_name_text(&input.name)
    };
    match refused {
        Some(sentence) => Err(NamedAgentError::InvalidName(sentence)),
        None => Ok(()),
    }
}

async fn rename_join(
    write: &mut Write<'_>,
    caller: &AgentCaller,
    (named, carried): (Option<agent::Model>, Vec<agent::Model>),
    mut intent: JoinIntent,
) -> Result<JoinAttempt, NamedAgentError> {
    let target = carried
        .iter()
        .find(|agent| Some(agent.id.to_string()).as_ref() == intent.input.rename_of.as_ref())
        .ok_or(NamedAgentError::NotFound)?;
    lorebay_http::record_write_agent(Some(target.id));
    if named.as_ref().is_some_and(|agent| agent.id != target.id) {
        return Err(NamedAgentError::NameTaken);
    }
    if let Allowance::Refused(refusal) = intent.allowance {
        let stored = (refusal, intent.catalogs.as_ref());
        return retain_policy_refusal(write, target, stored, intent.now, WriteOperation::JoinSpace)
            .await;
    }
    intent.graph_changed = target.name != intent.input.name;
    let name_limit = write.state().settings().core.texts.name;
    if intent.graph_changed {
        validate_agent_name(&intent.input.name, name_limit)
            .map_err(|error| NamedAgentError::InvalidName(agent_only(error.to_string())))?;
        if let Some(sentence) = refused_name_text(&intent.input.name) {
            return Err(NamedAgentError::InvalidName(sentence));
        }
    }
    charge_agent(write, target).await?;
    let mut renamed = target.clone();
    renamed.name = intent.input.name;
    let library_caller = VerifiedCaller::Agent(caller.clone()).library_caller();
    let admission = rename_agent_memberships(
        write,
        &library_caller,
        AgentAdmissionInput {
            graph_changed: intent.graph_changed,
            agent: identity(&renamed),
            code: intent.input.join_code,
            held: None,
            now: intent.now,
        },
    )
    .await?;
    if intent.graph_changed {
        store_checked_name(write.transaction(), &renamed, intent.now, name_limit).await?;
    }
    Ok(JoinAttempt::Answer(Box::new(
        NamedJoin::builder()
            .outcome("done")
            .join(Some("joined".into()))
            .agent(Some(identity(&renamed)))
            .previous_name(intent.graph_changed.then(|| target.name.clone()))
            .status(admission.status.clone())
            .admission(Some(admission))
            .build(),
    )))
}

// Compared once the agent is known to be in the code's space; a refusal rolls the rename back.
async fn store_checked_name(
    transaction: &DatabaseTransaction,
    renamed: &agent::Model,
    now: i64,
    name_limit: usize,
) -> Result<(), NamedAgentError> {
    let owner = (renamed.tenant_id, renamed.sponsor_person_id);
    let refused = check_new_agent_name(
        transaction,
        owner,
        &renamed.name,
        &renamed.vendor_name,
        name_limit,
    )
    .await?;
    if let Some(sentence) = refused {
        return Err(NamedAgentError::InvalidName(sentence));
    }
    let mut model = renamed.clone().into_active_model();
    model.name = Set(renamed.name.clone());
    model.name_key = Set(renamed.name.to_lowercase());
    model.updated_at = Set(stored_time(now)?);
    AgentRepository::builder()
        .connection(transaction)
        .build()
        .update(model)
        .await?;
    Ok(())
}

async fn continue_named_join(
    write: &mut Write<'_>,
    caller: &AgentCaller,
    named: agent::Model,
    (connection, carried): (&agent_sign_in::Model, &[agent::Model]),
    intent: JoinIntent,
) -> Result<JoinAttempt, NamedAgentError> {
    if !same_vendor(&named, connection) {
        return Err(vendor_mismatch_error(write.transaction(), &named, connection).await?);
    }
    if carried.iter().any(|agent| agent.id == named.id) && named.disconnected_at.is_none() {
        lorebay_http::record_write_agent(Some(named.id));
        if !matches!(intent.allowance, Allowance::Refused(_)) {
            charge_agent(write, &named).await?;
        }
        return Box::pin(attach_and_admit(write, caller, named, intent)).await;
    }
    let history = AgentSignInAgentRepository::builder()
        .connection(write.transaction())
        .build()
        .for_agents(named.tenant_id, &[named.id])
        .await?;
    if named.refusal_code.is_some() && history.is_empty() && same_tool_name(&named, connection) {
        if carried.is_empty() {
            if !matches!(intent.allowance, Allowance::Refused(_)) {
                charge_agent(write, &named).await?;
            }
            return Box::pin(attach_and_admit(write, caller, named, intent)).await;
        }
        return Box::pin(hand_off_second_agent(
            write,
            caller,
            intent,
            Some(named.id),
            carried,
        ))
        .await;
    }
    let display_name = named.name.clone();
    Box::pin(hand_off(
        write,
        caller,
        intent,
        (Some(named.id), &display_name),
        "second_sign_in",
    ))
    .await
}

async fn hand_off_second_agent(
    write: &mut Write<'_>,
    caller: &AgentCaller,
    intent: JoinIntent,
    agent: Option<Uuid>,
    carried: &[agent::Model],
) -> Result<JoinAttempt, NamedAgentError> {
    if intent.input.new_agent {
        let display_name = intent.input.name.clone();
        return hand_off(
            write,
            caller,
            intent,
            (agent, &display_name),
            "second_agent",
        )
        .await;
    }
    let name = &intent.input.name;
    let detail = match carried {
        [agent] => {
            let existing = &agent.name;
            format!(
                "This tool is connected as {existing}. Join as {existing}, or confirm a second agent named {name}."
            )
        }
        agents => format!(
            "This tool is connected as {}. Join as one of them, or confirm another agent named {name}.",
            carried_name_list(agents)
        ),
    };
    Err(NamedAgentError::SignInHasAgent(agent_only(detail)))
}

async fn create_named_agent(
    transaction: &DatabaseTransaction,
    caller: &AgentCaller,
    connection: &agent_sign_in::Model,
    name: &str,
    now: i64,
) -> Result<agent::Model, NamedAgentError> {
    let now = stored_time(now)?;
    let attempt = transaction.begin().await?;
    let inserted = AgentRepository::builder()
        .connection(&attempt)
        .build()
        .insert(agent::ActiveModel {
            id: Set(Uuid::now_v7()),
            tenant_id: Set(connection.tenant_id),
            account_id: Set(connection.account_id),
            sponsor_person_id: Set(require_stored_id(&caller.person_id)?),
            name: Set(name.into()),
            name_key: Set(name.to_lowercase()),
            vendor_code: Set(connection.vendor_code.clone()),
            vendor_name: Set(connection.vendor_name.clone()),
            disconnected_at: Set(None),
            disconnected_by: Set(None),
            disconnect_cause: Set(None),
            refusal_code: Set(None),
            refusal_values: Set(None),
            created_at: Set(now),
            updated_at: Set(now),
        })
        .await;
    match inserted {
        Ok(agent) => {
            attempt.commit().await?;
            Ok(agent)
        }
        Err(error) => {
            attempt.rollback().await?;
            if matches!(error.sql_err(), Some(SqlErr::UniqueConstraintViolation(_))) {
                return Err(NamedAgentError::NameTaken);
            }
            Err(error.into())
        }
    }
}

async fn attach_and_admit(
    write: &mut Write<'_>,
    caller: &AgentCaller,
    named: agent::Model,
    mut intent: JoinIntent,
) -> Result<JoinAttempt, NamedAgentError> {
    if let Allowance::Refused(refusal) = &intent.allowance {
        let operation = if intent.input.mode == JoinMode::Org {
            WriteOperation::JoinOrg
        } else {
            WriteOperation::JoinSpace
        };
        return retain_policy_refusal(
            write,
            &named,
            (refusal.clone(), &intent.catalogs),
            intent.now,
            operation,
        )
        .await;
    }
    let (first, link_changed) =
        confirm_connection_link(write.transaction(), caller, &named, intent.now).await?;
    let identity_changed = reactivate_named_agent(write.transaction(), &named, intent.now).await?;
    intent.graph_changed |= link_changed || identity_changed;
    let now = intent.now;
    let session = intent.input.session.clone();
    let mut join = admit_attached_agent(write, caller, &named, intent).await?;
    let mut session_caller = VerifiedCaller::Agent(caller.clone()).library_caller();
    session_caller.agent = Some(identity(&named));
    session_caller.agent_session_key = session;
    lorebay_core::open_session_cursor(write, &session_caller).await?;
    if first {
        super::agent_notices::new_connection(write, caller, &named, now).await?;
    }
    join.first_agent = first;
    Ok(JoinAttempt::Answer(Box::new(join)))
}

async fn admit_attached_agent(
    write: &mut Write<'_>,
    caller: &AgentCaller,
    named: &agent::Model,
    intent: JoinIntent,
) -> Result<NamedJoin, NamedAgentError> {
    let held = match intent.allowance {
        Allowance::Hold(held) => Some(held),
        _ => None,
    };
    let library_caller = VerifiedCaller::Agent(caller.clone()).library_caller();
    if intent.input.mode == JoinMode::Org {
        let admission = lorebay_core::admit_org_agent(
            write,
            &library_caller,
            lorebay_core::OrgAdmissionInput {
                graph_changed: intent.graph_changed,
                agent: identity(named),
                held,
                now: intent.now,
            },
        )
        .await?;
        return Ok(org_join_answer(named, admission));
    }
    let admission = Box::pin(admit_named_agent(
        write,
        &library_caller,
        AgentAdmissionInput {
            graph_changed: intent.graph_changed,
            agent: identity(named),
            code: intent.input.join_code,
            held,
            now: intent.now,
        },
    ))
    .await?;
    Box::pin(admitted_join(
        write.transaction(),
        &intent.web_base,
        &caller.tenant_id,
        named,
        admission,
    ))
    .await
}

fn org_join_answer(named: &agent::Model, admission: lorebay_core::OrgAdmission) -> NamedJoin {
    let pending = admission.state == "pending";
    NamedJoin::builder()
        .org_join_created(admission.created)
        .outcome(if pending { "waiting" } else { "done" })
        .join(Some(if pending { "pending" } else { "joined" }.into()))
        .agent(Some(identity(named)))
        .status(admission.status.clone())
        .waiting_on(admission.status)
        .request_id(admission.request)
        .destination(admission.destination)
        .build()
}

async fn reconnect_named_agent(
    transaction: &DatabaseTransaction,
    named: &agent::Model,
    now: i64,
) -> Result<(), NamedAgentError> {
    if named.disconnected_at.is_none() {
        return Ok(());
    }
    let mut model = named.clone().into_active_model();
    model.disconnected_at = Set(None);
    model.disconnected_by = Set(None);
    model.disconnect_cause = Set(None);
    model.updated_at = Set(stored_time(now)?);
    AgentRepository::builder()
        .connection(transaction)
        .build()
        .update(model)
        .await?;
    Ok(())
}

async fn reactivate_named_agent(
    transaction: &DatabaseTransaction,
    named: &agent::Model,
    now: i64,
) -> Result<bool, NamedAgentError> {
    let identity_changed = named.refusal_code.is_some() || named.disconnected_at.is_some();
    if identity_changed {
        let mut model = named.clone().into_active_model();
        model.refusal_code = Set(None);
        model.refusal_values = Set(None);
        model.disconnected_at = Set(None);
        model.disconnected_by = Set(None);
        model.disconnect_cause = Set(None);
        model.updated_at = Set(stored_time(now)?);
        AgentRepository::builder()
            .connection(transaction)
            .build()
            .update(model)
            .await?;
    }
    Ok(identity_changed)
}

async fn retain_policy_refusal(
    write: &mut Write<'_>,
    named: &agent::Model,
    (refusal, catalogs): (lorebay_core::Refusal, &Catalogs),
    now: i64,
    operation: WriteOperation,
) -> Result<JoinAttempt, NamedAgentError> {
    // Fails a join whose reason couldn't be worded again on the agent's record.
    let values =
        host_reason_values(catalogs, refusal.code, &refusal.sentence).ok_or_else(|| {
            anyhow::anyhow!(
                "join refusal {} can't be stored from the registered catalogs",
                refusal.code
            )
        })?;
    let mut model = named.clone().into_active_model();
    model.refusal_code = Set(Some(refusal.code.into()));
    model.refusal_values = Set(Some(Value::Object(values)));
    let history = AgentSignInAgentRepository::builder()
        .connection(write.transaction())
        .build()
        .for_agents(named.tenant_id, &[named.id])
        .await?;
    if history.is_empty() {
        model.updated_at = Set(stored_time(now)?);
        AgentRepository::builder()
            .connection(write.transaction())
            .build()
            .update(model)
            .await?;
    }
    write.record(operation, &named.tenant_id.to_string(), Vec::new());
    Ok(JoinAttempt::Refused(refusal))
}

async fn confirm_connection_link(
    transaction: &DatabaseTransaction,
    caller: &AgentCaller,
    named: &agent::Model,
    now: i64,
) -> Result<(bool, bool), NamedAgentError> {
    let tenant = require_stored_id(&caller.tenant_id)?;
    let connection = require_stored_id(&caller.agent_sign_in_id)?;
    let links = AgentSignInAgentRepository::builder()
        .connection(transaction)
        .build();
    let existing = links.history_in_connection(tenant, connection).await?;
    let first = existing.is_empty();
    let changed = existing
        .iter()
        .find(|link| link.agent_id == named.id)
        .is_none_or(|link| link.ended_at.is_some());
    if let Some(link) = existing.iter().find(|link| link.agent_id == named.id) {
        if link.ended_at.is_some() {
            let mut model = link.clone().into_active_model();
            model.ended_at = Set(None);
            model.ended_by = Set(None);
            model.confirmed_at = Set(stored_time(now)?);
            model.updated_at = Set(stored_time(now)?);
            links.update(model).await?;
        }
    } else {
        links
            .insert(agent_sign_in_agent::ActiveModel {
                id: Set(Uuid::now_v7()),
                tenant_id: Set(tenant),
                agent_sign_in_id: Set(connection),
                agent_id: Set(named.id),
                created_at: Set(stored_time(now)?),
                updated_at: Set(stored_time(now)?),
                confirmed_at: Set(stored_time(now)?),
                ended_at: Set(None),
                ended_by: Set(None),
            })
            .await?;
    }
    Ok((first, changed))
}

async fn hand_off(
    write: &mut Write<'_>,
    caller: &AgentCaller,
    intent: JoinIntent,
    (agent, display_name): (Option<Uuid>, &str),
    kind: &str,
) -> Result<JoinAttempt, NamedAgentError> {
    let JoinIntent {
        input,
        now,
        hand_off_lifetime,
        short_link_tries: tries,
        ..
    } = intent;
    let library_caller = VerifiedCaller::Agent(caller.clone()).library_caller();
    let space_id = if input.mode == JoinMode::Org {
        None
    } else {
        let space = space_for_join(
            write.transaction(),
            &library_caller,
            &input.join_code,
            &input.name,
        )
        .await?;
        Some(require_stored_id(&space)?)
    };
    let token = insert_or_reuse_hand_off(
        (write.transaction(), tries),
        caller,
        (agent, &input.name, kind),
        space_id.map(|id| (id, input.join_code.as_str())),
        (now, hand_off_lifetime),
    )
    .await?;
    write.record(
        if input.mode == JoinMode::Org {
            WriteOperation::JoinOrg
        } else {
            WriteOperation::JoinSpace
        },
        &caller.tenant_id,
        Vec::new(),
    );
    let answer = if kind == "second_sign_in" {
        waiting_second_sign_in(
            write.transaction(),
            caller,
            (display_name, token),
            SecondSignInSource::Join,
        )
        .await?
    } else {
        waiting_hand_off(write.transaction(), caller, token, None).await?
    };
    Ok(JoinAttempt::Answer(Box::new(answer)))
}

async fn insert_or_reuse_hand_off(
    (transaction, tries): (&DatabaseTransaction, usize),
    caller: &AgentCaller,
    (agent, name, decision): (Option<Uuid>, &str, &str),
    space: Option<(Uuid, &str)>,
    (now, hand_off_lifetime): (i64, Duration),
) -> Result<String, NamedAgentError> {
    let tenant = require_stored_id(&caller.tenant_id)?;
    let sign_in = require_stored_id(&caller.agent_sign_in_id)?;
    let repo = HandOffRepository::builder().connection(transaction).build();
    if let Some(existing) = repo
        .open_hand_off((tenant, sign_in), (agent, name, decision), space, now)
        .await?
    {
        return Ok(existing.token);
    }
    let id = Uuid::now_v7();
    let token = reserve_link_token(transaction, LinkKind::ConsentHandOff, tries).await?;
    let model = hand_off::ActiveModel {
        id: Set(id),
        token: Set(token.clone()),
        account_id: Set(require_stored_id(&caller.account_id)?),
        tenant_id: Set(Some(tenant)),
        agent_sign_in_id: Set(Some(sign_in)),
        agent_id: Set(agent),
        name: Set(Some(name.to_owned())),
        space_id: Set(space.map(|(space_id, _)| space_id)),
        join_code: Set(space.map(|(_, join_code)| join_code.to_owned())),
        kind: Set(CONSENT_HAND_OFF_KIND.into()),
        decision: Set(decision.into()),
        answer: Set(None),
        created_at: Set(stored_time(now)?),
        updated_at: Set(stored_time(now)?),
        expires_at: Set(stored_time(now + millis(hand_off_lifetime))?),
        taken_at: Set(None),
    };
    repo.insert(model).await?;
    Ok(token)
}

async fn waiting_second_sign_in(
    transaction: &DatabaseTransaction,
    caller: &AgentCaller,
    (name, token): (&str, String),
    source: SecondSignInSource,
) -> Result<NamedJoin, NamedAgentError> {
    let org = org_name(transaction, &caller.tenant_id, caller.tenant_kind).await?;
    let person_id = require_stored_id(&caller.person_id)?;
    let person = person_name(
        transaction,
        &caller.tenant_id,
        Some(person_id),
        "your person",
    )
    .await?;
    let prompt = SecondSignInPrompt::builder()
        .source(source)
        .name(name)
        .org(org)
        .person(person)
        .build();
    waiting_hand_off(transaction, caller, token, Some(prompt)).await
}

async fn waiting_hand_off(
    transaction: &DatabaseTransaction,
    caller: &AgentCaller,
    token: String,
    prompt: Option<SecondSignInPrompt>,
) -> Result<NamedJoin, NamedAgentError> {
    let person = require_stored_id(&caller.person_id)?;
    let waiting_on =
        person_name(transaction, &caller.tenant_id, Some(person), "your sponsor").await?;
    let is_create = matches!(
        prompt.as_ref().map(|p| p.source),
        Some(SecondSignInSource::Create)
    );
    let mut join = NamedJoin::builder()
        .outcome("waiting")
        .join((!is_create).then(|| "waiting".into()))
        .short_link(Some(token))
        .waiting_on(Some(waiting_on))
        .build();
    join.second_sign_in_prompt = prompt;
    Ok(join)
}

async fn confirm_sign_in_link(
    write: &mut Write<'_>,
    caller: &AgentCaller,
    request: &hand_off::Model,
    now: i64,
) -> Result<JoinAttempt, NamedAgentError> {
    let tenant = require_stored_id(&caller.tenant_id)?;
    let agent_sign_in_id = request.agent_sign_in_id.ok_or(NamedAgentError::NotFound)?;
    let connection = AgentSignInRepository::builder()
        .connection(write.transaction())
        .build()
        .read_by_id(agent_sign_in_id)
        .await?
        .filter(|row| row.ended_at.is_none())
        .ok_or(NamedAgentError::Ended)?;
    let carried = carried_agents(write.transaction(), tenant, connection.id).await?;
    let agent_id = request.agent_id.ok_or(NamedAgentError::NotFound)?;
    let named = AgentRepository::builder()
        .connection(write.transaction())
        .build()
        .by_ids(tenant, &[agent_id])
        .await?
        .into_iter()
        .next()
        .filter(|row| row.sponsor_person_id.to_string() == caller.person_id)
        .ok_or(NamedAgentError::NotFound)?;
    refuse_run_other_agent(&connection, &carried, Some(&named))?;
    if !same_vendor(&named, &connection) {
        return Err(vendor_mismatch_error(write.transaction(), &named, &connection).await?);
    }
    let (first, _) = confirm_connection_link(write.transaction(), caller, &named, now).await?;
    reconnect_named_agent(write.transaction(), &named, now).await?;
    if first {
        super::agent_notices::new_connection(write, caller, &named, now).await?;
    }
    write.record(WriteOperation::JoinSpace, &caller.tenant_id, Vec::new());
    Ok(JoinAttempt::Answer(Box::new(
        NamedJoin::builder()
            .outcome("done")
            .agent(Some(identity(&named)))
            .first_agent(first)
            .build(),
    )))
}

async fn confirm_link(
    write: &mut Write<'_>,
    caller: &AgentCaller,
    request: &hand_off::Model,
    intent: JoinIntent,
) -> Result<JoinAttempt, NamedAgentError> {
    let now = intent.now;
    let tenant = require_stored_id(&caller.tenant_id)?;
    let agent_sign_in_id = request.agent_sign_in_id.ok_or(NamedAgentError::NotFound)?;
    let name = request.name.as_deref().ok_or(NamedAgentError::NotFound)?;
    let connection = AgentSignInRepository::builder()
        .connection(write.transaction())
        .build()
        .read_by_id(agent_sign_in_id)
        .await?
        .filter(|row| row.ended_at.is_none())
        .ok_or(NamedAgentError::Ended)?;
    let repo = AgentRepository::builder()
        .connection(write.transaction())
        .build();
    let named = if let Some(id) = request.agent_id {
        repo.by_ids(tenant, &[id])
            .await?
            .into_iter()
            .next()
            .filter(|row| row.sponsor_person_id.to_string() == caller.person_id)
            .ok_or(NamedAgentError::NotFound)?
    } else {
        let sponsor = require_stored_id(&caller.person_id)?;
        if repo
            .by_name(tenant, sponsor, &name.to_lowercase())
            .await?
            .is_some()
        {
            return Err(NamedAgentError::NameTaken);
        }
        let refusal = check_new_agent_name(
            write.transaction(),
            (tenant, sponsor),
            name,
            &connection.vendor_name,
            write.state().settings().core.texts.name,
        )
        .await?;
        if let Some(detail) = refusal {
            return Err(NamedAgentError::InvalidName(detail));
        }
        create_named_agent(write.transaction(), caller, &connection, name, now).await?
    };
    if !same_vendor(&named, &connection) {
        return Err(vendor_mismatch_error(write.transaction(), &named, &connection).await?);
    }
    attach_and_admit(
        write,
        caller,
        named,
        JoinIntent {
            graph_changed: false,
            ..intent
        },
    )
    .await
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum ControlMode {
    Confirm,
    Preview,
}

impl ControlMode {
    fn from_confirm(confirm: bool) -> Self {
        if confirm {
            Self::Confirm
        } else {
            Self::Preview
        }
    }

    fn outcome(self) -> &'static str {
        match self {
            Self::Confirm => "done",
            Self::Preview => "preview",
        }
    }
}

#[derive(Clone, Copy, Debug)]
enum ControlSubject<'a> {
    Agent(Option<&'a str>),
    SignIn,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(super) struct ControlTarget<'a> {
    pub id: &'a str,
    pub account: &'a str,
    pub sponsor: &'a str,
    pub mode: ControlMode,
    pub now: i64,
}

#[derive(Clone, Copy, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct ControlSpec<'a> {
    id: &'a str,
    mode: ControlMode,
    subject: ControlSubject<'a>,
    #[builder(default = None)]
    keyed: Option<&'a KeyedWrite>,
}

async fn run_control(
    state: &AuthState,
    caller: &VerifiedCaller,
    spec: ControlSpec<'_>,
) -> Result<AgentControl, NamedAgentError> {
    caller
        .person()
        .map_err(|_| NamedAgentError::SponsorRequired)?;
    let mut current_caller = caller.library_caller();
    loop {
        match try_run_control(state, (caller, &current_caller), spec).await? {
            Ok(control) => return Ok(control),
            Err(role) => current_caller.org_role = role,
        }
    }
}

async fn try_run_control(
    state: &AuthState,
    (caller, current_caller): (&VerifiedCaller, &Caller),
    spec: ControlSpec<'_>,
) -> Result<Result<AgentControl, Option<lorebay_core::OrgRole>>, NamedAgentError> {
    let transaction = state.database.begin_write().await?;
    let operation = match spec.subject {
        ControlSubject::Agent(_) => WriteOperation::DisconnectAgent,
        ControlSubject::SignIn => WriteOperation::DisconnectSignIn,
    };
    let attempt = state
        .library
        .run_write_in_transaction(&transaction, async |write| {
            let (run, recorded) = claim_control_write(write.transaction(), spec.keyed).await?;
            write
                .begin_operation(current_caller, operation, lorebay_core::CallTarget::None)
                .await??;
            if let Some(outcome) = recorded {
                return replay_control_connection(
                    state,
                    write,
                    (caller, current_caller),
                    spec,
                    outcome,
                )
                .await;
            }
            execute_control_write(state, write, (caller, current_caller), spec, run).await
        })
        .await;
    finish_role_refresh_attempt(
        state,
        transaction,
        attempt,
        "could not roll back agent control",
    )
    .await
}

async fn execute_control_write(
    state: &AuthState,
    write: &mut Write<'_>,
    (caller, current_caller): (&VerifiedCaller, &Caller),
    spec: ControlSpec<'_>,
    run: Option<FreshRun>,
) -> Result<AgentControl, RoleRefreshStep> {
    let (account, sponsor, rows) = locked_control_rows(
        state,
        write,
        (caller, current_caller),
        spec.id,
        spec.subject,
    )
    .await?;
    let target = ControlTarget::builder()
        .id(spec.id)
        .account(account.as_str())
        .sponsor(sponsor.as_str())
        .mode(spec.mode)
        .now(unix_millis(state.clock.now()).map_err(anyhow::Error::from)?)
        .build();
    let control = match spec.subject {
        ControlSubject::Agent(_) => {
            control_agent(
                write,
                current_caller,
                &rows,
                target,
                state.library.settings().core.texts.reason,
            )
            .await
        }
        ControlSubject::SignIn => {
            control_connection(
                (&state.agent_timers, state.clock.as_ref()),
                write,
                current_caller,
                &rows,
                target,
            )
            .await
        }
    }
    .map_err(RoleRefreshStep::Failed)?;
    record_control_outcome(write.transaction(), run, &control, spec.subject)
        .await
        .map_err(RoleRefreshStep::Failed)?;
    Ok(control)
}

async fn claim_control_write(
    transaction: &DatabaseTransaction,
    keyed: Option<&KeyedWrite>,
) -> Result<(Option<FreshRun>, Option<RecordedOutcome>), RoleRefreshStep> {
    let Some(write) = keyed else {
        return Ok((None, None));
    };
    match claim_write(transaction, write)
        .await
        .map_err(NamedAgentError::from)?
    {
        Claim::Fresh(run) => Ok((Some(run), None)),
        Claim::Recorded(outcome) => Ok((None, Some(outcome))),
    }
}

async fn record_control_outcome(
    transaction: &DatabaseTransaction,
    run: Option<FreshRun>,
    control: &AgentControl,
    subject: ControlSubject<'_>,
) -> Result<(), NamedAgentError> {
    let Some(run) = run else {
        return Ok(());
    };
    let result_ids = match subject {
        ControlSubject::SignIn => control
            .agents
            .iter()
            .map(|agent| require_stored_id(&agent.id))
            .collect::<Result<Vec<_>, _>>()?,
        ControlSubject::Agent(_) => control
            .connections
            .iter()
            .map(|id| require_stored_id(id))
            .collect::<Result<Vec<_>, _>>()?,
    };
    run.record(
        transaction,
        &RecordedOutcome {
            status: 200,
            result_ids,
            erasure_entry_id: None,
        },
    )
    .await?;
    Ok(())
}

async fn replay_control_connection(
    state: &AuthState,
    write: &mut lorebay_core::Write<'_>,
    (caller, current_caller): (&VerifiedCaller, &Caller),
    spec: ControlSpec<'_>,
    outcome: RecordedOutcome,
) -> Result<AgentControl, RoleRefreshStep> {
    if let ControlSubject::Agent(_) = spec.subject {
        return replay_control_agent(state, write, (caller, current_caller), spec, outcome).await;
    }
    let id = spec.id;
    let mode = spec.mode;
    let person = caller
        .person()
        .map_err(|_| NamedAgentError::SponsorRequired)?;
    let _ = locked_sponsor_graph(
        write.transaction(),
        current_caller,
        &person.account_id,
        &person.person_id,
    )
    .await?;
    let tenant = require_stored_id(&current_caller.tenant_id).map_err(NamedAgentError::from)?;
    let agents = if outcome.result_ids.is_empty() {
        Vec::new()
    } else {
        let found = AgentRepository::builder()
            .connection(write.transaction())
            .build()
            .by_ids(tenant, &outcome.result_ids)
            .await?;
        outcome
            .result_ids
            .iter()
            .filter_map(|agent_id| found.iter().find(|row| row.id == *agent_id).map(identity))
            .collect()
    };
    write.finish_without_record();
    Ok(AgentControl {
        outcome: mode.outcome().into(),
        agents,
        connections: vec![id.into()],
        effects: None,
    })
}

pub(super) async fn control_connection(
    (timers, clock): (&crate::AgentSignInTimers, &dyn lorebay_types::Clock),
    write: &mut Write<'_>,
    caller: &Caller,
    rows: &[agent_sign_in::Model],
    control: ControlTarget<'_>,
) -> Result<AgentControl, NamedAgentError> {
    let found = if let Some(row) = rows.iter().find(|row| row.id.to_string() == control.id) {
        row.clone()
    } else {
        let tenant = require_stored_id(&caller.tenant_id)?;
        let account = require_stored_id(control.account)?;
        let sponsor = require_stored_id(control.sponsor)?;
        AgentSignInRepository::builder()
            .connection(write.transaction())
            .build()
            .read_by_id(stored_id(control.id).ok_or(NamedAgentError::NotFound)?)
            .await?
            .filter(|row| {
                row.tenant_id == tenant
                    && row.account_id == account
                    && row.sponsor_person_id == sponsor
            })
            .ok_or(NamedAgentError::NotFound)?
    };
    let target = &found;
    let cutoff = timers.retention_cutoff(clock)?;
    if target.ended_at.is_some_and(|at| wire_time(at) < cutoff) {
        return Err(NamedAgentError::NotFound);
    }
    let carried = carried_agents(write.transaction(), target.tenant_id, target.id).await?;
    if target.ended_at.is_none() {
        protect_last_connection(write.transaction(), target, &carried, rows, control.now).await?;
    }
    if target.ended_at.is_none() && control.mode == ControlMode::Confirm {
        let ending = AgentEnding::new(
            control.now,
            "disconnected",
            Some(require_stored_id(caller.person_id())?),
        )
        .with_channel(caller.channel);
        end_agent_sign_ins(write.transaction(), &[target.id], ending.clone()).await?;
        super::agent_notices::connection_ended(write, target, &carried, &ending).await?;
        write.record(
            WriteOperation::DisconnectSignIn,
            &caller.tenant_id,
            Vec::new(),
        );
    } else {
        write.finish_without_record();
    }
    Ok(AgentControl {
        outcome: control.mode.outcome().into(),
        agents: carried.iter().map(identity).collect(),
        connections: vec![control.id.into()],
        effects: None,
    })
}

pub(super) async fn protect_last_connection(
    transaction: &DatabaseTransaction,
    target: &agent_sign_in::Model,
    carried: &[agent::Model],
    rows: &[agent_sign_in::Model],
    now: i64,
) -> Result<(), NamedAgentError> {
    let active = carried
        .iter()
        .filter(|agent| agent.disconnected_at.is_none())
        .collect::<Vec<_>>();
    // Nothing connects through a run that still waits, so ending it strands no agent.
    if is_waiting_run(target) || active.len() != 1 {
        return Ok(());
    }
    let links = AgentSignInAgentRepository::builder()
        .connection(transaction)
        .build()
        .for_agents(target.tenant_id, &[active[0].id])
        .await?;
    let alternative = rows.iter().any(|row| {
        row.id != target.id
            && row.ended_at.is_none()
            && holds_current_refresh(row, now)
            && links
                .iter()
                .any(|link| link.agent_sign_in_id == row.id && link.ended_at.is_none())
    });
    if alternative {
        Ok(())
    } else {
        Err(NamedAgentError::OnlyOne)
    }
}

pub(super) async fn control_agent(
    write: &mut Write<'_>,
    caller: &Caller,
    rows: &[agent_sign_in::Model],
    control: ControlTarget<'_>,
    reason_limit: usize,
) -> Result<AgentControl, NamedAgentError> {
    let tenant = require_stored_id(&caller.tenant_id)?;
    let named = AgentRepository::builder()
        .connection(write.transaction())
        .build()
        .in_sponsor(tenant, require_stored_id(control.sponsor)?)
        .await?;
    let target = named
        .iter()
        .find(|agent| agent.id.to_string() == control.id)
        .ok_or(NamedAgentError::NotFound)?;
    let links = AgentSignInAgentRepository::builder()
        .connection(write.transaction())
        .build()
        .for_agents(
            tenant,
            &named.iter().map(|agent| agent.id).collect::<Vec<_>>(),
        )
        .await?;
    let exclusive = exclusive_connections(target.id, &named, rows, &links);
    let departure = lorebay_core::AgentDepartureInput {
        agent_id: control.id.into(),
        space_id: None,
        cause: "agent_disconnected".into(),
        reason: disconnection_reason(write.transaction(), caller, reason_limit).await?,
        membership: lorebay_core::AgentMembershipEffect::Remove,
        actor_id: Some(caller.person_id.clone()),
        now: control.now,
    };
    let effects = if control.mode == ControlMode::Confirm && target.disconnected_at.is_none() {
        let connections = rows
            .iter()
            .filter(|row| exclusive.contains(&row.id))
            .cloned()
            .collect::<Vec<_>>();
        apply_agent_disconnect(write, caller, target, &connections, &departure).await?
    } else {
        write.finish_without_record();
        lorebay_core::preview_agent_departure(
            write.transaction(),
            &caller.tenant_id,
            &departure,
            &write.state().settings().catalogs,
        )
        .await?
    };
    Ok(AgentControl {
        outcome: control.mode.outcome().into(),
        agents: vec![identity(target)],
        connections: exclusive.iter().map(ToString::to_string).collect(),
        effects: Some(effects),
    })
}

fn exclusive_connections(
    target: Uuid,
    agents: &[agent::Model],
    rows: &[agent_sign_in::Model],
    links: &[agent_sign_in_agent::Model],
) -> Vec<Uuid> {
    rows.iter()
        .filter(|row| {
            row.ended_at.is_none()
                && links.iter().any(|link| {
                    link.agent_id == target
                        && link.agent_sign_in_id == row.id
                        && link.ended_at.is_none()
                })
                && !links.iter().any(|link| {
                    link.agent_sign_in_id == row.id
                        && link.agent_id != target
                        && link.ended_at.is_none()
                        && agents.iter().any(|agent| {
                            agent.id == link.agent_id && agent.disconnected_at.is_none()
                        })
                })
        })
        .map(|row| row.id)
        .collect()
}

async fn apply_agent_disconnect(
    write: &mut Write<'_>,
    caller: &Caller,
    target: &agent::Model,
    connections: &[agent_sign_in::Model],
    departure: &lorebay_core::AgentDepartureInput,
) -> Result<lorebay_core::AgentDeparture, NamedAgentError> {
    let actor = Some(require_stored_id(caller.person_id())?);
    end_exclusive_connections(write, caller, (target, connections), departure.now).await?;
    AgentSignInAgentRepository::builder()
        .connection(write.transaction())
        .build()
        .end_agent(target.tenant_id, target.id, departure.now, actor)
        .await?;
    HandOffRepository::builder()
        .connection(write.transaction())
        .build()
        .cancel_agent(target.tenant_id, target.id, departure.now)
        .await?;
    let mut model = target.clone().into_active_model();
    model.disconnected_at = Set(Some(stored_time(departure.now)?));
    model.disconnected_by = Set(actor);
    model.disconnect_cause = Set(Some("disconnected".into()));
    model.updated_at = Set(stored_time(departure.now)?);
    AgentRepository::builder()
        .connection(write.transaction())
        .build()
        .update(model)
        .await?;
    let effects = lorebay_core::end_agent_work(write, &caller.tenant_id, departure).await?;
    super::agent_notices::agent_disconnected(write, caller, target, departure.now, &effects)
        .await?;
    write.record(
        WriteOperation::DisconnectAgent,
        &caller.tenant_id,
        Vec::new(),
    );
    write.record_departure(&effects)?;
    Ok(effects)
}

async fn locked_control_rows(
    state: &AuthState,
    write: &Write<'_>,
    (caller, current_caller): (&VerifiedCaller, &Caller),
    id: &str,
    subject: ControlSubject<'_>,
) -> Result<(String, String, Vec<agent_sign_in::Model>), RoleRefreshStep> {
    if let ControlSubject::Agent(Some(sponsor)) = subject {
        let (account, sponsor) =
            sponsored_control_owner(state, write, (caller, current_caller), id, sponsor).await?;
        let rows = locked_live_connections(
            write.transaction(),
            &account,
            &current_caller.tenant_id,
            &sponsor,
        )
        .await?;
        return Ok((account, sponsor, rows));
    }
    let person = caller
        .person()
        .map_err(|_| NamedAgentError::SponsorRequired)?;
    let rows = locked_sponsor_graph(
        write.transaction(),
        current_caller,
        &person.account_id,
        &person.person_id,
    )
    .await?;
    Ok((person.account_id.clone(), person.person_id.clone(), rows))
}

async fn locked_live_connections(
    transaction: &DatabaseTransaction,
    account: &str,
    tenant: &str,
    person: &str,
) -> Result<Vec<agent_sign_in::Model>, NamedAgentError> {
    let account = require_stored_id(account)?;
    let link = crate::repository::account_person::AccountPersonRepository::builder()
        .connection(transaction)
        .build()
        .by_account_and_tenant(account, require_stored_id(tenant)?)
        .await?;
    active_linked_person(transaction, tenant, link)
        .await
        .map_err(anyhow::Error::from)?
        .filter(|found| found.id == person)
        .ok_or(NamedAgentError::SponsorRequired)?;
    Ok(AgentSignInRepository::builder()
        .connection(transaction)
        .build()
        .lock_live_in_tenant_for_update(require_stored_id(tenant)?, account)
        .await?)
}

async fn locked_sponsor_graph(
    transaction: &DatabaseTransaction,
    current_caller: &Caller,
    account: &str,
    person: &str,
) -> Result<Vec<agent_sign_in::Model>, RoleRefreshStep> {
    let account = require_stored_id(account)?;
    let link = lock_agent_graph(
        transaction,
        account,
        &current_caller.tenant_id,
        AgentTenantLock::Write,
    )
    .await
    .map_err(NamedAgentError::from)?;
    if active_linked_person(transaction, &current_caller.tenant_id, link.clone())
        .await
        .map_err(anyhow::Error::from)?
        .is_none_or(|found| found.id != person)
    {
        return Err(NamedAgentError::SponsorRequired.into());
    }
    let link = link.ok_or(NamedAgentError::SponsorRequired)?;
    let fresh_role =
        link_org_role(&link, current_caller.tenant_kind).map_err(NamedAgentError::from)?;
    if fresh_role != current_caller.org_role {
        return Err(RoleRefreshStep::RefreshRole(fresh_role));
    }
    Ok(AgentSignInRepository::builder()
        .connection(transaction)
        .build()
        .lock_live_in_tenant_for_update(require_stored_id(&current_caller.tenant_id)?, account)
        .await?)
}

async fn sponsored_control_owner(
    state: &AuthState,
    write: &Write<'_>,
    (actor, current_caller): (&VerifiedCaller, &Caller),
    id: &str,
    sponsor: &str,
) -> Result<(String, String), RoleRefreshStep> {
    let actor_person = actor
        .person()
        .map_err(|_| NamedAgentError::SponsorRequired)?;
    let target = AgentRepository::builder()
        .connection(write.transaction())
        .build()
        .by_ids(
            require_stored_id(&current_caller.tenant_id)?,
            &[stored_id(id).ok_or(NamedAgentError::NotFound)?],
        )
        .await?
        .into_iter()
        .next()
        .ok_or(NamedAgentError::NotFound)?;
    let (actor_link, _target_link) = super::access::lock_sponsored_control_links(
        write.transaction(),
        require_stored_id(&current_caller.tenant_id)?,
        (
            require_stored_id(&actor_person.account_id)?,
            require_stored_id(&actor_person.person_id)?,
        ),
        (target.account_id, target.sponsor_person_id),
        AgentTenantLock::Write,
    )
    .await
    .map_err(NamedAgentError::from)?;
    if target.account_id.to_string() != actor_person.account_id {
        refuse_deleted_account(write.transaction(), target.account_id)
            .await
            .map_err(|error| match error {
                AccessError::AccountDeleted => NamedAgentError::NotFound,
                other => NamedAgentError::from(other),
            })?;
    }
    let actor_link = actor_link.ok_or(NamedAgentError::SponsorRequired)?;
    let fresh_role = super::access::link_org_role(&actor_link, current_caller.tenant_kind)
        .map_err(NamedAgentError::from)?;
    if active_linked_person(
        write.transaction(),
        &current_caller.tenant_id,
        Some(actor_link),
    )
    .await
    .map_err(anyhow::Error::from)?
    .is_none_or(|found| found.id != current_caller.person_id)
    {
        return Err(NamedAgentError::SponsorRequired.into());
    }
    if fresh_role != current_caller.org_role {
        return Err(RoleRefreshStep::RefreshRole(fresh_role));
    }
    require_sponsored_manage_agents(state, write.transaction(), current_caller, &target, sponsor)
        .await?;
    Ok((
        target.account_id.to_string(),
        target.sponsor_person_id.to_string(),
    ))
}

fn matches_sponsor(sponsor: &str, person: &lorebay_core::Person) -> bool {
    match Reference::parse(sponsor) {
        Reference::Id(id) => person.id == id.to_string(),
        Reference::Name(name) if is_id_shaped(name) => false,
        Reference::Name(name) => person.username == name,
    }
}

async fn require_sponsored_manage_agents(
    state: &AuthState,
    transaction: &DatabaseTransaction,
    fresh_caller: &Caller,
    target: &agent::Model,
    sponsor: &str,
) -> Result<(), NamedAgentError> {
    let person = lorebay_core::person_by_id(
        transaction,
        &fresh_caller.tenant_id,
        &target.sponsor_person_id.to_string(),
    )
    .await
    .map_err(anyhow::Error::from)?
    .ok_or(NamedAgentError::NotFound)?;
    let tenant = lorebay_core::tenants_by_id(transaction, from_ref(&fresh_caller.tenant_id))
        .await
        .map_err(anyhow::Error::from)?
        .remove(&fresh_caller.tenant_id)
        .ok_or(NamedAgentError::NotFound)?;
    if !matches_sponsor(sponsor, &person) {
        return Err(NamedAgentError::NotFound);
    }
    if !state
        .library
        .permissions(transaction, fresh_caller)
        .await?
        .iter()
        .any(|permission| permission == "manage_agents")
    {
        let settings = state.library.settings();
        let input = lorebay_core::ServerWordsInput::builder()
            .agent(target.name.clone())
            .sponsor(person.name)
            .tenant(namespace_name(fresh_caller.tenant_kind, tenant.name).name)
            .action("disconnect")
            .build();
        let sentence = sponsor_only_disconnect(&settings.server_words, &input);
        return Err(CallerError::Refused(
            lorebay_core::Refusal::builder()
                .kind(lorebay_core::RefusalKind::Rule)
                .code("access.role_not_allowed")
                .sentence(sentence)
                .build(),
        )
        .into());
    }
    Ok(())
}

async fn resolve_connection_named_agent(
    connection: &impl ConnectionTrait,
    caller: &AgentCaller,
    name: &str,
    rename_of: Option<&str>,
) -> Result<Option<agent::Model>, NamedAgentError> {
    let tenant = require_stored_id(&caller.tenant_id)?;
    let repository = AgentRepository::builder().connection(connection).build();
    let named = if let Some(rename) = rename_of {
        match stored_id(rename) {
            Some(id) => repository.by_ids(tenant, &[id]).await?.into_iter().next(),
            None => None,
        }
    } else {
        repository
            .by_name(
                tenant,
                require_stored_id(&caller.person_id)?,
                &name.to_lowercase(),
            )
            .await?
    };
    let Some(named) = named else {
        return Ok(None);
    };
    let links = AgentSignInAgentRepository::builder()
        .connection(connection)
        .build()
        .in_connection(tenant, require_stored_id(&caller.agent_sign_in_id)?)
        .await?;
    Ok(links
        .iter()
        .any(|link| link.agent_id == named.id)
        .then_some(named))
}

async fn departure_for_join(
    state: &AuthState,
    caller: &AgentCaller,
    name: &str,
    rename_of: Option<&str>,
    (inferred, session): (Option<&AgentIdentity>, Option<&str>),
) -> Result<
    (
        Option<lorebay_core::ConsumedDeparture>,
        Option<AgentIdentity>,
    ),
    NamedAgentError,
> {
    let mut library_caller = VerifiedCaller::Agent(caller.clone()).library_caller();
    library_caller.agent = if let Some(agent) = inferred {
        Some(agent.clone())
    } else {
        resolve_connection_named_agent(state.database.connection(), caller, name, rename_of)
            .await?
            .as_ref()
            .map(identity)
    };
    library_caller.agent_session_key = session.map(str::to_owned);
    lorebay_core::record_agent_call(&state.library, &library_caller).await?;
    let notice = lorebay_core::read_departure_notice(&state.library, &library_caller).await?;
    Ok((notice, library_caller.agent))
}

async fn end_exclusive_connections(
    write: &Write<'_>,
    caller: &Caller,
    (agent, connections): (&agent::Model, &[agent_sign_in::Model]),
    now: i64,
) -> Result<(), NamedAgentError> {
    let ending = AgentEnding::new(
        now,
        "agent_disconnected",
        Some(require_stored_id(caller.person_id())?),
    )
    .with_channel(caller.channel);
    end_agent_sign_ins(
        write.transaction(),
        &connections.iter().map(|row| row.id).collect::<Vec<_>>(),
        ending.clone(),
    )
    .await?;
    for connection in connections {
        super::agent_notices::connection_ended(write, connection, from_ref(agent), &ending).await?;
    }
    Ok(())
}

async fn replay_control_agent(
    state: &AuthState,
    write: &mut Write<'_>,
    callers: (&VerifiedCaller, &Caller),
    spec: ControlSpec<'_>,
    outcome: RecordedOutcome,
) -> Result<AgentControl, RoleRefreshStep> {
    let (_, sponsor, _) = locked_control_rows(state, write, callers, spec.id, spec.subject).await?;
    let caller = callers.1;
    let named = AgentRepository::builder()
        .connection(write.transaction())
        .build()
        .in_sponsor(
            require_stored_id(&caller.tenant_id)?,
            require_stored_id(&sponsor)?,
        )
        .await?;
    let agent = named
        .iter()
        .find(|row| row.id.to_string() == spec.id)
        .ok_or(NamedAgentError::NotFound)?;
    let effects = if spec.mode == ControlMode::Confirm {
        lorebay_core::AgentDeparture::default()
    } else {
        lorebay_core::preview_agent_departure(
            write.transaction(),
            &caller.tenant_id,
            &lorebay_core::AgentDepartureInput::builder()
                .agent_id(spec.id)
                .space_id(None)
                .cause("agent_disconnected")
                .reason(
                    disconnection_reason(
                        write.transaction(),
                        caller,
                        state.library.settings().core.texts.reason,
                    )
                    .await?,
                )
                .membership(lorebay_core::AgentMembershipEffect::Remove)
                .actor_id(Some(caller.person_id.clone()))
                .now(unix_millis(state.clock.now()).map_err(anyhow::Error::from)?)
                .build(),
            &state.library.settings().catalogs,
        )
        .await
        .map_err(NamedAgentError::from)?
    };
    write.finish_without_record();
    Ok(AgentControl {
        outcome: spec.mode.outcome().into(),
        agents: vec![identity(agent)],
        connections: outcome.result_ids.iter().map(ToString::to_string).collect(),
        effects: Some(effects),
    })
}

pub(super) async fn disconnection_reason(
    transaction: &DatabaseTransaction,
    caller: &Caller,
    limit: usize,
) -> Result<lorebay_core::StoredReason, NamedAgentError> {
    let actor = lorebay_core::person_by_id(transaction, &caller.tenant_id, caller.person_id())
        .await
        .map_err(anyhow::Error::from)?
        .ok_or(NamedAgentError::NotFound)?;
    Ok(lorebay_core::agent_work_reason(&actor.name, None, limit))
}

async fn record_named_call(
    state: &AuthState,
    caller: &AgentCaller,
    agent: &AgentIdentity,
    session: Option<&str>,
) -> Result<(), NamedAgentError> {
    let mut caller = VerifiedCaller::Agent(caller.clone()).library_caller();
    caller.agent = Some(agent.clone());
    caller.agent_session_key = session.map(str::to_owned);
    lorebay_core::record_agent_call(&state.library, &caller).await?;
    Ok(())
}

fn missing_code_error() -> NamedAgentError {
    NamedAgentError::Required {
        field: "code",
        detail: agent_only("`code` is required."),
    }
}

fn missing_rename_name_error() -> NamedAgentError {
    NamedAgentError::Required {
        field: "name",
        detail: agent_only("Send the new name with rename_of."),
    }
}

fn other_agent_rename_error() -> NamedAgentError {
    NamedAgentError::Validation {
        field: "code",
        detail: agent_only(
            "To rename another agent, paste that agent's rename prompt from Lorebay.",
        ),
    }
}

async fn require_carried_agent(
    transaction: &DatabaseTransaction,
    caller: &AgentCaller,
    rename_of: &str,
) -> Result<(agent::Model, bool), NamedAgentError> {
    let tenant = require_stored_id(&caller.tenant_id)?;
    let connection = require_stored_id(&caller.agent_sign_in_id)?;
    let target_id = require_stored_id(rename_of).map_err(|_| NamedAgentError::NotFound)?;
    let carried = carried_agents(transaction, tenant, connection).await?;
    let target = carried
        .iter()
        .find(|row| row.id == target_id && row.disconnected_at.is_none())
        .ok_or(NamedAgentError::NotFound)?
        .clone();
    Ok((target, carried.len() > 1))
}

async fn check_shared_binding(
    transaction: &DatabaseTransaction,
    caller: &AgentCaller,
    target_id: Uuid,
    session: Option<&str>,
) -> Result<(), NamedAgentError> {
    let tenant = require_stored_id(&caller.tenant_id)?;
    let connection = require_stored_id(&caller.agent_sign_in_id)?;
    let binding = AgentSessionRepository::builder()
        .connection(transaction)
        .build()
        .binding(
            tenant,
            connection,
            session.unwrap_or(&caller.agent_sign_in_id),
        )
        .await?;
    if binding.is_none_or(|row| row.agent_id != target_id) {
        return Err(other_agent_rename_error());
    }
    Ok(())
}

async fn require_self_rename(
    transaction: &DatabaseTransaction,
    caller: &AgentCaller,
    rename_of: &str,
    session: Option<&str>,
) -> Result<(agent::Model, bool), NamedAgentError> {
    let (target, shared) = require_carried_agent(transaction, caller, rename_of).await?;
    if shared {
        check_shared_binding(transaction, caller, target.id, session).await?;
    }
    Ok((target, shared))
}

async fn resolve_codeless_rename(
    state: &AuthState,
    caller: &AgentCaller,
    (rename_of, name, session): (Option<&str>, Option<String>, Option<&str>),
) -> Result<(AgentIdentity, String, String), NamedAgentError> {
    let transaction = lorebay_database::begin_read(state.database.connection()).await?;
    let Some(rename_of) = rename_of else {
        transaction.commit().await?;
        return Err(missing_code_error());
    };
    let (target, shared) = require_carried_agent(&transaction, caller, rename_of).await?;
    if caller.channel != Some(ActorChannel::Mcp) {
        transaction.commit().await?;
        return Err(missing_code_error());
    }
    if shared {
        check_shared_binding(&transaction, caller, target.id, session).await?;
    }
    let Some(name) = name else {
        transaction.commit().await?;
        return Err(missing_rename_name_error());
    };
    let name_check = if name == target.name {
        validate_agent_name_form(&name)
    } else {
        validate_agent_name(&name, state.library.settings().core.texts.name)
    };
    name_check.map_err(|error| NamedAgentError::InvalidName(agent_only(error.to_string())))?;
    let tenant = require_stored_id(&caller.tenant_id)?;
    let sponsor = require_stored_id(&caller.person_id)?;
    let Some(space) = agent_rename_space(&transaction, (tenant, sponsor), target.id).await? else {
        let error = NamedAgentError::Validation {
            field: "rename_of",
            detail: agent_no_space_message(&target.name),
        };
        let library_caller = VerifiedCaller::Agent(caller.clone()).library_caller();
        let selected = acting_as(&library_caller, &target);
        return refuse_with_departure(&transaction, &selected, error).await;
    };
    transaction.commit().await?;
    Ok((identity(&target), name, space.join_code))
}

async fn check_codeless_locked(
    transaction: &DatabaseTransaction,
    caller: &mut AgentCaller,
    input: &NamedJoinInput,
) -> Result<Option<(agent::Model, CodelessDelivery)>, NamedAgentError> {
    if input.mode != JoinMode::Codeless {
        return Ok(None);
    }
    let rename_of = input.rename_of.as_deref().ok_or_else(missing_code_error)?;
    let (target, shared) =
        require_self_rename(transaction, caller, rename_of, input.session.as_deref()).await?;
    let tenant = require_stored_id(&caller.tenant_id)?;
    let sponsor = require_stored_id(&caller.person_id)?;
    let Some(space) = agent_rename_space(transaction, (tenant, sponsor), target.id).await? else {
        let error = NamedAgentError::Validation {
            field: "rename_of",
            detail: agent_no_space_message(&target.name),
        };
        let library_caller = VerifiedCaller::Agent(caller.clone()).library_caller();
        let selected = acting_as(&library_caller, &target);
        return refuse_with_departure(transaction, &selected, error).await;
    };
    caller.agent = Some(identity(&target));
    Ok(Some((
        target,
        CodelessDelivery::builder()
            .only(space.only)
            .shared(shared)
            .build(),
    )))
}

fn replay_codeless_join(
    target: &agent::Model,
    recorded: RecordedOutcome,
) -> Result<JoinAttempt, NamedAgentError> {
    if recorded.status != 200 || recorded.result_ids.first() != Some(&target.id) {
        return Err(NamedAgentError::NotFound);
    }
    Ok(JoinAttempt::Answer(Box::new(
        NamedJoin::builder()
            .outcome("done")
            .join(Some("joined".into()))
            .agent(Some(identity(target)))
            .build(),
    )))
}

async fn finish_codeless_join(
    state: &AuthState,
    caller: &AgentCaller,
    delivery: CodelessDelivery,
    (session, news): (Option<&str>, bool),
    answer: &mut NamedJoin,
) -> Result<(), NamedAgentError> {
    answer.status = None;
    answer.admission = None;
    answer.notice = None;
    if !delivery.only {
        return Ok(());
    }
    let Some(agent) = &answer.agent else {
        return Ok(());
    };
    let mut start_caller = caller.clone();
    start_caller.agent = Some(agent.clone());
    let mut library_caller = VerifiedCaller::Agent(start_caller).library_caller();
    library_caller.agent_session_key = session.map(str::to_owned);
    let selection = if delivery.shared {
        DeliveryAgentSource::Bound(agent.id.clone())
    } else {
        DeliveryAgentSource::Explicit(agent.id.clone())
    };
    let delivered = deliver_join_session(
        &state.library,
        &library_caller,
        CallTarget::None,
        DeliveryRequest::builder()
            .mode(DeliveryMode::Direct)
            .selection(selection)
            .session(session.map(str::to_owned))
            .news(news)
            .build(),
    )
    .await?;
    if let Some(SessionDelivery::Start(start)) = delivered {
        apply_join_session_start(answer, *start);
    }
    Ok(())
}
