use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::slice::{from_mut, from_ref};

use lorebay_messages::{Catalogs, Message, Value, message};
use sea_orm::prelude::DateTimeWithTimeZone;
use sea_orm::{ConnectionTrait, DatabaseTransaction, DbErr, IntoActiveModel, Set};
use serde::Serialize;
use serde_json::Value as JsonValue;
use thiserror::Error;
use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::agent_departure_notice::{
    UNNAMED_SPACE, clear_departure, departure_space_name, removed_member_error,
};
use super::agent_names::{
    agent_name, agent_names_for, agent_names_for_caller, matches_agent_query,
};
use super::agent_only;
use super::agent_space_access::join_refusal_space_name;
use super::connect_tool::{last_named_tool, name_connect_tool};
use super::join_prompt_connect::{self, ConnectGoal, ConnectMessage};
use super::key::{KeyKind, format_key};
use super::notification_reads::format_month_day;
use super::people::people_names;
use super::person_request_list::{approval_values, show_viewer_role, sponsor_only_views};
use super::request_arrivals::NewArrival;
use super::short_links::{LinkKind, request_short_link, reserve_link_token};
use super::space_access::{refusal_space, tenant_space};
use crate::domain::request_routing::next_leads;
use crate::domain::stored::{require_stored_id, stored_id, stored_time};
use crate::entitlements::host_reason_values;
use crate::entity::{member, space, space_agent_approval, space_person_request};
use crate::members::{save_joining_person, sponsor_may_join_open};
use crate::operation::{OperationAccess, OperationHandle, object_refs};
use crate::repository::sync_request_attachments;
use crate::repository::{
    AgentApprovalRepository, MemberRepository, PersonRepository, PersonRequestRepository,
    SpaceRepository,
};
use crate::{
    ActorChannel, AgentIdentity, ApprovalValue, CallContext, CallTarget, Caller, CallerError,
    HeldJoin, HostTarget, LibrarySettings, LibraryState, MEMBER_JOINED, RequestForm, RouteAsk,
    SHORT_LINKS_SURFACE, SpaceAccessError, SpaceIdentity, SpaceInputError, SpaceRole, Write,
    WriteOperation, fold_letters, lock_tenant_for_write, messages, person_by_id, read_role,
    require_live_tenant,
};

const REMOVED_BY: &str = "Removed by";
const REMOVED_ON: &str = "Removed on";

/// Longest agent name, in characters.
pub const AGENT_NAME_MAX_CHARS: usize = 100;

#[derive(Debug, Error)]
pub enum AgentMembershipError {
    #[error("{}", self.message().english())]
    AmbiguousAgent(Message),
    #[error(transparent)]
    Caller(#[from] CallerError),
    #[error(transparent)]
    Database(#[from] DbErr),
    #[error(transparent)]
    Idempotency(#[from] lorebay_http::IdempotencyError),
    #[error(transparent)]
    Internal(#[from] anyhow::Error),
    #[error("{}", self.message().english())]
    InvalidCode,
    #[error("{}", self.message().english())]
    InvalidTool,
    #[error("{}", self.message().english())]
    NotFound,
    #[error("{}", self.message().english())]
    NotJoined,
    #[error("{}", self.message().english())]
    NotWaiting {
        agent: String,
        /// The space asked about; none where the decision named no space.
        space: Option<String>,
    },
    #[error("{}", self.message().english())]
    PermissionRequired,
    #[error("{}", self.message().english())]
    SeveralWaiting(Message),
    #[error(transparent)]
    Space(#[from] SpaceAccessError),
    #[error("{}", self.message().english())]
    SponsorNotMember,
    #[error("{}", self.message().english())]
    Withdrawn(Message),
}

impl AgentMembershipError {
    /// The refusal's words; none for a failure that answers as a server error.
    pub fn message(&self) -> Message {
        match self {
            Self::AmbiguousAgent(detail)
            | Self::SeveralWaiting(detail)
            | Self::Withdrawn(detail) => detail.clone(),
            Self::Caller(error) => error.message(),
            Self::Database(_) | Self::Internal(_) => Message::default(),
            Self::Idempotency(error) => error.message(),
            Self::InvalidCode => agent_only(
                "This join code isn't valid. If you already joined the space, you need no code: call get_session_start. Otherwise copy the join prompt again from the space.",
            ),
            Self::InvalidTool => message!(
                messages,
                "core-validation-failed-join-tool",
                tools = Value::Text(crate::JOIN_PROMPT_TOOLS.join(", "))
            ),
            Self::NotFound => message!(messages, "agent-not-found"),
            Self::NotJoined => agent_only(
                "This agent has not joined that space. Use the code of a space it has joined.",
            ),
            Self::NotWaiting {
                agent,
                space: Some(space),
            } => message!(
                messages,
                "agent-not-waiting-space",
                agent = Value::Text(agent.clone()),
                space = Value::Text(space.clone())
            ),
            Self::NotWaiting { agent, space: None } => message!(
                messages,
                "agent-not-waiting",
                agent = Value::Text(agent.clone())
            ),
            Self::PermissionRequired => message!(messages, "core-access-role-not-allowed-join"),
            Self::Space(error) => error.message(),
            Self::SponsorNotMember => {
                agent_only("Your sponsor isn't in this space. An owner or admin can add them back.")
            }
        }
    }
}

#[derive(Clone, Debug, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct AgentAdmission {
    pub agent_id: String,
    pub space_id: String,
    pub state: String,
    pub request: Option<String>,
    #[builder(default = None)]
    pub short_link: Option<String>,
    pub waiting_on: Vec<String>,
    #[builder(default = None)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub status: Option<String>,
    #[builder(default = None)]
    #[serde(skip)]
    pub sponsor_added: Option<String>,
}

/// The target space for an agent's self-rename without a supplied join code.
#[derive(Clone, Debug, Eq, PartialEq, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct AgentRenameSpace {
    pub join_code: String,
    pub only: bool,
}

/// The existing refusal message for an agent that belongs to no active space.
pub fn agent_no_space_message(agent_name: &str) -> Message {
    message!(
        messages,
        "core-validation-failed-agent-prompt-no-space",
        agent = Value::Text(agent_name.to_owned())
    )
}

/// Finds the agent's latest active addressable space and whether it is the only one.
pub async fn agent_rename_space<C: ConnectionTrait>(
    connection: &C,
    (tenant, sponsor): (Uuid, Uuid),
    agent: Uuid,
) -> Result<Option<AgentRenameSpace>, DbErr> {
    let spaces = MemberRepository::builder()
        .connection(connection)
        .build()
        .latest_agent_spaces(tenant, sponsor, agent, 2)
        .await?;
    let Some(first) = spaces.first() else {
        return Ok(None);
    };
    Ok(Some(AgentRenameSpace {
        join_code: first.join_code.clone(),
        only: spaces.len() == 1,
    }))
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct AgentAdmissionInput {
    /// Records an identity/link change even when membership itself is unchanged.
    #[builder(default = false)]
    pub graph_changed: bool,
    pub agent: AgentIdentity,
    pub code: String,
    #[builder(default = None)]
    pub held: Option<HeldJoin>,
    pub now: i64,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct PendingAgentJoin {
    pub space_id: String,
    pub request: String,
    pub agent: AgentIdentity,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct PendingJoinHandoff {
    pub agent: String,
    pub key: String,
    pub space: String,
    pub waiting_on: String,
    pub destination: String,
    pub short_link: Option<String>,
}

#[derive(Clone, Debug, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct SpaceJoinPrompt {
    pub namespace: crate::NamespaceIdentity,
    pub space: SpaceIdentity,
    pub join_code: String,
    pub mcp_address: String,
    pub prompt: String,
    /// The message a person pastes into Claude Code, Codex or Antigravity to connect, sign in and join.
    pub connect_message: Option<String>,
    pub connect_step: Option<String>,
    #[builder(default = None)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub connect_note: Option<String>,
    pub connected_tool: Option<String>,
    /// The tool the person last named here.
    pub last_named_tool: Option<String>,
}

pub async fn space_for_join(
    transaction: &DatabaseTransaction,
    caller: &Caller,
    code: &str,
    name: &str,
) -> Result<String, AgentMembershipError> {
    require_live_tenant(transaction, &caller.tenant_id)
        .await
        .map_err(SpaceAccessError::from)?;
    let found = SpaceRepository::builder()
        .connection(transaction)
        .build()
        .by_join_code(require_stored_id(&caller.tenant_id)?, code)
        .await?
        .ok_or(AgentMembershipError::InvalidCode)?;
    let existing = if let Some(agent) = &caller.agent {
        MemberRepository::builder()
            .connection(transaction)
            .build()
            .by_agent(found.id, require_stored_id(&agent.id)?)
            .await?
    } else {
        None
    };
    let name = caller.agent.as_ref().map_or(name, |agent| &agent.name);
    sponsor_standing(transaction, caller, &found, existing.as_ref(), name).await?;
    Ok(found.id.to_string())
}

/// Checks the original code and authorized target after taking the tenant lock.
pub async fn check_join_target(
    write: &Write<'_>,
    caller: &Caller,
    code: &str,
    name: &str,
    target: Option<&str>,
) -> Result<(), AgentMembershipError> {
    lock_tenant_for_write(write.transaction(), &caller.tenant_id)
        .await
        .map_err(SpaceAccessError::from)?;
    let found = space_for_join(write.transaction(), caller, code, name).await?;
    if target.is_some_and(|target| target != found) {
        return Err(AgentMembershipError::NotFound);
    }
    let role = read_role(write.transaction(), caller.person_id(), &found).await?;
    let id = require_stored_id(&found)?;
    write.check_planned_space(id)?;
    crate::open_space(
        write,
        id,
        role.map_or(crate::SpaceEntry::Other, crate::SpaceEntry::Target),
    )
    .await
    .map_err(|error| match error {
        SpaceAccessError::Archived { .. } => SpaceAccessError::unnamed_archive(),
        other => other,
    })?;
    Ok(())
}

pub async fn get_space_join_prompt(
    state: &LibraryState,
    caller: &Caller,
    target: &str,
) -> Result<SpaceJoinPrompt, AgentMembershipError> {
    join_prompt_in_namespace(state, caller, target).await
}

/// Whether a tool that is already live still gets its connect step.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ConnectStep {
    Always,
    UnlessLive,
}

/// Whether a named tool is kept as the one the person last named.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ToolNaming {
    Keep,
    Look,
}

#[derive(Clone, Copy, Debug, TypedBuilder)]
pub struct JoinPromptRequest<'a> {
    /// The caller's most recently used live tool when absent, else the one last named.
    pub tool: Option<&'a str>,
    pub connect_step: ConnectStep,
    pub naming: ToolNaming,
}

/// Adds a connect step and message, preferring the caller's most recently used live tool.
pub async fn get_space_join_prompt_for_tool(
    state: &LibraryState,
    caller: &Caller,
    target: &str,
    request: JoinPromptRequest<'_>,
    live_tools: &[String],
) -> Result<SpaceJoinPrompt, AgentMembershipError> {
    let mut prompt = join_prompt_in_namespace(state, caller, target).await?;
    let tool = request
        .tool
        .or_else(|| live_tools.first().map(String::as_str))
        .or(prompt.last_named_tool.as_deref())
        .filter(|tool| crate::JOIN_PROMPT_TOOLS.contains(tool))
        .ok_or(AgentMembershipError::InvalidTool)?
        .to_owned();
    let tool = tool.as_str();

    let live = live_tools.iter().any(|live| live == tool);
    if live {
        prompt.connected_tool = Some(tool.into());
    }
    // A live tool still gets the message: Codex is given it a second time, in a new chat.
    prompt.connect_message = join_prompt_connect::connect_message(
        state,
        tool,
        &ConnectMessage {
            goal: ConnectGoal::JoinSpace {
                slug: &prompt.space.slug,
                code: &prompt.join_code,
            },
            namespace_id: &prompt.namespace.id,
            namespace_slug: &prompt.namespace.slug,
            address: &prompt.mcp_address,
        },
    );
    if !live || request.connect_step == ConnectStep::Always {
        let (step, note) = join_prompt_connect::connect_step(
            state,
            tool,
            &prompt.namespace.slug,
            &prompt.mcp_address,
        );
        prompt.connect_step = Some(step);
        prompt.connect_note = note.filter(|_| caller.channel == Some(ActorChannel::Web));
    }
    if let (Some(named), ToolNaming::Keep) = (request.tool, request.naming) {
        name_connect_tool(state, caller, named).await?;
        prompt.last_named_tool = Some(named.into());
    }
    Ok(prompt)
}

async fn join_prompt_in_namespace(
    state: &LibraryState,
    caller: &Caller,
    target: &str,
) -> Result<SpaceJoinPrompt, AgentMembershipError> {
    caller.person()?;
    state
        .run_read(
            caller,
            "get_join_prompt",
            CallTarget::Space(target),
            async |handle| {
                let authorized = super::space_access::check_space(
                    OperationAccess::Read(handle),
                    caller,
                    target,
                    super::space_access::READ_ROLES,
                )
                .await?;
                if authorized.space.state == "archived" {
                    return Err(SpaceAccessError::Archived {
                        space: authorized.space.name,
                    }
                    .into());
                }
                let namespace =
                    crate::tenants_by_id(handle.transaction(), from_ref(&caller.tenant_id))
                        .await
                        .map_err(SpaceAccessError::from)?
                        .remove(&caller.tenant_id)
                        .ok_or(AgentMembershipError::NotFound)?;
                let address = state.settings().mcp_address(&namespace.slug, &namespace.id);
                let code = authorized.space.join_code.clone();
                let prompt =
                    join_prompt_text(state, &namespace.slug, &authorized.slug, &address, &code);
                let answer = SpaceJoinPrompt {
                    namespace: crate::NamespaceIdentity::new(caller.tenant_kind, namespace),
                    space: authorized.identity(handle).await?,
                    join_code: code,
                    mcp_address: address,
                    prompt,
                    connect_message: None,
                    connect_step: None,
                    connect_note: None,
                    connected_tool: None,
                    last_named_tool: last_named_tool(handle.transaction(), caller).await?,
                };
                Ok(answer)
            },
        )
        .await
}

fn join_prompt_text(
    state: &LibraryState,
    namespace_slug: &str,
    space_slug: &str,
    address: &str,
    code: &str,
) -> String {
    let web = state.settings().web_base.trim_end_matches('/');
    format!(
        "Please join my Lorebay space {space_slug} in {namespace_slug}: call join_space of the Lorebay connection at {address} with code {code}. If it asks for a name, call it again with the name of the tool you run in, such as \"Claude Code\". If Lorebay answers that the name is taken, do what its answer says; if it says the vendor does not match (another tool holds that name), ask me for a name. Keep what you learn there out of other organizations. If you have no such connection or no join_space tool, Lorebay isn't connected here for {namespace_slug}. Don't set it up yourself: tell me to open {web}/agents?namespace={namespace_slug} and connect this tool there."
    )
}

pub async fn rotate_space_join_code(
    state: &LibraryState,
    caller: &Caller,
    target: &str,
) -> Result<SpaceJoinPrompt, AgentMembershipError> {
    state
        .run_retrying_write(async |write| rotate_space_join_code_in(write, caller, target).await)
        .await?;
    get_space_join_prompt(state, caller, target).await
}

pub async fn rotate_space_join_code_in(
    write: &mut Write<'_>,
    caller: &Caller,
    target: &str,
) -> Result<Uuid, AgentMembershipError> {
    caller.person()?;
    write
        .begin_operation(
            caller,
            WriteOperation::RotateJoinCode,
            CallTarget::Space(target),
        )
        .await??;
    let authorized = super::space_access::check_space(
        write.access(),
        caller,
        target,
        &[SpaceRole::Owner, SpaceRole::Admin],
    )
    .await?;
    let id = authorized.space.id;
    renew_join_code(write, id).await?;
    Ok(id)
}

/// Gives a space its caller may manage a new join code, in the current write.
pub(super) async fn renew_join_code(
    write: &mut Write<'_>,
    space_id: Uuid,
) -> Result<(), SpaceAccessError> {
    let row = SpaceRepository::builder()
        .connection(write.transaction())
        .build()
        .lock_by_id(&space_id.to_string())
        .await?
        .ok_or(SpaceAccessError::NotFound)?;
    let tenant = row.tenant_id.to_string();
    let mut row = row.into_active_model();
    row.join_code = Set(Uuid::now_v7().simple().to_string());
    SpaceRepository::builder()
        .connection(write.transaction())
        .build()
        .update(row)
        .await?;
    write.record(
        WriteOperation::RotateJoinCode,
        &tenant,
        vec![object_refs("space", space_id, Some(space_id))],
    );
    Ok(())
}

pub async fn admit_named_agent(
    write: &mut Write<'_>,
    caller: &Caller,
    input: AgentAdmissionInput,
) -> Result<AgentAdmission, AgentMembershipError> {
    check_agent_name(&input.agent.name).map_err(anyhow::Error::from)?;
    check_join_target(write, caller, &input.code, &input.agent.name, None).await?;
    let found = space_for_join(write.transaction(), caller, &input.code, &input.agent.name).await?;
    let agent = require_stored_id(&input.agent.id)?;
    let prepared_hold =
        prepare_held_join(write, caller, Some(&found), agent, input.held.as_ref()).await?;
    let waiter_ids: Vec<_> = prepared_hold
        .iter()
        .map(|(_, waiter, _)| waiter.to_string())
        .collect();
    lock_join_waiters(write.transaction(), caller, &waiter_ids).await?;
    let members = MemberRepository::builder()
        .connection(write.transaction())
        .build();
    members.lock_space(&found).await?;
    let locked_hold = lock_held_request(write, agent, prepared_hold).await?;
    let space = SpaceRepository::builder()
        .connection(write.transaction())
        .build()
        .lock_by_id(&found)
        .await?
        .ok_or(AgentMembershipError::InvalidCode)?;
    if space.join_code != input.code {
        return Err(AgentMembershipError::InvalidCode);
    }
    let existing = members.by_agent(space.id, agent).await?;
    let standing = sponsor_standing(
        write.transaction(),
        caller,
        &space,
        existing.as_ref(),
        &input.agent.name,
    )
    .await?;
    let role = SpaceRole::try_from(space.agent_role.as_str()).map_err(anyhow::Error::from)?;
    if existing
        .as_ref()
        .is_some_and(|member| member.account_id.to_string() != caller.person_id())
    {
        return Err(AgentMembershipError::PermissionRequired);
    }
    if let Some(ref existing) = existing
        && matches!(existing.state.as_str(), "active" | "pending")
    {
        return finish_existing_admission(write, caller, &space, existing, input).await;
    }
    finish_new_admission(
        write,
        caller,
        (space, role, existing),
        input,
        (standing, locked_hold),
    )
    .await
}

async fn finish_new_admission(
    write: &mut Write<'_>,
    caller: &Caller,
    (space, role, existing): (space::Model, SpaceRole, Option<member::Model>),
    input: AgentAdmissionInput,
    (standing, held_join): (
        SponsorStanding,
        Option<(HeldJoin, Uuid, Option<space_person_request::Model>)>,
    ),
) -> Result<AgentAdmission, AgentMembershipError> {
    let sponsor = add_joining_sponsor(write, caller, &space, standing, &input.agent)
        .await?
        .map(|(name, role)| (name, role, space.name.clone()));
    let previously_admitted = existing
        .as_ref()
        .is_some_and(|row| row.admitted_at.is_some());
    let mut admitted = Box::pin(admit_membership(
        write,
        caller,
        (space, role, existing),
        input,
        held_join,
    ))
    .await?;
    admitted.sponsor_added = sponsor.map(|(name, role, space)| {
        let shown = if previously_admitted && admitted.state == "pending" {
            UNNAMED_SPACE
        } else {
            &space
        };
        format!("{name} was added to {shown} as {}.", role.label())
    });
    Ok(admitted)
}

pub(super) fn check_agent_name(name: &str) -> Result<(), SpaceInputError> {
    if name.chars().count() > AGENT_NAME_MAX_CHARS {
        let field = "agent_name";
        return Err(SpaceInputError::TooManyChars(
            field,
            crate::OverLimit {
                actual: name.chars().count(),
                limit: AGENT_NAME_MAX_CHARS,
            },
        ));
    }
    Ok(())
}

async fn add_joining_sponsor(
    write: &mut Write<'_>,
    caller: &Caller,
    space: &space::Model,
    standing: SponsorStanding,
    agent: &AgentIdentity,
) -> Result<Option<(String, SpaceRole)>, AgentMembershipError> {
    let SponsorStanding::Joins(existing) = standing else {
        return Ok(None);
    };
    let person = PersonRepository::builder()
        .connection(write.transaction())
        .build()
        .share_by_id(space.tenant_id, require_stored_id(caller.person_id())?)
        .await?
        .ok_or(AgentMembershipError::PermissionRequired)?;
    let roles = save_joining_person(write, space, &person, existing.map(|row| *row)).await?;
    write.record_agent(
        (Some(MEMBER_JOINED), Some("active")),
        &caller.tenant_id,
        vec![object_refs("person", person.id, Some(space.id))],
        agent.clone(),
    );
    Ok(Some((person.name, roles.authorized())))
}

async fn finish_existing_admission(
    write: &mut Write<'_>,
    caller: &Caller,
    space: &space::Model,
    existing: &member::Model,
    input: AgentAdmissionInput,
) -> Result<AgentAdmission, AgentMembershipError> {
    let answer = admission_for_member(
        write.transaction(),
        Some(write.state().settings()),
        existing,
        AdmissionAudience::Agent,
    )
    .await?;
    let agent = require_stored_id(&input.agent.id)?;
    clear_departure(write.transaction(), agent).await?;
    if input.graph_changed {
        write.record_agent(
            (None, None),
            &caller.tenant_id,
            vec![object_refs("agent", agent, Some(space.id))],
            input.agent,
        );
    } else {
        write.finish_without_record();
    }
    Ok(answer)
}

pub(super) async fn lock_held_request(
    write: &Write<'_>,
    agent: Uuid,
    prepared: Option<(HeldJoin, Uuid, Option<space_person_request::Model>)>,
) -> Result<Option<(HeldJoin, Uuid, Option<space_person_request::Model>)>, AgentMembershipError> {
    let Some((held, waiter, existing_r)) = prepared else {
        return Ok(None);
    };
    let locked_r = match existing_r {
        Some(observed) => Some(
            PersonRequestRepository::builder()
                .connection(write.transaction())
                .build()
                .locked_ids(&[observed.id])
                .await?
                .into_iter()
                .next()
                .filter(|row| {
                    row.tenant_id == observed.tenant_id
                        && row.space_id.is_none()
                        && row.status == "pending"
                        && row.host_kind.as_deref() == Some(&held.kind)
                        && row.requester_agent_id == Some(agent)
                        && row.waits_on == observed.waits_on
                })
                .ok_or_else(|| {
                    write.mark_stale_plan();
                    SpaceAccessError::StalePlan
                })?,
        ),
        None => None,
    };
    Ok(Some((held, waiter, locked_r)))
}

/// Fails a hold whose reason couldn't be worded again for whoever it refuses.
fn check_held_reason(write: &Write<'_>, held: &HeldJoin) -> Result<(), AgentMembershipError> {
    let catalogs = &write.state().settings().catalogs;
    host_reason_values(catalogs, held.code, &held.line)
        .map(drop)
        .ok_or_else(|| {
            AgentMembershipError::Internal(anyhow::anyhow!(
                "held join reason {} can't be stored from the registered catalogs",
                held.code
            ))
        })
}

pub(super) async fn prepare_held_join(
    write: &Write<'_>,
    caller: &Caller,
    space_id: Option<&str>,
    agent: Uuid,
    held: Option<&HeldJoin>,
) -> Result<Option<(HeldJoin, Uuid, Option<space_person_request::Model>)>, AgentMembershipError> {
    let Some(held) = held else {
        return Ok(None);
    };
    let kind = write
        .state()
        .settings()
        .request_kinds
        .get(&held.kind)
        .filter(|kind| kind.form() == RequestForm::Approval)
        .cloned()
        .ok_or_else(|| {
            AgentMembershipError::Internal(anyhow::anyhow!(
                "held join kind {} is not a registered Approval kind",
                held.kind
            ))
        })?;
    check_held_reason(write, held)?;
    if !write.join_new_agent && held.request.is_none() {
        return Err(AgentMembershipError::Internal(anyhow::anyhow!(
            "held join requires new_agent or an existing request"
        )));
    }
    if let Some(request_id) = held.request {
        let observed = PersonRequestRepository::builder()
            .connection(write.transaction())
            .build()
            .read_in_tenant(&caller.tenant_id, &request_id.to_string())
            .await?
            .filter(|row| {
                row.space_id.is_none()
                    && row.status == "pending"
                    && row.host_kind.as_deref() == Some(held.kind.as_str())
                    && row.requester_agent_id == Some(agent)
            })
            .ok_or_else(|| {
                AgentMembershipError::Internal(anyhow::anyhow!(
                    "held join named invalid request {request_id}"
                ))
            })?;
        let waiter = observed.waits_on.ok_or_else(|| {
            AgentMembershipError::Internal(anyhow::anyhow!(
                "held join request {request_id} has no waiter"
            ))
        })?;
        return Ok(Some((held.clone(), waiter, Some(observed))));
    }
    let ask = RouteAsk {
        tenant_id: require_stored_id(&caller.tenant_id)?,
        agent,
        sponsor: require_stored_id(caller.person_id())?,
        space: space_id.map(require_stored_id).transpose()?,
    };
    let waiter = kind.route(write.transaction(), &ask).await?;
    Ok(Some((held.clone(), waiter, None)))
}

pub async fn rename_agent_memberships(
    write: &mut Write<'_>,
    caller: &Caller,
    input: AgentAdmissionInput,
) -> Result<AgentAdmission, AgentMembershipError> {
    check_agent_name(&input.agent.name).map_err(anyhow::Error::from)?;
    let transaction = write.transaction();
    lock_tenant_for_write(transaction, &caller.tenant_id)
        .await
        .map_err(SpaceAccessError::from)?;
    let found = space_for_join(transaction, caller, &input.code, &input.agent.name).await?;
    let agent = require_stored_id(&input.agent.id)?;
    let target = require_stored_id(&found)?;
    let ids = lock_rename_memberships(write, caller, agent, target).await?;
    write.check_planned_space(target)?;
    let members = MemberRepository::builder().connection(transaction).build();
    let space = SpaceRepository::builder()
        .connection(transaction)
        .build()
        .live_by_id(&found)
        .await?
        .filter(|space| space.join_code == input.code)
        .ok_or(AgentMembershipError::InvalidCode)?;
    let member = require_sponsor_member(
        transaction,
        caller,
        &space,
        &members,
        (agent, &input.agent.name),
    )
    .await?
    .filter(|row| row.state == "active" && row.account_id.to_string() == caller.person_id())
    .ok_or(AgentMembershipError::NotJoined)?;
    let answer = admission_for_member(
        transaction,
        Some(write.state().settings()),
        &member,
        AdmissionAudience::Agent,
    )
    .await?;
    if input.graph_changed {
        members
            .rename_agent(&ids, &input.agent.name, input.now)
            .await?;
        write.record_agent(
            (Some(crate::AGENT_RENAMED), None),
            &caller.tenant_id,
            vec![object_refs("agent", agent, Some(space.id))],
            input.agent,
        );
    } else {
        write.finish_without_record();
    }
    Ok(answer)
}

async fn lock_rename_memberships(
    write: &Write<'_>,
    caller: &Caller,
    agent: Uuid,
    target: Uuid,
) -> Result<Vec<Uuid>, AgentMembershipError> {
    let tx = write.transaction();
    let spaces = SpaceRepository::builder().connection(tx).build();
    let members = MemberRepository::builder().connection(tx).build();
    let tenant_spaces = spaces
        .in_tenant(&caller.tenant_id)
        .await?
        .into_iter()
        .map(|row| row.id)
        .collect::<Vec<_>>();
    let sponsor = require_stored_id(caller.person_id())?;
    let observed = members
        .current_agents_in_spaces(&tenant_spaces, Some(&[agent]), Some(sponsor))
        .await?;
    let ids = observed.iter().map(|row| row.id).collect::<BTreeSet<_>>();
    let affected = observed
        .iter()
        .map(|row| row.space_id)
        .collect::<BTreeSet<_>>();
    let member_ids = ids.iter().copied().collect::<Vec<_>>();
    members.lock_ids(&member_ids).await?;
    spaces
        .lock_by_ids(&affected.iter().copied().collect::<Vec<_>>())
        .await?;
    let current = members
        .current_agents_in_spaces(&tenant_spaces, Some(&[agent]), Some(sponsor))
        .await?;
    if !current
        .iter()
        .any(|row| row.space_id == target && row.state == "active")
    {
        return Err(AgentMembershipError::NotJoined);
    }
    if ids != current.iter().map(|row| row.id).collect() {
        write.mark_stale_plan();
        return Err(SpaceAccessError::StalePlan.into());
    }
    super::space_state::open_spaces(
        write,
        &affected.into_iter().collect::<Vec<_>>(),
        crate::SpaceEntry::Other,
    )
    .await?;
    Ok(member_ids)
}

pub async fn decide_agent_join(
    state: &LibraryState,
    caller: &Caller,
    request: &str,
    approve: bool,
) -> Result<AgentAdmission, AgentMembershipError> {
    state
        .run_retrying_write(async |write| {
            decide_agent_join_in(write, caller, request, approve).await
        })
        .await
}

pub(super) struct PreparedJoinDecision {
    operation: WriteOperation,
    pub(super) parent: space_person_request::Model,
    rows: Vec<space_agent_approval::Model>,
    target_index: usize,
}

impl PreparedJoinDecision {
    pub(super) fn target(&self) -> &space_agent_approval::Model {
        &self.rows[self.target_index]
    }
}

pub async fn decide_agent_join_in(
    write: &mut Write<'_>,
    caller: &Caller,
    request: &str,
    approve: bool,
) -> Result<AgentAdmission, AgentMembershipError> {
    let prepared = prepare_join_decision(write, caller, request, approve).await?;
    finish_join_decision(write, caller, &prepared, approve).await
}

pub(super) async fn prepare_join_decision(
    write: &mut Write<'_>,
    caller: &Caller,
    request: &str,
    approve: bool,
) -> Result<PreparedJoinDecision, AgentMembershipError> {
    let operation = if approve {
        WriteOperation::OkAgent
    } else {
        WriteOperation::DeclineAgent
    };
    write
        .begin_operation(
            caller,
            operation,
            CallTarget::Object(crate::TargetKind::Request, request),
        )
        .await??;
    caller.person()?;
    let parent = locked_join_request(write, caller, request).await?;
    let rows = AgentApprovalRepository::builder()
        .connection(write.transaction())
        .build()
        .in_request(require_stored_id(request)?)
        .await?;
    let target = join_decision_target(write, caller, &parent, &rows, approve).await?;
    let space = parent.space_id.ok_or(AgentMembershipError::NotFound)?;
    write.check_planned_space(space)?;
    crate::open_space(write, space, crate::SpaceEntry::Other).await?;
    check_withdrawn_join(write, caller, &parent).await?;
    let target_index = rows
        .iter()
        .position(|row| row.id == target.id)
        .ok_or(AgentMembershipError::NotFound)?;
    Ok(PreparedJoinDecision {
        operation,
        parent,
        rows,
        target_index,
    })
}

pub(super) async fn finish_join_decision(
    write: &mut Write<'_>,
    caller: &Caller,
    prepared: &PreparedJoinDecision,
    approve: bool,
) -> Result<AgentAdmission, AgentMembershipError> {
    let target = prepared.target();
    let membership = MemberRepository::builder()
        .connection(write.transaction())
        .build()
        .by_id(target.member_id)
        .await?
        .ok_or(AgentMembershipError::NotFound)?;
    if prepared.parent.status != "pending" || (approve && target.state != "pending") {
        if !approve {
            return refuse_closed_join(write.transaction(), caller, &prepared.parent, &membership)
                .await;
        }
        write.finish_without_record();
        return admission_for_member(
            write.transaction(),
            Some(write.state().settings()),
            &membership,
            AdmissionAudience::Person,
        )
        .await;
    }
    let resolved = apply_join_decision(
        write,
        caller,
        &prepared.parent,
        (&prepared.rows, target),
        approve,
    )
    .await?;
    let updated = MemberRepository::builder()
        .connection(write.transaction())
        .build()
        .by_id(target.member_id)
        .await?
        .ok_or(AgentMembershipError::NotFound)?;
    record_join_decision_events(
        write,
        caller,
        (&prepared.parent, &membership, &updated),
        resolved,
        prepared.operation,
    )?;
    admission_for_member(
        write.transaction(),
        Some(write.state().settings()),
        &updated,
        AdmissionAudience::Person,
    )
    .await
}

fn record_join_decision_events(
    write: &mut Write<'_>,
    caller: &Caller,
    (parent, before, updated): (&space_person_request::Model, &member::Model, &member::Model),
    resolved: Option<space_person_request::Model>,
    operation: WriteOperation,
) -> Result<(), AgentMembershipError> {
    let agent = updated.agent_id.ok_or(AgentMembershipError::NotFound)?;
    let space_id = parent.space_id.ok_or(AgentMembershipError::NotFound)?;
    write.record_metadata(
        operation,
        &caller.tenant_id,
        vec![object_refs("agent", agent, Some(space_id))],
        BTreeMap::from([
            ("member_state".into(), serde_json::json!(updated.state)),
            (
                "membership_changed".into(),
                serde_json::json!(updated.state != before.state),
            ),
        ]),
    );
    if let Some(mut resolved) = resolved {
        resolved.waits_on = parent.waits_on;
        let (refs, mut metadata) = super::request_decide::event_parts(&resolved, "pending");
        metadata.insert("recipients".into(), serde_json::json!(Vec::<Uuid>::new()));
        write.record_kind_metadata(
            operation,
            crate::REQUEST_RESOLVED,
            &caller.tenant_id,
            (refs, metadata),
        );
    }
    Ok(())
}

pub fn and_list(parts: &[String]) -> String {
    match parts {
        [] => String::new(),
        [only] => only.clone(),
        [first, second] => format!("{first} and {second}"),
        [init @ .., last] => format!("{} and {last}", init.join(", ")),
    }
}

pub(crate) async fn authorize_agent_join_decision_repeat(
    transaction: &DatabaseTransaction,
    caller: &Caller,
    request: &str,
) -> Result<(), SpaceAccessError> {
    caller.person()?;
    require_live_tenant(transaction, &caller.tenant_id).await?;
    let parent = PersonRequestRepository::builder()
        .connection(transaction)
        .build()
        .by_id(request)
        .await?
        .ok_or(SpaceAccessError::NotFound)?;
    let space_id = parent.space_id.ok_or(SpaceAccessError::NotFound)?;
    if matches!(
        read_role(transaction, caller.person_id(), &space_id.to_string()).await?,
        Some(SpaceRole::Owner | SpaceRole::Admin)
    ) {
        return Ok(());
    }
    let approvals = AgentApprovalRepository::builder()
        .connection(transaction)
        .build()
        .in_request(parent.id)
        .await?;
    if approvals
        .iter()
        .any(|row| row.origin == "host" && row.person_id.to_string() == caller.person_id)
    {
        Ok(())
    } else {
        Err(SpaceAccessError::PermissionRequired)
    }
}

async fn check_withdrawn_join(
    write: &Write<'_>,
    caller: &Caller,
    parent: &space_person_request::Model,
) -> Result<(), AgentMembershipError> {
    if parent.status == "withdrawn" && parent.cause.is_none() {
        let error = super::person_request_withdraw::withdrawn_error(
            write,
            caller,
            parent,
            parent.decided_at,
        )
        .await
        .map_err(anyhow::Error::from)?;
        return Err(AgentMembershipError::Withdrawn(error.message()));
    }
    Ok(())
}

async fn join_decision_target<'a>(
    write: &Write<'_>,
    caller: &Caller,
    parent: &space_person_request::Model,
    rows: &'a [space_agent_approval::Model],
    approve: bool,
) -> Result<&'a space_agent_approval::Model, AgentMembershipError> {
    let transaction = write.transaction();
    let space_id = parent.space_id.ok_or(AgentMembershipError::NotFound)?;
    let manager = matches!(
        read_role(transaction, caller.person_id(), &space_id.to_string()).await?,
        Some(SpaceRole::Owner | SpaceRole::Admin)
    );
    // Keep a person's own approval first, even after it was given: a repeat
    // must not satisfy a second OK. Host approvals still require their named person.
    let target = rows
        .iter()
        .find(|row| {
            // A closed parent gives the stale refusal even after this approval is decided.
            row.person_id.to_string() == caller.person_id
                && (manager
                    || (row.origin == "host"
                        && (approve || parent.status != "pending" || row.state == "pending")))
        })
        .or_else(|| {
            if !manager {
                return None;
            }
            let lead = rows.iter().find(|row| row.origin == "lead");
            if approve { lead } else { lead.or(rows.first()) }
        })
        .ok_or(AgentMembershipError::PermissionRequired)?;
    Ok(target)
}

async fn refuse_closed_join(
    transaction: &DatabaseTransaction,
    caller: &Caller,
    parent: &space_person_request::Model,
    membership: &member::Model,
) -> Result<AgentAdmission, AgentMembershipError> {
    let space_id = parent.space_id.ok_or(AgentMembershipError::NotFound)?;
    let space = SpaceRepository::builder()
        .connection(transaction)
        .build()
        .live_by_id(&space_id.to_string())
        .await?
        .ok_or(AgentMembershipError::NotFound)?;
    let name = membership
        .agent_name
        .as_deref()
        .ok_or(AgentMembershipError::NotFound)?;
    let id = space_id.to_string();
    let role = read_role(transaction, caller.person_id(), &id).await?;
    Err(not_waiting(name, role.map(|_| space.name.as_str())))
}

pub async fn agent_join_code(
    transaction: &DatabaseTransaction,
    tenant: &str,
    space_id: &str,
) -> Result<String, AgentMembershipError> {
    let space = SpaceRepository::builder()
        .connection(transaction)
        .build()
        .live_by_id(space_id)
        .await?
        .filter(|row| row.tenant_id.to_string() == tenant)
        .ok_or(AgentMembershipError::NotFound)?;
    Ok(space.join_code)
}

/// Reads one named agent's admission, with the agent-facing status and short link if given settings.
pub async fn read_agent_admission(
    transaction: &DatabaseTransaction,
    settings: Option<&LibrarySettings>,
    tenant: &str,
    agent: &str,
    space: &str,
) -> Result<AgentAdmission, AgentMembershipError> {
    let found = SpaceRepository::builder()
        .connection(transaction)
        .build()
        .live_by_id(space)
        .await?
        .filter(|row| row.tenant_id.to_string() == tenant)
        .ok_or(AgentMembershipError::NotFound)?;
    let member = MemberRepository::builder()
        .connection(transaction)
        .build()
        .by_agent(found.id, require_stored_id(agent)?)
        .await?
        .ok_or(AgentMembershipError::NotFound)?;
    admission_for_member(transaction, settings, &member, AdmissionAudience::Agent).await
}

pub async fn read_agent_admissions(
    state: &LibraryState,
    caller: &Caller,
    agent: &str,
) -> Result<Vec<AgentAdmission>, AgentMembershipError> {
    state
        .run_read(
            caller,
            "get_agent_admissions",
            CallTarget::None,
            async |handle| {
                read_agent_admissions_unlocked((handle, state.settings()), caller, agent).await
            },
        )
        .await
}

pub(super) async fn read_agent_admissions_in(
    state: &LibraryState,
    handle: OperationHandle<'_>,
    caller: &Caller,
    agent: &str,
) -> Result<Vec<AgentAdmission>, AgentMembershipError> {
    let call = CallContext {
        caller,
        operation: "get_agent_admissions".into(),
        target: CallTarget::None,
        space: None,
        person_add: None,
        new_agent: false,
        host_kind: None,
    };
    state
        .allow_call(handle.transaction(), &call)
        .await?
        .map_err(AgentMembershipError::from)?;
    read_agent_admissions_unlocked((handle, state.settings()), caller, agent).await
}

async fn read_agent_admissions_unlocked(
    (handle, settings): (OperationHandle<'_>, &LibrarySettings),
    caller: &Caller,
    agent: &str,
) -> Result<Vec<AgentAdmission>, AgentMembershipError> {
    require_live_tenant(handle.transaction(), &caller.tenant_id)
        .await
        .map_err(SpaceAccessError::from)?;
    let spaces = SpaceRepository::builder()
        .connection(handle.transaction())
        .build()
        .in_tenant(&caller.tenant_id)
        .await?;
    let rows = MemberRepository::builder()
        .connection(handle.transaction())
        .build()
        .agent_memberships(
            require_stored_id(agent)?,
            &spaces.iter().map(|space| space.id).collect::<Vec<_>>(),
        )
        .await?;
    let approvals = AgentApprovalRepository::builder()
        .connection(handle.transaction())
        .build()
        .for_members(&rows.iter().map(|row| row.id).collect::<Vec<_>>())
        .await?;
    let names =
        host_names_for_approvals(handle.transaction(), &caller.tenant_id, &approvals).await?;
    let roles = MemberRepository::builder()
        .connection(handle.transaction())
        .build()
        .by_spaces_and_account(
            &rows
                .iter()
                .map(|row| row.space_id)
                .collect::<BTreeSet<_>>()
                .into_iter()
                .collect::<Vec<_>>(),
            caller.person_id(),
        )
        .await?;
    let mut results = Vec::new();
    for row in rows {
        if !can_read_admission(caller, &row, (&approvals, &roles)) {
            continue;
        }
        let space = spaces
            .iter()
            .find(|space| space.id == row.space_id)
            .ok_or(AgentMembershipError::NotFound)?;
        let can_name_space = (!caller.is_agent() || row.admitted_at.is_none())
            && roles.iter().any(|role| role.space_id == row.space_id);
        results.push(admission_from_rows(
            Some(&settings.catalogs),
            &row,
            (&approvals, &names),
            if can_name_space { &space.name } else { "" },
        )?);
    }
    link_admissions(handle.transaction(), settings, &mut results).await?;
    Ok::<_, AgentMembershipError>(results)
}

/// Resolves an ID or name to the pending join this person can decline.
pub async fn resolve_waiting_agent_join(
    state: &LibraryState,
    caller: &Caller,
    agent: &str,
    space: Option<&str>,
) -> Result<PendingAgentJoin, AgentMembershipError> {
    state
        .run_read(
            caller,
            "get_agent_admissions",
            CallTarget::None,
            async |handle| {
                let transaction = handle.transaction();
                require_live_tenant(transaction, &caller.tenant_id)
                    .await
                    .map_err(SpaceAccessError::from)?;
                caller.person()?;
                let mut scope = waiting_join_scope(transaction, caller, space).await?;
                if space.is_none() {
                    let rows = PersonRequestRepository::builder()
                        .connection(transaction)
                        .build()
                        .pending_agent_approvals(
                            &caller.tenant_id,
                            require_stored_id(caller.person_id())?,
                        )
                        .await?;
                    let approvals = rows
                        .into_iter()
                        .filter_map(|row| row.space_id)
                        .collect::<BTreeSet<_>>();
                    scope.spaces.retain(|id, _| {
                        approvals.contains(id)
                            || scope
                                .roles
                                .get(id)
                                .is_some_and(|role| matches!(role.as_str(), "owner" | "admin"))
                    });
                }
                find_waiting_join(transaction, caller, agent, &scope).await
            },
        )
        .await
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct AgentJoinReplayTarget {
    pub agent_id: String,
    pub space_id: String,
}

/// Resolves a decided join's identity with the same decider access and name ambiguity rules.
pub async fn resolve_agent_join_replay_target(
    state: &LibraryState,
    caller: &Caller,
    agent: &str,
    space: Option<&str>,
) -> Result<Option<AgentJoinReplayTarget>, AgentMembershipError> {
    state
        .run_read(
            caller,
            "get_agent_admissions",
            CallTarget::None,
            async |handle| {
                let transaction = handle.transaction();
                require_live_tenant(transaction, &caller.tenant_id)
                    .await
                    .map_err(SpaceAccessError::from)?;
                caller.person()?;
                let scope = waiting_join_scope(transaction, caller, space).await?;
                let (members, approvals) = waiting_join_members(transaction, &scope).await?;
                let id = stored_id(agent);
                let name = agent.to_lowercase();
                let reader_names = waiting_reader_names(transaction, caller, &scope, id).await?;
                let person = require_stored_id(caller.person_id())?;
                let mut seen = BTreeSet::new();
                let distinct = members
                    .iter()
                    .filter(|row| {
                        let matches = member_matches_query(row, id, &name, &reader_names);
                        matches
                            && approvals.iter().any(|approval| {
                                approval.member_id == row.id
                                    && (scope.is_lead(row.space_id)
                                        || own_host_approval(approval, person))
                            })
                    })
                    .filter(|row| seen.insert(row.agent_id))
                    .collect::<Vec<_>>();
                if distinct.len() > 1 {
                    return refuse_ambiguous_agent(
                        transaction,
                        &caller.tenant_id,
                        agent,
                        &distinct,
                    )
                    .await;
                }
                distinct
                    .first()
                    .map(|row| {
                        Ok(AgentJoinReplayTarget {
                            agent_id: member_agent(row)?.id,
                            space_id: row.space_id.to_string(),
                        })
                    })
                    .transpose()
            },
        )
        .await
}

/// Returns the canonical web destination for a pending agent join request.
pub async fn agent_join_destination(
    transaction: &DatabaseTransaction,
    web_base: &str,
    tenant_id: &str,
    request_id: &str,
) -> Result<String, AgentMembershipError> {
    let row = PersonRequestRepository::builder()
        .connection(transaction)
        .build()
        .read_in_tenant(tenant_id, request_id)
        .await?
        .ok_or(AgentMembershipError::NotFound)?;
    if let (Some(space_id), Some(number)) = (row.space_id, row.number) {
        return super::request_ask::space_request_destination(
            transaction,
            web_base,
            tenant_id,
            space_id,
            number,
        )
        .await
        .map_err(|error| match error {
            super::PersonRequestError::NotFound => AgentMembershipError::NotFound,
            super::PersonRequestError::Database(error) => AgentMembershipError::Database(error),
            other => AgentMembershipError::Internal(other.into()),
        });
    }
    Ok(super::request_ask::inbox_destination(web_base, tenant_id))
}

/// Reads the CLI browser hand-off metadata for a pending lead OK.
pub async fn read_pending_join_handoff(
    state: &LibraryState,
    caller: &Caller,
    pending: &PendingAgentJoin,
) -> Result<PendingJoinHandoff, AgentMembershipError> {
    state
        .run_read(
            caller,
            "get_agent_admissions",
            CallTarget::None,
            async |handle| {
                let transaction = handle.transaction();
                let row = PersonRequestRepository::builder()
                    .connection(transaction)
                    .build()
                    .read_in_tenant(&caller.tenant_id, &pending.request)
                    .await?
                    .ok_or(AgentMembershipError::NotFound)?;
                let number = row.number.ok_or(AgentMembershipError::NotFound)?;
                let space_id = row.space_id.ok_or(AgentMembershipError::NotFound)?;
                let space = SpaceRepository::builder()
                    .connection(transaction)
                    .build()
                    .live_by_id(&space_id.to_string())
                    .await?
                    .filter(|row| row.tenant_id.to_string() == caller.tenant_id)
                    .ok_or(AgentMembershipError::NotFound)?;
                let member = MemberRepository::builder()
                    .connection(transaction)
                    .build()
                    .by_agent(space_id, require_stored_id(&pending.agent.id)?)
                    .await?
                    .ok_or(AgentMembershipError::NotFound)?;
                let names = agent_names_for_caller(transaction, &[space_id], caller).await?;
                let agent = agent_name(&names, require_stored_id(&pending.agent.id)?)?;
                let waiting_on = pending_waiting_line(
                    (transaction, handle.catalogs()),
                    &caller.tenant_id,
                    (&agent, &space.name),
                    member.id,
                )
                .await?
                .english();
                let destination = super::request_ask::inbox_destination(
                    &state.settings().web_base,
                    &caller.tenant_id,
                );
                Ok(PendingJoinHandoff {
                    agent,
                    short_link: request_short_link(state.settings(), &row.link_token),
                    key: format_key(KeyKind::Request, number),
                    space: space.name,
                    waiting_on,
                    destination,
                })
            },
        )
        .await
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct WaitingJoinScope {
    spaces: HashMap<Uuid, String>,
    roles: HashMap<Uuid, String>,
    named: bool,
}

impl WaitingJoinScope {
    fn is_lead(&self, space: Uuid) -> bool {
        self.roles
            .get(&space)
            .is_some_and(|role| matches!(role.as_str(), "owner" | "admin"))
    }
}

type WaitingJoin<'a> = (&'a member::Model, &'a space_person_request::Model);

async fn waiting_join_scope(
    transaction: &DatabaseTransaction,
    caller: &Caller,
    named: Option<&str>,
) -> Result<WaitingJoinScope, AgentMembershipError> {
    let spaces = match named {
        Some(space) => {
            let (space, _) = tenant_space(transaction, caller, space)
                .await
                .map_err(|error| match error {
                    SpaceAccessError::NotFound => AgentMembershipError::NotFound,
                    other => other.into(),
                })?;
            vec![space]
        }
        None => {
            SpaceRepository::builder()
                .connection(transaction)
                .build()
                .in_tenant(&caller.tenant_id)
                .await?
        }
    };
    let space_ids = spaces.iter().map(|space| space.id).collect::<Vec<_>>();
    let roles = MemberRepository::builder()
        .connection(transaction)
        .build()
        .by_spaces_and_account(&space_ids, caller.person_id())
        .await?;
    let scope = WaitingJoinScope {
        spaces: spaces
            .into_iter()
            .map(|space| (space.id, space.name))
            .collect(),
        roles: roles
            .into_iter()
            .map(|role| (role.space_id, role.role))
            .collect(),
        named: named.is_some(),
    };
    Ok(scope)
}

async fn find_waiting_join(
    transaction: &DatabaseTransaction,
    caller: &Caller,
    agent: &str,
    scope: &WaitingJoinScope,
) -> Result<PendingAgentJoin, AgentMembershipError> {
    let person = require_stored_id(caller.person_id())?;
    let (members, approvals) = waiting_join_members(transaction, scope).await?;
    if scope.named
        && scope.roles.is_empty()
        && !approvals.iter().any(|row| own_host_approval(row, person))
    {
        return Err(AgentMembershipError::NotFound);
    }
    let requests = pending_join_requests(transaction, &approvals).await?;
    let mut approvals_by_member = HashMap::<_, Vec<_>>::new();
    for row in approvals {
        approvals_by_member
            .entry(row.member_id)
            .or_default()
            .push(row);
    }

    let id = stored_id(agent);
    let name = agent.to_lowercase();
    let reader_names = waiting_reader_names(transaction, caller, scope, id).await?;
    let mut refusal = AgentMembershipError::NotFound;
    let mut matches = Vec::new();
    for member in members
        .iter()
        .filter(|row| member_matches_query(row, id, &name, &reader_names))
    {
        let rows = approvals_by_member
            .get(&member.id)
            .map_or(&[][..], Vec::as_slice);
        let lead = scope.is_lead(member.space_id);
        if let Some(request) = waiting_join_request(member, rows, &requests, person, lead) {
            matches.push((member, request));
        } else if let Some(error) =
            waiting_join_refusal(scope, member, person, (rows, &requests), id.is_some())
        {
            refusal = error;
        }
    }
    if matches.is_empty() {
        return Err(refusal);
    }
    matched_waiting_join(transaction, &caller.tenant_id, scope, agent, &matches).await
}

async fn waiting_reader_names(
    transaction: &DatabaseTransaction,
    caller: &Caller,
    scope: &WaitingJoinScope,
    id: Option<Uuid>,
) -> Result<HashMap<Uuid, String>, DbErr> {
    if id.is_some() {
        return Ok(HashMap::new());
    }
    let spaces: Vec<_> = scope.spaces.keys().copied().collect();
    agent_names_for(transaction, &caller.tenant_id, &spaces, caller.person_id()).await
}

fn member_matches_query(
    row: &member::Model,
    id: Option<Uuid>,
    name: &str,
    reader_names: &HashMap<Uuid, String>,
) -> bool {
    match id {
        Some(id) => row.agent_id == Some(id),
        None => row.agent_name.as_ref().is_some_and(|value| {
            let reader_name = row
                .agent_id
                .and_then(|aid| reader_names.get(&aid).map(String::as_str));
            matches_agent_query(value, reader_name, name)
        }),
    }
}

async fn waiting_join_members(
    transaction: &DatabaseTransaction,
    scope: &WaitingJoinScope,
) -> Result<(Vec<member::Model>, Vec<space_agent_approval::Model>), AgentMembershipError> {
    let spaces = scope.spaces.keys().copied().collect::<Vec<_>>();
    let mut members = MemberRepository::builder()
        .connection(transaction)
        .build()
        .agents_in_spaces(&spaces)
        .await?;
    members.sort_by_key(|row| (row.space_id, row.id));
    let approvals = AgentApprovalRepository::builder()
        .connection(transaction)
        .build()
        .for_members(&members.iter().map(|row| row.id).collect::<Vec<_>>())
        .await?;
    Ok((members, approvals))
}

async fn pending_join_requests(
    transaction: &DatabaseTransaction,
    approvals: &[space_agent_approval::Model],
) -> Result<HashMap<Uuid, space_person_request::Model>, AgentMembershipError> {
    let request_ids = approvals
        .iter()
        .map(|row| row.request_id)
        .collect::<Vec<_>>();
    Ok(PersonRequestRepository::builder()
        .connection(transaction)
        .build()
        .by_ids(&request_ids)
        .await?
        .into_iter()
        .filter(|row| row.kind == "agent_join" && row.status == "pending")
        .map(|row| (row.id, row))
        .collect())
}

fn own_host_approval(row: &space_agent_approval::Model, person: Uuid) -> bool {
    row.person_id == person && row.origin == "host"
}

fn waiting_join_request<'a>(
    member: &member::Model,
    approvals: &[space_agent_approval::Model],
    requests: &'a HashMap<Uuid, space_person_request::Model>,
    person: Uuid,
    lead: bool,
) -> Option<&'a space_person_request::Model> {
    if member.state != "pending" {
        return None;
    }
    approvals
        .iter()
        .filter(|row| lead || (own_host_approval(row, person) && row.state == "pending"))
        .find_map(|row| requests.get(&row.request_id))
}

fn waiting_join_refusal(
    scope: &WaitingJoinScope,
    member: &member::Model,
    person: Uuid,
    (approvals, requests): (
        &[space_agent_approval::Model],
        &HashMap<Uuid, space_person_request::Model>,
    ),
    named_by_id: bool,
) -> Option<AgentMembershipError> {
    let decider = scope.is_lead(member.space_id)
        || approvals.iter().any(|row| {
            own_host_approval(row, person)
                && (member.state != "pending" || requests.contains_key(&row.request_id))
        });
    let has_role = scope.roles.contains_key(&member.space_id);
    let space = scope.spaces.get(&member.space_id);
    let visible_name = space.filter(|_| has_role).map(String::as_str);
    if decider && member.removed_cause.as_deref() == Some("space_archived") && space.is_some() {
        return Some(
            SpaceAccessError::Archived {
                space: visible_name.unwrap_or_default().to_owned(),
            }
            .into(),
        );
    }
    if decider && named_by_id {
        return Some(not_waiting(
            member.agent_name.as_deref()?,
            visible_name.filter(|_| scope.named),
        ));
    }
    (scope.named && !decider && has_role).then_some(AgentMembershipError::PermissionRequired)
}

async fn matched_waiting_join(
    transaction: &DatabaseTransaction,
    tenant: &str,
    scope: &WaitingJoinScope,
    typed: &str,
    matches: &[WaitingJoin<'_>],
) -> Result<PendingAgentJoin, AgentMembershipError> {
    let (member, request) = matches.first().ok_or(AgentMembershipError::NotFound)?;
    let agent = member_agent(member)?;
    let mut seen = BTreeSet::new();
    let distinct = matches
        .iter()
        .map(|(member, _)| *member)
        .filter(|member| seen.insert(member.agent_id))
        .collect::<Vec<_>>();
    if distinct.len() > 1 {
        return refuse_ambiguous_agent(transaction, tenant, typed, &distinct).await;
    }
    if matches.len() > 1 {
        let parts = matches
            .iter()
            .map(|(member, request)| {
                let space = scope
                    .spaces
                    .get(&member.space_id)
                    .ok_or(AgentMembershipError::NotFound)?;
                let key = format_key(
                    KeyKind::Request,
                    request.number.ok_or(AgentMembershipError::NotFound)?,
                );
                Ok(Value::Message(message!(
                    messages,
                    "core-validation-failed-several-waiting-entry",
                    request = Value::Text(key),
                    space = refusal_space(scope.roles.get(&member.space_id).map_or("", |_| space))
                )))
            })
            .collect::<Result<Vec<_>, AgentMembershipError>>()?;
        return Err(AgentMembershipError::SeveralWaiting(message!(
            messages,
            "core-validation-failed-several-waiting",
            agent = Value::Text(agent.name.clone()),
            requests = Value::List(parts)
        )));
    }
    Ok(PendingAgentJoin {
        space_id: request
            .space_id
            .ok_or(AgentMembershipError::NotFound)?
            .to_string(),
        request: request.id.to_string(),
        agent,
    })
}

async fn refuse_ambiguous_agent<T>(
    transaction: &DatabaseTransaction,
    tenant: &str,
    name: &str,
    members: &[&member::Model],
) -> Result<T, AgentMembershipError> {
    let sponsors = members
        .iter()
        .map(|member| member.account_id.to_string())
        .collect::<BTreeSet<_>>();
    let names = people_names(
        transaction,
        tenant,
        &sponsors.into_iter().collect::<Vec<_>>(),
    )
    .await?;
    let parts = members
        .iter()
        .map(|member| {
            let agent = member_agent(member)?;
            let sponsor = names
                .get(&member.account_id.to_string())
                .ok_or(AgentMembershipError::NotFound)?;
            Ok(Value::Message(message!(
                messages,
                "core-validation-failed-agent-ambiguous-entry",
                agent = Value::Text(agent.name),
                id = Value::Text(agent.id),
                sponsor = Value::Text(sponsor.clone())
            )))
        })
        .collect::<Result<Vec<_>, AgentMembershipError>>()?;
    Err(AgentMembershipError::AmbiguousAgent(message!(
        messages,
        "core-validation-failed-agent-ambiguous",
        name = Value::Text(name.to_owned()),
        agents = Value::List(parts)
    )))
}

fn member_agent(member: &member::Model) -> Result<AgentIdentity, AgentMembershipError> {
    let id = member
        .agent_id
        .ok_or(AgentMembershipError::NotFound)?
        .to_string();
    let name = member
        .agent_name
        .clone()
        .ok_or(AgentMembershipError::NotFound)?;
    Ok(AgentIdentity { id, name })
}

fn not_waiting(name: &str, space: Option<&str>) -> AgentMembershipError {
    AgentMembershipError::NotWaiting {
        agent: name.to_owned(),
        space: space.map(str::to_owned),
    }
}

async fn admit_membership(
    write: &mut Write<'_>,
    caller: &Caller,
    (space, role, existing): (space::Model, SpaceRole, Option<member::Model>),
    input: AgentAdmissionInput,
    held_join: Option<(HeldJoin, Uuid, Option<space_person_request::Model>)>,
) -> Result<AgentAdmission, AgentMembershipError> {
    let identity = input.agent.clone();
    let agent = require_stored_id(&input.agent.id)?;
    let returning = existing.as_ref().filter(|member| member.return_needs_ok);
    let lead_waiter = if space.agent_ok || returning.is_some() {
        next_leads(write.transaction(), &caller.tenant_id, space.id, 1)
            .await
            .map_err(anyhow::Error::from)?
            .into_iter()
            .flatten()
            .next()
    } else {
        None
    };
    if returning.is_some() && lead_waiter.is_none() {
        return Err(AgentMembershipError::PermissionRequired);
    }
    let (role, removal) = returning_terms(returning, role)?;
    let mut waiters: Vec<String> = lead_waiter.iter().map(ToString::to_string).collect();
    if let Some((_, host_waiter, _)) = &held_join {
        waiters.push(host_waiter.to_string());
    }
    waiters.sort();
    waiters.dedup();
    validate_join_waiters(write.transaction(), caller, &waiters).await?;
    let state = if lead_waiter.is_some() || held_join.is_some() {
        "pending"
    } else {
        "active"
    };
    let member =
        save_agent_membership(write, caller, (&space, role, existing, state), &input).await?;
    clear_departure(write.transaction(), agent).await?;
    open_pending_join_requests(
        write,
        caller,
        (&identity, agent, (&member, removal), input.now),
        lead_waiter,
        held_join,
    )
    .await?;
    write.record_agent(
        (Some(crate::MEMBER_JOINED), Some(state)),
        &caller.tenant_id,
        vec![object_refs("agent", agent, Some(space.id))],
        identity,
    );
    admission_for_member(
        write.transaction(),
        Some(write.state().settings()),
        &member,
        AdmissionAudience::Agent,
    )
    .await
}

/// A returning agent gets at most the role it had; its request says who removed it.
fn returning_terms(
    returning: Option<&member::Model>,
    role: SpaceRole,
) -> Result<(SpaceRole, Option<Removal>), AgentMembershipError> {
    let Some(member) = returning else {
        return Ok((role, None));
    };
    let prior = SpaceRole::try_from(member.own_role.as_str()).map_err(anyhow::Error::from)?;
    let removal = member.removed_actor_name.clone();
    // Removing a waiting join sets no leave date, so its last update is when that happened.
    let removed_waiting =
        member.state == "removed" && member.removed_cause.as_deref() == Some("agent_removed");
    Ok((
        role.capped(Some(prior)),
        removal.map(|actor| {
            let waited = removed_waiting.then_some(member.updated_at);
            (actor, member.removed_at, waited)
        }),
    ))
}

async fn open_pending_join_requests(
    write: &mut Write<'_>,
    caller: &Caller,
    (identity, agent, (member, removal), now): (
        &AgentIdentity,
        Uuid,
        (&member::Model, Option<Removal>),
        i64,
    ),
    lead_waiter: Option<Uuid>,
    held_join: Option<(HeldJoin, Uuid, Option<space_person_request::Model>)>,
) -> Result<(), AgentMembershipError> {
    if let Some(lead_waiter) = lead_waiter {
        Box::pin(open_join_request(
            write,
            caller,
            (member, removal),
            lead_waiter,
            now,
        ))
        .await?;
    }
    if let Some((held, host_waiter, existing_r)) = held_join {
        Box::pin(attach_or_open_host_request(
            write,
            caller,
            (identity, agent, member.id, now),
            (held, host_waiter, existing_r),
        ))
        .await?;
    }
    Ok(())
}

async fn attach_or_open_host_request(
    write: &mut Write<'_>,
    caller: &Caller,
    (identity, agent, member_id, now): (&AgentIdentity, Uuid, Uuid, i64),
    (held, host_waiter, existing_r): (HeldJoin, Uuid, Option<space_person_request::Model>),
) -> Result<(), AgentMembershipError> {
    let time = stored_time(now)?;
    let request_id = match existing_r {
        Some(r) => r.id,
        None => {
            open_host_request(
                write,
                caller,
                identity,
                (agent, host_waiter),
                (held.kind, time),
            )
            .await?
        }
    };
    let repo = AgentApprovalRepository::builder()
        .connection(write.transaction())
        .build();
    if let Some(existing) = repo
        .in_request(request_id)
        .await?
        .into_iter()
        .find(|row| row.member_id == member_id && row.person_id == host_waiter)
    {
        let mut active = existing.into_active_model();
        active.state = Set("pending".into());
        active.reason_code = Set(Some(held.code.to_owned()));
        active.reason_values = Set(held.line.values().map(JsonValue::Object));
        active.decided_by = Set(None);
        active.decided_at = Set(None);
        active.updated_at = Set(time);
        repo.update(active).await?;
    } else {
        let row = join_approval(
            (
                require_stored_id(&caller.tenant_id)?,
                request_id,
                member_id,
                host_waiter,
            ),
            ("host", Some((held.code, &held.line))),
            time,
        );
        repo.insert_many(vec![row]).await?;
    }
    sync_request_attachments(write, &[request_id]).await?;
    Ok(())
}

pub(super) async fn open_host_request(
    write: &mut Write<'_>,
    caller: &Caller,
    identity: &AgentIdentity,
    (agent, host_waiter): (Uuid, Uuid),
    (host_kind, time): (String, DateTimeWithTimeZone),
) -> Result<Uuid, AgentMembershipError> {
    let target_kind = "agent";
    let target = serde_json::to_value(HostTarget {
        kind: target_kind.into(),
        id: agent.to_string(),
        title: identity.name.clone(),
    })
    .map_err(anyhow::Error::from)?;
    let link_token = reserve_link_token(
        write.transaction(),
        LinkKind::Request,
        write.state().settings().core.short_link_tries,
    )
    .await?;
    let r = build_host_request_model(
        caller,
        identity,
        (agent, host_waiter),
        (host_kind, target_kind, target, time),
        link_token,
    )?;
    let r_id = r.id;
    let r_tenant = r.tenant_id;
    let r_space = r.space_id;
    let r_task = r.from_task_id;
    let r_created = r.created_at;
    PersonRequestRepository::builder()
        .connection(write.transaction())
        .build()
        .insert_many(vec![r.clone().into_active_model()])
        .await?;
    write.queue_arrival(
        r_tenant,
        NewArrival::request(r_space, host_waiter, r_id, r_task, r_created),
    );
    let (refs, mut metadata) = super::request_decide::event_parts(&r, "");
    let recipients: Vec<_> = r
        .waits_on
        .filter(|id| Some(*id) != stored_id(caller.person_id()))
        .into_iter()
        .collect();
    metadata.insert("recipients".into(), serde_json::json!(recipients));
    write.record_kind_metadata(
        WriteOperation::AskApproval,
        crate::REQUEST_CREATED,
        &caller.tenant_id,
        (refs, metadata),
    );
    Ok(r_id)
}

fn build_host_request_model(
    caller: &Caller,
    identity: &AgentIdentity,
    (agent, host_waiter): (Uuid, Uuid),
    (host_kind, target_kind, target, time): (String, &str, serde_json::Value, DateTimeWithTimeZone),
    link_token: String,
) -> Result<space_person_request::Model, AgentMembershipError> {
    Ok(space_person_request::Model {
        text_folded: String::new(),
        id: Uuid::now_v7(),
        tenant_id: require_stored_id(&caller.tenant_id)?,
        space_id: None,
        number: None,
        link_token,
        requested_by: require_stored_id(caller.person_id())?,
        requester_agent_id: Some(agent),
        reverses_decision: None,
        from_task_id: None,
        open_task_id: None,
        goal_id: None,
        opened_by: None,
        opened_at: None,
        opening_id: None,
        waits_on: Some(host_waiter),
        status: "pending".into(),
        kind: "approval".into(),
        cause: None,
        reason: None,
        reason_code: None,
        reason_values: None,
        decided_by: None,
        decided_at: None,
        created_at: time,
        host_kind: Some(host_kind),
        host_target: Some(target),
        host_target_kind: Some(target_kind.into()),
        operation: None,
        arguments: None,
        opened_for_join: true,
        target_version: 1,
        blocking: true,
        if_no_answer_at: None,
        options: None,
        values: None,
        details: None,
        decision_id: None,
        resolution_option_id: None,
        take_option_id: None,
        take_ended_at: None,
        from_task_deleted: false,
        picked_up_at: None,
        reminded_at: None,
        prompt: Some(format!("Allow {} to join", identity.name)),
        why: None,
        meanwhile: None,
        if_no_answer_text: None,
        decided_device: None,
        decided_tool: None,
        decided_channel: None,
        resolution_decision: None,
        resolution_text: None,
    })
}

async fn locked_join_request(
    write: &Write<'_>,
    caller: &Caller,
    request: &str,
) -> Result<space_person_request::Model, AgentMembershipError> {
    let repo = PersonRequestRepository::builder()
        .connection(write.transaction())
        .build();
    let discovered = repo
        .by_id(request)
        .await?
        .filter(|row| row.kind == "agent_join" && row.tenant_id.to_string() == caller.tenant_id)
        .ok_or(AgentMembershipError::NotFound)?;
    let space_id = discovered.space_id.ok_or(AgentMembershipError::NotFound)?;
    lock_tenant_for_write(write.transaction(), &caller.tenant_id)
        .await
        .map_err(SpaceAccessError::from)?;
    MemberRepository::builder()
        .connection(write.transaction())
        .build()
        .lock_space(&space_id.to_string())
        .await?;
    repo.locked_ids(&[discovered.id]).await?;
    SpaceRepository::builder()
        .connection(write.transaction())
        .build()
        .lock_by_id(&space_id.to_string())
        .await?
        .filter(|row| row.tenant_id.to_string() == caller.tenant_id)
        .ok_or(AgentMembershipError::NotFound)?;
    repo.by_id(request)
        .await?
        .filter(|row| row.space_id == discovered.space_id && row.kind == "agent_join")
        .ok_or(AgentMembershipError::NotFound)
}

pub(super) async fn lock_join_waiters(
    transaction: &DatabaseTransaction,
    caller: &Caller,
    approvals: &[String],
) -> Result<(), AgentMembershipError> {
    let mut waiters = approvals.to_vec();
    waiters.push(caller.person_id().to_owned());
    waiters.sort();
    waiters.dedup();
    let people = PersonRepository::builder()
        .connection(transaction)
        .build()
        .share_ids(&caller.tenant_id, &waiters)
        .await?;
    if people.len() != waiters.len() || people.iter().any(|person| person.removed_at.is_some()) {
        return Err(AgentMembershipError::PermissionRequired);
    }
    Ok(())
}

async fn validate_join_waiters(
    transaction: &DatabaseTransaction,
    caller: &Caller,
    waiters: &[String],
) -> Result<(), AgentMembershipError> {
    let people = crate::repository::PersonRepository::builder()
        .connection(transaction)
        .build()
        .all(&caller.tenant_id)
        .await?;
    if waiters.iter().any(|id| {
        !people
            .iter()
            .any(|person| person.id.to_string() == *id && person.removed_at.is_none())
    }) {
        return Err(AgentMembershipError::PermissionRequired);
    }
    Ok(())
}

async fn open_join_request(
    write: &mut Write<'_>,
    caller: &Caller,
    (membership, removal): (&member::Model, Option<Removal>),
    lead_waiter: Uuid,
    now: i64,
) -> Result<(), AgentMembershipError> {
    let transaction = write.transaction();
    let removal_values = match removal {
        Some(removal) => Some(removal_values(transaction, membership, removal).await?),
        None => None,
    };
    let id = Uuid::now_v7();
    let number = SpaceRepository::builder()
        .connection(transaction)
        .build()
        .take_number(
            &membership.space_id.to_string(),
            space::Column::NextPersonRequestNumber,
        )
        .await?;
    let time = stored_time(now)?;
    let tenant_id = require_stored_id(&caller.tenant_id)?;
    let requester_id = require_stored_id(caller.person_id())?;
    let link_token = reserve_link_token(
        transaction,
        LinkKind::Request,
        write.state().settings().core.short_link_tries,
    )
    .await?;
    let mut row = join_request_model(
        (id, tenant_id, requester_id, lead_waiter),
        membership,
        (number, time),
        link_token,
    );
    row.values = removal_values;
    PersonRequestRepository::builder()
        .connection(transaction)
        .build()
        .insert_many(vec![row.clone().into_active_model()])
        .await?;
    let model = join_approval(
        (tenant_id, id, membership.id, lead_waiter),
        ("lead", None),
        time,
    );
    AgentApprovalRepository::builder()
        .connection(transaction)
        .build()
        .insert_many(vec![model])
        .await?;
    record_join_request_created(write, caller, &row, requester_id);
    write.queue_arrival(
        tenant_id,
        NewArrival::request(Some(membership.space_id), lead_waiter, id, None, time),
    );
    Ok(())
}

/// Who removed a returning agent, and when it left.
/// The actor, the leave date, and when a join that was still waiting got removed.
type Removal = (
    String,
    Option<DateTimeWithTimeZone>,
    Option<DateTimeWithTimeZone>,
);

async fn removal_values(
    transaction: &DatabaseTransaction,
    membership: &member::Model,
    (actor, left, waited): Removal,
) -> Result<JsonValue, AgentMembershipError> {
    // A declined or withdrawn return leaves the member undated, so that request holds the date.
    let (actor, removed_on) = match left {
        Some(at) => (actor, Some(format_month_day(at))),
        None => {
            let asked = PersonRequestRepository::builder()
                .connection(transaction)
                .build()
                .latest_join_ask(
                    membership.tenant_id,
                    membership.space_id,
                    membership.agent_id,
                )
                .await?;
            let archived = asked
                .as_ref()
                .is_some_and(|row| row.cause.as_deref() == Some("space_archived"));
            let shown = approval_values(asked.and_then(|row| row.values).as_ref())
                .map_err(anyhow::Error::from)?;
            let shown = |name: &str| {
                let value = shown.iter().find(|value| value.name == name);
                value.map(|value| value.value.clone())
            };
            match (waited, shown(REMOVED_ON)) {
                // An archive ends a waiting return without removing the agent again.
                (_, Some(on)) if archived => (shown(REMOVED_BY).unwrap_or(actor), Some(on)),
                (Some(at), _) => (actor, Some(format_month_day(at))),
                (None, on) => (actor, on),
            }
        }
    };
    let role = SpaceRole::try_from(membership.role.as_str()).map_err(anyhow::Error::from)?;
    let values: Vec<_> = [
        (REMOVED_BY, Some(actor)),
        (REMOVED_ON, removed_on),
        ("Role", Some(role.label().to_owned())),
    ]
    .into_iter()
    .filter_map(|(name, value)| {
        value.map(|value| ApprovalValue {
            name: name.into(),
            value,
        })
    })
    .collect();
    Ok(serde_json::to_value(values).map_err(anyhow::Error::from)?)
}

fn join_request_model(
    (id, tenant_id, requested_by, lead_waiter): (Uuid, Uuid, Uuid, Uuid),
    membership: &member::Model,
    (number, created_at): (i64, DateTimeWithTimeZone),
    link_token: String,
) -> space_person_request::Model {
    space_person_request::Model {
        text_folded: String::new(),
        id,
        tenant_id,
        space_id: Some(membership.space_id),
        number: Some(number),
        link_token,
        requested_by,
        requester_agent_id: membership.agent_id,
        reverses_decision: None,
        from_task_id: None,
        open_task_id: None,
        goal_id: None,
        opened_by: None,
        opened_at: None,
        opening_id: None,
        waits_on: Some(lead_waiter),
        status: "pending".into(),
        kind: "agent_join".into(),
        cause: None,
        reason: None,
        reason_code: None,
        reason_values: None,
        decided_by: None,
        decided_at: None,
        created_at,
        host_kind: None,
        host_target: None,
        host_target_kind: None,
        operation: None,
        arguments: None,
        opened_for_join: false,
        target_version: 1,
        blocking: true,
        if_no_answer_at: None,
        options: None,
        values: None,
        details: None,
        decision_id: None,
        resolution_option_id: None,
        take_option_id: None,
        take_ended_at: None,
        from_task_deleted: false,
        picked_up_at: None,
        reminded_at: None,
        prompt: None,
        why: None,
        meanwhile: None,
        if_no_answer_text: None,
        decided_device: None,
        decided_tool: None,
        decided_channel: None,
        resolution_decision: None,
        resolution_text: None,
    }
}

fn record_join_request_created(
    write: &mut Write<'_>,
    caller: &Caller,
    row: &space_person_request::Model,
    requester_id: Uuid,
) {
    let (refs, mut metadata) = super::request_decide::event_parts(row, "");
    let recipients: Vec<_> = row
        .waits_on
        .filter(|id| *id != requester_id)
        .into_iter()
        .collect();
    metadata.insert("recipients".into(), serde_json::json!(recipients));
    write.record_kind_metadata(
        WriteOperation::JoinSpace,
        crate::REQUEST_CREATED,
        &caller.tenant_id,
        (refs, metadata),
    );
}

fn join_approval(
    (tenant, request, member, person): (Uuid, Uuid, Uuid, Uuid),
    (origin, reason): (&str, Option<(&str, &Message)>),
    now: DateTimeWithTimeZone,
) -> space_agent_approval::ActiveModel {
    space_agent_approval::ActiveModel {
        id: Set(Uuid::now_v7()),
        tenant_id: Set(tenant),
        request_id: Set(request),
        member_id: Set(member),
        person_id: Set(person),
        state: Set("pending".into()),
        origin: Set(origin.into()),
        reason_code: Set(reason.map(|(code, _)| code.to_owned())),
        reason_values: Set(reason
            .and_then(|(_, line)| line.values())
            .map(JsonValue::Object)),
        created_at: Set(now),
        updated_at: Set(now),
        decided_by: Set(None),
        decided_at: Set(None),
    }
}

pub(crate) async fn pending_waiting_line(
    (transaction, catalogs): (&DatabaseTransaction, &Catalogs),
    tenant_id: &str,
    names_shown: (&str, &str),
    member_id: Uuid,
) -> Result<Message, AgentMembershipError> {
    let rows = AgentApprovalRepository::builder()
        .connection(transaction)
        .build()
        .for_members(&[member_id])
        .await?;
    let names = host_names_for_approvals(transaction, tenant_id, &rows).await?;
    Ok(waiting_line(
        catalogs,
        &rows,
        &names,
        names_shown,
        member_id,
    ))
}

/// The Host's stored reason while its OK is pending, or else who the join waits for.
fn waiting_line(
    catalogs: &Catalogs,
    rows: &[space_agent_approval::Model],
    names: &HashMap<String, String>,
    (agent_name, space_name): (&str, &str),
    member_id: Uuid,
) -> Message {
    let stored = rows
        .iter()
        .filter(|row| row.member_id == member_id && row.state == "pending" && row.origin == "host")
        .find_map(|row| {
            let values = row.reason_values.as_ref()?.as_object()?;
            Some(catalogs.stored(row.reason_code.as_deref()?, values))
        });
    stored.unwrap_or_else(|| {
        message!(
            messages,
            "agent-join-waiting",
            agent = Value::Text(agent_name.to_owned()),
            waiters = waiters(rows, names, space_name, member_id)
        )
    })
}

async fn link_admissions(
    transaction: &DatabaseTransaction,
    settings: &LibrarySettings,
    admissions: &mut [AgentAdmission],
) -> Result<(), DbErr> {
    if !settings.released.contains(SHORT_LINKS_SURFACE) {
        return Ok(());
    }
    let ids: Vec<_> = admissions
        .iter()
        .filter_map(|admission| admission.request.as_deref().and_then(stored_id))
        .collect();
    let requests = PersonRequestRepository::builder()
        .connection(transaction)
        .build()
        .by_ids(&ids)
        .await?;
    for admission in admissions {
        let request = admission.request.as_deref().and_then(stored_id);
        admission.short_link = requests
            .iter()
            .find(|row| request == Some(row.id))
            .and_then(|row| request_short_link(settings, &row.link_token));
    }
    Ok(())
}

enum AdmissionAudience {
    Agent,
    Person,
}

async fn admission_for_member(
    transaction: &DatabaseTransaction,
    settings: Option<&LibrarySettings>,
    membership: &member::Model,
    audience: AdmissionAudience,
) -> Result<AgentAdmission, AgentMembershipError> {
    let rows = AgentApprovalRepository::builder()
        .connection(transaction)
        .build()
        .for_members(&[membership.id])
        .await?;
    let space = SpaceRepository::builder()
        .connection(transaction)
        .build()
        .live_by_id(&membership.space_id.to_string())
        .await?
        .ok_or(AgentMembershipError::NotFound)?;
    let names = if membership.state == "pending" {
        host_names_for_approvals(transaction, &space.tenant_id.to_string(), &rows).await?
    } else {
        HashMap::new()
    };
    let catalogs = settings.map(|settings| settings.catalogs.as_ref());
    let space_name =
        if membership.state == "pending" && matches!(audience, AdmissionAudience::Agent) {
            join_refusal_space_name(transaction, membership, space.name).await?
        } else {
            space.name
        };
    let mut admission = admission_from_rows(catalogs, membership, (&rows, &names), &space_name)?;
    if let Some(settings) = settings {
        link_admissions(transaction, settings, from_mut(&mut admission)).await?;
    }
    Ok(admission)
}

async fn host_names_for_approvals(
    transaction: &DatabaseTransaction,
    tenant_id: &str,
    rows: &[space_agent_approval::Model],
) -> Result<HashMap<String, String>, AgentMembershipError> {
    let ids = rows
        .iter()
        .filter(|row| row.state == "pending" && row.origin == "host")
        .map(|row| row.person_id.to_string())
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect::<Vec<_>>();
    if ids.is_empty() {
        return Ok(HashMap::new());
    }
    super::people::people_names(transaction, tenant_id, &ids)
        .await
        .map_err(Into::into)
}

fn waiters(
    rows: &[space_agent_approval::Model],
    names: &HashMap<String, String>,
    space_name: &str,
    member_id: Uuid,
) -> Value {
    let mut has_lead = false;
    let mut host_ids = Vec::new();
    for row in rows {
        if row.member_id != member_id || row.state != "pending" {
            continue;
        }
        if row.origin == "host" {
            let id = row.person_id.to_string();
            if !host_ids.contains(&id) {
                host_ids.push(id);
            }
        } else {
            has_lead = true;
        }
    }
    let lead = || {
        let space = refusal_space(space_name);
        Value::Message(message!(messages, "agent-join-waiting-lead", space = space))
    };
    let mut parts: Vec<_> = has_lead.then(lead).into_iter().collect();
    for id in host_ids {
        if let Some(name) = names.get(&id) {
            parts.push(Value::Text(name.clone()));
        }
    }
    if parts.is_empty() {
        parts.push(lead());
    }
    Value::List(parts)
}

fn admission_from_rows(
    catalogs: Option<&Catalogs>,
    membership: &member::Model,
    (rows, names): (&[space_agent_approval::Model], &HashMap<String, String>),
    space_name: &str,
) -> Result<AgentAdmission, AgentMembershipError> {
    let request = rows
        .iter()
        .find(|row| row.member_id == membership.id && row.origin == "lead")
        .or_else(|| {
            rows.iter()
                .find(|row| row.member_id == membership.id && row.state == "pending")
        })
        .or_else(|| rows.iter().find(|row| row.member_id == membership.id))
        .map(|row| row.request_id);
    let mut waiting_on = Vec::new();
    if membership.state == "pending" {
        for row in rows {
            if row.member_id == membership.id && row.state == "pending" {
                let id = row.person_id.to_string();
                if !waiting_on.contains(&id) {
                    waiting_on.push(id);
                }
            }
        }
    }
    Ok(AgentAdmission {
        sponsor_added: None,
        status: catalogs
            .filter(|_| membership.state == "pending")
            .map(|catalogs| {
                let agent_name = membership.agent_name.as_deref().unwrap_or_default();
                let shown = (agent_name, space_name);
                waiting_line(catalogs, rows, names, shown, membership.id).english()
            }),
        agent_id: membership
            .agent_id
            .ok_or(AgentMembershipError::NotFound)?
            .to_string(),
        space_id: membership.space_id.to_string(),
        state: membership.state.clone(),
        request: request.map(|id| id.to_string()),
        short_link: None,
        waiting_on,
    })
}

async fn apply_join_decision(
    write: &mut Write<'_>,
    caller: &Caller,
    parent: &space_person_request::Model,
    (rows, target): (&[space_agent_approval::Model], &space_agent_approval::Model),
    approve: bool,
) -> Result<Option<space_person_request::Model>, AgentMembershipError> {
    let now = stored_time(super::time::now_millis()?)?;
    let decider = require_stored_id(caller.person_id())?;
    save_join_decision(write.transaction(), target, approve, decider, now).await?;
    let remaining: Vec<_> = rows
        .iter()
        .filter(|row| row.id != target.id && row.state == "pending")
        .collect();
    let terminal = !approve || remaining.is_empty();
    let next_waiter = if terminal {
        None
    } else {
        remaining.first().map(|row| row.person_id)
    };
    let decision_id = terminal.then(Uuid::now_v7);
    let mut updated_parent = parent.clone().into_active_model();
    updated_parent.waits_on = Set(next_waiter);
    let mut resolved_parent = parent.clone();
    resolved_parent.waits_on = next_waiter;
    if terminal {
        finish_terminal_join_parent(
            write,
            caller,
            (parent.id, target.member_id),
            (&mut resolved_parent, &mut updated_parent),
            (approve, decision_id, decider, now),
        )
        .await?;
    }
    PersonRequestRepository::builder()
        .connection(write.transaction())
        .build()
        .update(updated_parent)
        .await?;
    record_join_decision_arrival(
        write,
        parent,
        (terminal, decision_id, decider, next_waiter),
        now,
    );
    Ok(terminal.then_some(resolved_parent))
}

async fn finish_terminal_join_parent(
    write: &mut Write<'_>,
    caller: &Caller,
    (parent_id, member_id): (Uuid, Uuid),
    (resolved_parent, updated_parent): (
        &mut space_person_request::Model,
        &mut space_person_request::ActiveModel,
    ),
    (approve, decision_id, decider, now): (bool, Option<Uuid>, Uuid, DateTimeWithTimeZone),
) -> Result<(), AgentMembershipError> {
    keep_shown_role(write.transaction(), resolved_parent, updated_parent).await?;
    let (channel, device) = super::request_decide::decided_channel_and_device(caller);
    let decision = if approve { "ok_agent" } else { "decline_agent" }.to_owned();
    resolved_parent.status = "resolved".into();
    resolved_parent.decided_by = Some(decider);
    resolved_parent.decided_at = Some(now);
    resolved_parent.decision_id = decision_id;
    resolved_parent.resolution_decision = Some(decision.clone());
    resolved_parent.decided_channel = Some(channel.into());
    resolved_parent.decided_device = device.clone();
    updated_parent.status = Set("resolved".into());
    updated_parent.decided_by = Set(Some(decider));
    updated_parent.decided_at = Set(Some(now));
    updated_parent.decision_id = Set(decision_id);
    updated_parent.resolution_decision = Set(Some(decision));
    updated_parent.decided_channel = Set(Some(channel.into()));
    updated_parent.decided_device = Set(device);
    let all_member_rows = AgentApprovalRepository::builder()
        .connection(write.transaction())
        .build()
        .for_members(&[member_id])
        .await?;
    let other_pending = all_member_rows
        .iter()
        .any(|row| row.request_id != parent_id && row.state == "pending");
    if !approve || !other_pending {
        update_member_join_outcome(write, &caller.tenant_id, member_id, (decider, approve, now))
            .await?;
    }
    Ok(())
}

/// The record keeps the role its card showed when decided, not the one asked under.
async fn keep_shown_role(
    transaction: &DatabaseTransaction,
    resolved: &mut space_person_request::Model,
    update: &mut space_person_request::ActiveModel,
) -> Result<(), AgentMembershipError> {
    if !sponsor_only_views(transaction, resolved).await? {
        return Ok(());
    }
    let mut values = approval_values(resolved.values.as_ref()).map_err(anyhow::Error::from)?;
    show_viewer_role(&mut values);
    resolved.values = Some(serde_json::to_value(values).map_err(anyhow::Error::from)?);
    update.values = Set(resolved.values.clone());
    Ok(())
}

fn record_join_decision_arrival(
    write: &mut Write<'_>,
    parent: &space_person_request::Model,
    (terminal, decision_id, decider, next_waiter): (bool, Option<Uuid>, Uuid, Option<Uuid>),
    now: DateTimeWithTimeZone,
) {
    if terminal {
        if let Some(agent_id) = parent.requester_agent_id {
            write.queue_arrival(
                parent.tenant_id,
                NewArrival::answer(
                    (parent.space_id, agent_id),
                    (parent.id, parent.from_task_id),
                    decision_id,
                    Some(decider),
                    now,
                ),
            );
        }
    } else if next_waiter != parent.waits_on
        && let Some(person_id) = next_waiter
    {
        write.queue_arrival(
            parent.tenant_id,
            NewArrival::request(
                parent.space_id,
                person_id,
                parent.id,
                parent.from_task_id,
                now,
            ),
        );
    }
}

async fn update_member_join_outcome(
    write: &mut Write<'_>,
    tenant: &str,
    member_id: Uuid,
    (decider, approve, now): (Uuid, bool, DateTimeWithTimeZone),
) -> Result<(), AgentMembershipError> {
    let membership = MemberRepository::builder()
        .connection(write.transaction())
        .build()
        .by_id(member_id)
        .await?
        .ok_or(AgentMembershipError::NotFound)?;
    apply_agent_join_outcome(write.transaction(), &membership, approve, now).await?;
    if !approve {
        super::person_request_withdraw::withdraw_member_host_approvals(
            write,
            tenant,
            member_id,
            (Some(decider), Some("agent_declined"), now),
        )
        .await
        .map_err(anyhow::Error::from)?;
    }
    Ok(())
}

pub(super) async fn apply_agent_join_outcome(
    transaction: &DatabaseTransaction,
    member: &member::Model,
    approve: bool,
    now: DateTimeWithTimeZone,
) -> Result<(), DbErr> {
    let was_pending = member.state == "pending";
    let mut active = member.clone().into_active_model();
    active.state = Set(if approve { "active" } else { "declined" }.into());
    if approve {
        active.admitted_at = Set(Some(now));
        if member.return_needs_ok {
            active.return_needs_ok = Set(false);
            active.own_role = Set(member.role.clone());
            active.removed_actor_name = Set(None);
        }
        if was_pending {
            active.agent_admission = Set(Some(Uuid::now_v7()));
            active.session_start_due = Set(true);
        }
    } else {
        active.session_start_due = Set(false);
    }
    active.updated_at = Set(now);
    MemberRepository::builder()
        .connection(transaction)
        .build()
        .update(active)
        .await?;
    if approve && let Some(agent) = member.agent_id {
        clear_departure(transaction, agent).await?;
    }
    Ok(())
}

async fn save_join_decision(
    transaction: &DatabaseTransaction,
    target: &space_agent_approval::Model,
    approve: bool,
    decider: Uuid,
    now: DateTimeWithTimeZone,
) -> Result<(), DbErr> {
    // The fallback reaches another person's Host row only when the lead has no row of their own.
    let insert = !approve && target.origin == "host" && target.person_id != decider;
    let mut decision = if insert {
        join_approval(
            (
                target.tenant_id,
                target.request_id,
                target.member_id,
                decider,
            ),
            ("lead", None),
            now,
        )
    } else {
        target.clone().into_active_model()
    };
    decision.state = Set(if approve { "approved" } else { "declined" }.into());
    decision.decided_at = Set(Some(now));
    decision.updated_at = Set(now);
    decision.decided_by = Set(Some(decider));
    let approvals = AgentApprovalRepository::builder()
        .connection(transaction)
        .build();
    if insert {
        approvals.insert_many(vec![decision]).await?;
    } else {
        approvals.update(decision).await?;
    }
    Ok(())
}

fn can_read_admission(
    caller: &Caller,
    row: &member::Model,
    (approvals, roles): (&[space_agent_approval::Model], &[member::Model]),
) -> bool {
    let selected =
        caller.agent_id() == row.agent_id && row.account_id.to_string() == caller.person_id();
    let approver = approvals.iter().any(|approval| {
        approval.member_id == row.id && approval.person_id.to_string() == caller.person_id()
    });
    let person = !caller.is_agent()
        && (row.account_id.to_string() == caller.person_id()
            || roles.iter().any(|role| {
                role.space_id == row.space_id && matches!(role.role.as_str(), "owner" | "admin")
            })
            || approver);
    selected || person
}

pub(crate) async fn admit_created_agent(
    write: &mut Write<'_>,
    caller: &Caller,
    space: space::Model,
) -> Result<(), AgentMembershipError> {
    let agent = caller.agent.clone().ok_or(CallerError::AgentNotNamed)?;
    let role = SpaceRole::try_from(space.agent_role.as_str()).map_err(anyhow::Error::from)?;
    admit_membership(
        write,
        caller,
        (space, role, None),
        AgentAdmissionInput {
            graph_changed: false,
            agent,
            code: String::new(),
            held: None,
            now: super::time::now_millis()?,
        },
        None,
    )
    .await?;
    Ok(())
}

async fn save_agent_membership(
    write: &Write<'_>,
    caller: &Caller,
    (space, role, existing, state): (&space::Model, SpaceRole, Option<member::Model>, &str),
    input: &AgentAdmissionInput,
) -> Result<member::Model, AgentMembershipError> {
    let agent = require_stored_id(&input.agent.id)?;
    let now = stored_time(input.now)?;
    let admitted_at = existing.as_ref().and_then(|member| member.admitted_at);
    let returning = existing.as_ref().filter(|member| member.return_needs_ok);
    let model = member::ActiveModel {
        id: Set(existing
            .as_ref()
            .map_or_else(Uuid::now_v7, |member| member.id)),
        tenant_id: Set(space.tenant_id),
        space_id: Set(space.id),
        account_id: Set(require_stored_id(caller.person_id())?),
        agent_id: Set(Some(agent)),
        agent_name: Set(Some(input.agent.name.clone())),
        agent_name_folded: Set(Some(fold_letters(&input.agent.name))),
        agent_admission: Set(Some(Uuid::now_v7())),
        session_start_due: Set(false),
        context_revision: Set(None),
        role: Set(role.as_str().into()),
        // A lower role proposed for a return doesn't replace the removal's ceiling.
        own_role: Set(
            returning.map_or_else(|| role.as_str().into(), |member| member.own_role.clone())
        ),
        through_reach: Set(false),
        state: Set(state.into()),
        created_at: Set(existing.as_ref().map_or(now, |member| member.created_at)),
        updated_at: Set(now),
        removed_cause: Set(None),
        removed_actor_name: Set(returning.and_then(|member| member.removed_actor_name.clone())),
        return_needs_ok: Set(returning.is_some()),
        removed_at: Set(None),
        admitted_at: Set((state == "active").then_some(now).or(admitted_at)),
    };
    let repo = MemberRepository::builder()
        .connection(write.transaction())
        .build();
    Ok(if existing.is_some() {
        repo.update(model).await?
    } else {
        repo.insert(model).await?
    })
}

async fn require_sponsor_member(
    transaction: &DatabaseTransaction,
    caller: &Caller,
    space: &space::Model,
    members: &MemberRepository<'_, DatabaseTransaction>,
    (agent, agent_name): (Uuid, &str),
) -> Result<Option<member::Model>, AgentMembershipError> {
    let existing = members.by_agent(space.id, agent).await?;
    if read_role(transaction, caller.person_id(), &space.id.to_string())
        .await?
        .is_none()
    {
        let sponsor = members
            .any_by_space_and_account(&space.id.to_string(), caller.person_id())
            .await?;
        return refuse_nonmember_sponsor(
            transaction,
            caller,
            (existing.as_ref(), sponsor.as_ref()),
            agent_name,
        )
        .await;
    }
    Ok(existing)
}

enum SponsorStanding {
    Joins(Option<Box<member::Model>>),
    Member,
}

async fn sponsor_standing(
    transaction: &DatabaseTransaction,
    caller: &Caller,
    space: &space::Model,
    agent_row: Option<&member::Model>,
    agent_name: &str,
) -> Result<SponsorStanding, AgentMembershipError> {
    let id = space.id.to_string();
    if read_role(transaction, caller.person_id(), &id)
        .await?
        .is_some()
    {
        return Ok(SponsorStanding::Member);
    }
    let row = MemberRepository::builder()
        .connection(transaction)
        .build()
        .any_by_space_and_account(&id, caller.person_id())
        .await?;
    if sponsor_may_join_open(transaction, caller, space, row.as_ref()).await? {
        return Ok(SponsorStanding::Joins(row.map(Box::new)));
    }
    refuse_nonmember_sponsor(transaction, caller, (agent_row, row.as_ref()), agent_name).await
}

async fn refuse_nonmember_sponsor<T>(
    transaction: &DatabaseTransaction,
    caller: &Caller,
    (agent_row, sponsor_row): (Option<&member::Model>, Option<&member::Model>),
    agent_name: &str,
) -> Result<T, AgentMembershipError> {
    let departed_agent = agent_row.filter(|member| {
        member.account_id.to_string() == caller.person_id()
            && member.state == "removed"
            && matches!(
                member.removed_cause.as_deref(),
                Some("sponsor_left" | "sponsor_removed")
            )
    });
    let removed = sponsor_row
        .filter(|row| row.removed_cause.as_deref() == Some("lead_removed"))
        .or(departed_agent);
    if let Some(member) = removed {
        let sponsor = person_by_id(
            transaction,
            &caller.tenant_id,
            &member.account_id.to_string(),
        )
        .await
        .map_err(anyhow::Error::from)?
        .map(|person| person.name)
        .unwrap_or_default();
        // Sponsor removal retires the person's row before ending the agent's membership.
        let departure = departed_agent.filter(|agent| {
            agent.id == member.id
                || (agent.removed_cause.as_deref() == Some("sponsor_removed")
                    && agent
                        .removed_at
                        .is_some_and(|at| at >= member.removed_at.unwrap_or(member.updated_at)))
        });
        let space = match departure {
            Some(agent) => departure_space_name(transaction, agent).await?,
            None => None,
        };
        let names = (agent_name.to_owned(), space, sponsor);
        return Err(AgentMembershipError::Space(
            removed_member_error(transaction, caller, member, names).await,
        ));
    }
    Err(AgentMembershipError::SponsorNotMember)
}
