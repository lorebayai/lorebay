use crate::token_policy::space_refusal;
use std::collections::HashMap;
use std::slice::from_ref;

use lorebay_messages::{Catalogs, Message, Value, message};
use lorebay_types::{Reference, is_id_shaped};
use sea_orm::{DatabaseTransaction, DbErr};
use serde::{Deserialize, Serialize};
use thiserror::Error;
use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::agent_departure_notice::{departure_space_name, removed_member_error};
use super::agent_space_access::{join_refusal_space_name, join_withdrawn_error};
use super::person_request_withdraw::JOIN_WITHDRAWN_CAUSE;
use super::space_state::{SpaceEntry, open_space};
use super::stored::{require_stored_id, stored_id};
use crate::WriteOperation;
use crate::caller_policy::{target_space_row, visible_target_space};
use crate::entity::member;
use crate::entity::space::Model;
use crate::operation::{OperationAccess, OperationHandle};
use crate::repository::{KnowledgeRepository, MemberRepository, PersonRepository};
use crate::repository::{SpaceRepository, SpaceSlugRepository};
use crate::{
    CallContext, CallOperation, CallTarget, Caller, CallerError, LibraryState, OrgRole, TargetKind,
    Tenant, TenantError, TenantKind, TenantSlug, messages, namespace_name, person_by_id, read_role,
    require_live_tenant, resolve_tenant, tenants_by_id,
};

#[derive(Debug, Error)]
#[non_exhaustive]
pub enum SpaceAccessError {
    #[error("{}", self.message().english())]
    AgentDeclined { agent: String, space: String },
    #[error("{}", self.message().english())]
    AgentDisconnected {
        agent: String,
        space: String,
        removed_by: Option<String>,
    },
    #[error("{}", self.message().english())]
    AgentJoinWaiting { detail: Message },
    #[error("{}", self.message().english())]
    AgentJoinWithdrawn {
        agent: String,
        space: String,
        reason: Option<Message>,
    },
    #[error("{}", self.message().english())]
    Archived { space: String },
    #[error(transparent)]
    Caller(#[from] crate::CallerError),
    #[error("{}", self.message().english())]
    CommentRemovalRoleRequired { space: String },
    #[error(transparent)]
    Database(#[from] DbErr),
    #[error("{}", .0.english())]
    GoalDecisionOwnerRequired(Message),
    #[error("{}", self.message().english())]
    GoalEditOwnerRequired { goal: String, owner: String },
    #[error("{}", self.message().english())]
    GoalOwnerRequired,
    #[error("{}", self.message().english())]
    GoalPersonRequired { goal: String, owner: String },
    #[error("{}", self.message().english())]
    GoalRoleRequired { space: String },
    #[error("{}", sentence.english())]
    Held { reason: String, sentence: Message },
    #[error(transparent)]
    Internal(#[from] anyhow::Error),
    #[error("{}", self.message().english())]
    KnowledgeEraseRoleRequired { space: String },
    #[error("{}", self.message().english())]
    LayoutRoleRequired { space: String },
    /// An agent's person may not make this member change; `role` is the lowest that may.
    #[error("{}", self.message().english())]
    MemberRoleRequired { role: SpaceRole, space: String },
    #[error("{}", self.message().english())]
    NotFound,
    #[error("{}", self.message().english())]
    PermissionRequired,
    #[error("{}", self.message().english())]
    PinRoleRequired { space: String },
    #[error("{}", self.message().english())]
    RelayNotAllowed(Message),
    #[error("{0}")]
    SponsorRemoved(String),
    #[error("{}", self.message().english())]
    StalePlan,
    #[error(transparent)]
    Tenant(#[from] TenantError),
    #[error("{}", self.message().english())]
    ViewerOnly { space: String },
}

impl SpaceAccessError {
    pub(crate) fn unnamed_archive() -> Self {
        Self::Archived {
            space: String::new(),
        }
    }

    pub const fn code(&self) -> &'static str {
        match self {
            Self::AgentDeclined { .. } | Self::AgentJoinWithdrawn { .. } => "agent.declined",
            Self::AgentDisconnected { .. } => "agent.disconnected",
            Self::AgentJoinWaiting { .. } => "agent.join_waiting",
            Self::Archived { .. } => "space.archived",
            Self::Caller(error) => error.code(),
            Self::Database(_) | Self::Internal(_) => "server.internal",
            Self::GoalPersonRequired { .. } => "caller.person_only",
            Self::GoalDecisionOwnerRequired(_) | Self::GoalEditOwnerRequired { .. } => {
                "access.role_not_allowed"
            }
            Self::GoalOwnerRequired => "goal.owner_required",
            Self::Held { .. } => "space.held",
            Self::NotFound => "space.not_found",
            Self::PermissionRequired
            | Self::ViewerOnly { .. }
            | Self::LayoutRoleRequired { .. }
            | Self::MemberRoleRequired { .. }
            | Self::PinRoleRequired { .. }
            | Self::GoalRoleRequired { .. }
            | Self::KnowledgeEraseRoleRequired { .. }
            | Self::CommentRemovalRoleRequired { .. } => "access.role_not_allowed",
            Self::RelayNotAllowed(_) => "request.relay_not_allowed",
            Self::SponsorRemoved(_) => "space.sponsor_removed",
            Self::StalePlan => "server.timeout",
            Self::Tenant(error) => error.code(),
        }
    }

    /// The refusal's words; none for a failure that answers as a server error.
    pub fn message(&self) -> Message {
        let text = |value: &String| Value::Text(value.clone());
        match self {
            Self::AgentDeclined { agent, space } => message!(
                messages,
                "agent-declined",
                agent = text(agent),
                space = refusal_space(space)
            ),
            Self::AgentJoinWithdrawn {
                agent,
                space,
                reason,
            } => agent_join_withdrawn_words(text(agent), refusal_space(space), reason.as_ref()),
            Self::AgentDisconnected {
                agent,
                space,
                removed_by,
            } => agent_disconnected_words(
                text(agent),
                refusal_space(space),
                removed_by.as_ref().map(text),
            ),
            Self::Archived { space } if space.is_empty() => {
                message!(messages, "space-archived-unnamed")
            }
            Self::Archived { space } => message!(messages, "space-archived", space = text(space)),
            Self::Caller(error) => error.message(),
            Self::Database(_) | Self::Internal(_) => Message::default(),
            Self::MemberRoleRequired { role, space } => member_role_required(*role, text(space)),
            Self::CommentRemovalRoleRequired { space } => message!(
                messages,
                "core-access-role-not-allowed-comment-removal",
                space = text(space)
            ),
            Self::KnowledgeEraseRoleRequired { space } => knowledge_erase_role_required(space),
            Self::LayoutRoleRequired { space } => message!(
                messages,
                "core-access-role-not-allowed-layout",
                space = text(space)
            ),
            Self::PinRoleRequired { space } => message!(
                messages,
                "core-access-role-not-allowed-pin",
                space = text(space)
            ),
            Self::NotFound => message!(messages, "space-not-found"),
            Self::PermissionRequired => message!(messages, "core-access-role-not-allowed"),
            Self::ViewerOnly { space } => viewer_only_words(text(space)),
            Self::StalePlan => message!(messages, "core-server-timeout-stale-plan"),
            Self::Tenant(error) => error.message(),
            Self::AgentJoinWaiting { detail } => detail.clone(),
            Self::GoalDecisionOwnerRequired(detail) => detail.clone(),
            Self::GoalEditOwnerRequired { goal, owner }
            | Self::GoalPersonRequired { goal, owner } => goal_edit_owner(goal, owner),
            Self::GoalOwnerRequired => message!(messages, "goal-owner-required"),
            Self::GoalRoleRequired { space } => goal_role_required(text(space)),
            Self::Held { sentence, .. } | Self::RelayNotAllowed(sentence) => sentence.clone(),
            Self::SponsorRemoved(detail) => super::agent_only(detail.clone()),
        }
    }
}

/// The caller's own namespace, by its current slug.
#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct Namespace {
    pub id: String,
    pub slug: String,
    pub name: String,
    pub person_name: Option<String>,
    pub kind: TenantKind,
    pub address: String,
    pub role: Option<OrgRole>,
    pub permissions: Vec<String>,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum SpaceRole {
    Admin,
    Contributor,
    Owner,
    Viewer,
}

#[derive(Debug, Error)]
#[error("Invalid space role")]
pub struct SpaceRoleError;

impl TryFrom<&str> for SpaceRole {
    type Error = SpaceRoleError;

    fn try_from(value: &str) -> Result<Self, Self::Error> {
        match value {
            "admin" => Ok(Self::Admin),
            "contributor" => Ok(Self::Contributor),
            "owner" => Ok(Self::Owner),
            "viewer" => Ok(Self::Viewer),
            _ => Err(SpaceRoleError),
        }
    }
}

impl SpaceRole {
    /// The role as people read it.
    pub(super) const fn label(self) -> &'static str {
        match self {
            Self::Admin => "Admin",
            Self::Contributor => "Contributor",
            Self::Owner => "Owner",
            Self::Viewer => "Viewer",
        }
    }

    pub const fn rank(self) -> u8 {
        match self {
            Self::Viewer => 0,
            Self::Contributor => 1,
            Self::Admin => 2,
            Self::Owner => 3,
        }
    }

    pub fn capped(self, cap: Option<Self>) -> Self {
        cap.filter(|cap| cap.rank() < self.rank()).unwrap_or(self)
    }

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Admin => "admin",
            Self::Contributor => "contributor",
            Self::Owner => "owner",
            Self::Viewer => "viewer",
        }
    }

    /// Caps a person's role for an agent acting on their behalf.
    pub fn for_agent(self) -> Self {
        match self {
            Self::Admin | Self::Owner => Self::Contributor,
            role => role,
        }
    }

    pub(crate) fn for_caller(self, caller: &Caller) -> Self {
        if caller.is_agent() {
            self.for_agent()
        } else {
            self
        }
    }
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct SpaceReference {
    pub id: String,
}

/// A slug or ID that doesn't name the caller's live tenant, or a caller whose person isn't active in it, is `TenantError::NotFound`.
pub async fn read_namespace(
    state: &LibraryState,
    caller: &Caller,
    namespace: &str,
) -> Result<Namespace, TenantError> {
    state
        .run_read(caller, "get_namespace", CallTarget::None, async |handle| {
            namespace_at(state, caller, namespace, handle).await
        })
        .await
}

/// Resolves transport routing context without performing the client-facing namespace read.
pub async fn resolve_caller_namespace(
    state: &LibraryState,
    caller: &Caller,
    namespace: &str,
) -> Result<Namespace, TenantError> {
    state
        .run_read(
            caller,
            "resolve_caller_namespace",
            CallTarget::None,
            async |handle| namespace_at(state, caller, namespace, handle).await,
        )
        .await
}

fn goal_edit_owner(goal: &str, owner: &str) -> Message {
    message!(
        messages,
        "core-access-role-not-allowed-goal-edit-owner",
        goal = Value::Text(goal.to_owned()),
        owner = Value::Text(owner.to_owned())
    )
}

pub(super) fn refusal_space(space: &str) -> Value {
    if space.is_empty() {
        Value::Message(message!(messages, "unnamed-space"))
    } else {
        Value::Text(space.to_owned())
    }
}

fn agent_disconnected_words(agent: Value, space: Value, removed_by: Option<Value>) -> Message {
    match removed_by {
        Some(actor) => message!(
            messages,
            "agent-disconnected",
            agent = agent,
            space = space,
            actor = actor
        ),
        None => message!(
            messages,
            "agent-disconnected-open",
            agent = agent,
            space = space
        ),
    }
}

fn agent_join_withdrawn_words(agent: Value, space: Value, reason: Option<&Message>) -> Message {
    match reason {
        Some(reason) => {
            if reason.english().ends_with(['.', '!', '?']) {
                message!(
                    messages,
                    "agent-declined-withdrawn-reason",
                    agent = agent,
                    space = space,
                    reason = Value::Message(reason.clone())
                )
            } else {
                message!(
                    messages,
                    "agent-declined-withdrawn-reason-period",
                    agent = agent,
                    space = space,
                    reason = Value::Message(reason.clone())
                )
            }
        }
        None => message!(
            messages,
            "agent-declined-withdrawn",
            agent = agent,
            space = space
        ),
    }
}

fn goal_role_required(space: Value) -> Message {
    message!(
        messages,
        "core-access-role-not-allowed-goal-role",
        space = space
    )
}

fn knowledge_erase_role_required(space: &str) -> Message {
    message!(
        messages,
        "knowledge-erase-role-required",
        space = Value::Text(space.to_owned())
    )
}

fn member_role_required(role: SpaceRole, space: Value) -> Message {
    if role == SpaceRole::Owner {
        message!(
            messages,
            "core-access-role-not-allowed-member-owners",
            space = space
        )
    } else {
        message!(
            messages,
            "core-access-role-not-allowed-member-leads",
            space = space
        )
    }
}

async fn namespace_at(
    state: &LibraryState,
    caller: &Caller,
    namespace: &str,
    handle: OperationHandle<'_>,
) -> Result<Namespace, TenantError> {
    let transaction = handle.transaction();
    let tenant = check_caller_namespace(transaction, caller, namespace).await?;
    let permissions = state.permissions(transaction, caller).await?;
    let address = format!(
        "{}/{}",
        state.settings().web_base.trim_end_matches('/'),
        tenant.slug
    );
    let named = namespace_name(caller.tenant_kind, tenant.name);
    Ok(Namespace::builder()
        .id(tenant.id)
        .slug(tenant.slug)
        .name(named.name)
        .person_name(named.person_name)
        .kind(caller.tenant_kind)
        .address(address)
        .role(if caller.tenant_kind == TenantKind::Org {
            caller.org_role
        } else {
            None
        })
        .permissions(permissions)
        .build())
}

pub(crate) async fn check_caller_namespace(
    transaction: &DatabaseTransaction,
    caller: &Caller,
    namespace: &str,
) -> Result<Tenant, TenantError> {
    let tenant = match resolve_tenant(transaction, namespace).await {
        Ok(tenant) if tenant.id == caller.tenant_id => tenant,
        Ok(_) | Err(TenantError::NotFound) => {
            return Err(wrong_namespace_error(transaction, caller, namespace).await?);
        }
        Err(error) => return Err(error),
    };
    person_by_id(transaction, &tenant.id, caller.person_id())
        .await?
        .filter(|person| person.removed_at.is_none())
        .ok_or(TenantError::NotFound)?;
    if caller.tenant_kind == TenantKind::Org && caller.org_role.is_none() {
        return Err(anyhow::anyhow!("missing org role").into());
    }
    Ok(tenant)
}

async fn wrong_namespace_error(
    transaction: &DatabaseTransaction,
    caller: &Caller,
    namespace: &str,
) -> Result<TenantError, TenantError> {
    if !caller.is_agent() || TenantSlug::stored(namespace.to_owned()).is_err() {
        return Ok(TenantError::NotFound);
    }
    let Some(own) = tenants_by_id(transaction, from_ref(&caller.tenant_id))
        .await?
        .remove(&caller.tenant_id)
    else {
        return Ok(TenantError::NotFound);
    };
    Ok(CallerError::OtherNamespace {
        own: namespace_name(caller.tenant_kind, own.name).name,
    }
    .into())
}

#[derive(Clone, Debug, Eq, PartialEq, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct AgentSpaceChoice {
    pub id: String,
    /// Empty when a returning agent is still waiting for approval.
    pub name: String,
    pub waiting: bool,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum AgentSpace {
    Ambiguous(Vec<AgentSpaceChoice>),
    Found(String),
    MissingTarget(TargetKind),
}

/// Chooses the space an agent call targets, or its sole active or waiting space.
pub async fn resolve_agent_space(
    state: &LibraryState,
    caller: &Caller,
    operation: CallOperation,
    target: Option<(TargetKind, &str)>,
) -> Result<AgentSpace, SpaceAccessError> {
    let call_target = target.map_or(CallTarget::None, |(kind, id)| CallTarget::Object(kind, id));
    let result = state
        .run_read(caller, operation, call_target, async |handle| {
            let transaction = handle.transaction();
            if let Some((kind, _)) = target {
                return Ok(
                    match target_space_for_agent(transaction, caller, call_target).await? {
                        Some(id) => AgentSpace::Found(id),
                        None => AgentSpace::MissingTarget(kind),
                    },
                );
            }
            agent_space_choice(transaction, caller).await
        })
        .await;
    match result {
        Err(SpaceAccessError::Caller(CallerError::AgentNoSpace(detail))) if target.is_none() => {
            let choice = state
                .run_server_read(async |handle| {
                    agent_space_choice(handle.transaction(), caller).await
                })
                .await?;
            match choice {
                AgentSpace::Ambiguous(choices) if choices.is_empty() => {
                    Err(SpaceAccessError::Caller(CallerError::AgentNoSpace(detail)))
                }
                other => Ok(other),
            }
        }
        other => other,
    }
}

async fn agent_space_choice(
    transaction: &DatabaseTransaction,
    caller: &Caller,
) -> Result<AgentSpace, SpaceAccessError> {
    let agent = caller.agent()?;
    let spaces = MemberRepository::builder()
        .token_space(caller.token_space())
        .connection(transaction)
        .build()
        .agent_spaces(&caller.tenant_id, caller.person_id(), agent)
        .await?;
    Ok(match spaces.as_slice() {
        [] => AgentSpace::Ambiguous(Vec::new()),
        [(id, ..)] => AgentSpace::Found(id.to_string()),
        many => AgentSpace::Ambiguous(
            many.iter()
                .map(|(id, name, state, admitted_at)| {
                    let waiting = state == "pending";
                    AgentSpaceChoice {
                        id: id.to_string(),
                        name: if waiting && admitted_at.is_some() {
                            String::new()
                        } else {
                            name.clone()
                        },
                        waiting,
                    }
                })
                .collect(),
        ),
    })
}

async fn target_space_for_agent(
    transaction: &DatabaseTransaction,
    caller: &Caller,
    target: CallTarget<'_>,
) -> Result<Option<String>, SpaceAccessError> {
    let space = match target {
        CallTarget::Object(TargetKind::KnowledgeEntry, id) => {
            // Removed entries remain addressable for take-backs, so include unpublished rows.
            match KnowledgeRepository::builder()
                .connection(transaction)
                .build()
                .space_of(&caller.tenant_id, id, false)
                .await?
            {
                Some(space_id) => SpaceRepository::builder()
                    .connection(transaction)
                    .build()
                    .live_by_id(&space_id.to_string())
                    .await?
                    .filter(|found| Some(found.tenant_id) == stored_id(&caller.tenant_id)),
                None => None,
            }
        }
        other => target_space_row(transaction, caller, other).await?,
    };
    let Some(visible) = visible_target_space(transaction, caller, target, space.as_ref()).await?
    else {
        return Ok(None);
    };
    if let Some(agent) = caller.agent_id()
        && let Some(space_id) = stored_id(&visible.id)
    {
        let member = MemberRepository::builder()
            .token_space(caller.token_space())
            .connection(transaction)
            .build()
            .by_agent(space_id, agent)
            .await?
            .filter(|row| row.account_id.to_string() == caller.person_id());
        if member.is_none() {
            return Ok(None);
        }
    }
    Ok(Some(visible.id))
}

pub async fn resolve_space(
    transaction: &DatabaseTransaction,
    caller: &Caller,
    slug: &str,
) -> Result<SpaceReference, SpaceAccessError> {
    require_live_tenant(transaction, &caller.tenant_id).await?;
    let (space, _) = tenant_space(transaction, caller, slug).await?;
    Ok(SpaceReference {
        id: space.id.to_string(),
    })
}

pub(super) const READ_ROLES: &[SpaceRole] = &[
    SpaceRole::Admin,
    SpaceRole::Contributor,
    SpaceRole::Owner,
    SpaceRole::Viewer,
];
pub(super) const WRITE_ROLES: &[SpaceRole] =
    &[SpaceRole::Admin, SpaceRole::Contributor, SpaceRole::Owner];

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct AuthorizedSpace {
    pub space: Model,
    pub slug: String,
    pub role: SpaceRole,
}

/// The caller's space by its ID, or by a current or retained slug, with its current slug.
pub(crate) async fn tenant_space(
    transaction: &DatabaseTransaction,
    caller: &Caller,
    space: &str,
) -> Result<(Model, String), SpaceAccessError> {
    let spaces = SpaceRepository::builder().connection(transaction).build();
    let slugs = SpaceSlugRepository::builder()
        .connection(transaction)
        .build();
    let tenant = stored_id(&caller.tenant_id);
    match Reference::parse(space) {
        Reference::Id(id) => {
            let id = id.to_string();
            let found = spaces
                .live_by_id(&id)
                .await?
                .filter(|found| Some(found.tenant_id) == tenant)
                .ok_or(SpaceAccessError::NotFound)?;
            let current = slugs
                .current(&id)
                .await?
                .ok_or(SpaceAccessError::NotFound)?;
            Ok((found, current.slug))
        }
        Reference::Name(name) if is_id_shaped(name) => Err(SpaceAccessError::NotFound),
        Reference::Name(name) => {
            let row = slugs
                .by_slug(&caller.tenant_id, name)
                .await?
                .ok_or(SpaceAccessError::NotFound)?;
            let space_id = row.space_id.to_string();
            let found = spaces
                .live_by_id(&space_id)
                .await?
                .filter(|found| Some(found.tenant_id) == tenant)
                .ok_or(SpaceAccessError::NotFound)?;
            let current = if row.retained_at.is_none() {
                row.slug
            } else {
                slugs
                    .current(&space_id)
                    .await?
                    .ok_or(SpaceAccessError::NotFound)?
                    .slug
            };
            Ok((found, current))
        }
    }
}

pub(super) async fn read_operation_allowed(
    tx: &DatabaseTransaction,
    state: &LibraryState,
    caller: &Caller,
    target: CallTarget<'_>,
    operation: &'static str,
) -> anyhow::Result<bool> {
    Ok(state
        .allow_caller_policy(
            tx,
            &CallContext {
                caller,
                operation: CallOperation::Read(operation),
                target,
                space: None,
                person_add: None,
                new_agent: false,
                host_kind: None,
            },
        )
        .await?
        .is_ok())
}

pub(super) async fn check_space(
    access: OperationAccess<'_>,
    caller: &Caller,
    slug: &str,
    allowed_roles: &[SpaceRole],
) -> Result<AuthorizedSpace, SpaceAccessError> {
    check_space_in(access, caller, slug, allowed_roles, true).await
}

pub(super) async fn check_space_unlocked(
    access: OperationAccess<'_>,
    caller: &Caller,
    slug: &str,
    allowed_roles: &[SpaceRole],
) -> Result<AuthorizedSpace, SpaceAccessError> {
    check_space_in(access, caller, slug, allowed_roles, false).await
}

async fn check_space_in(
    access: OperationAccess<'_>,
    caller: &Caller,
    slug: &str,
    allowed_roles: &[SpaceRole],
    lock_agent: bool,
) -> Result<AuthorizedSpace, SpaceAccessError> {
    let mut authorized =
        check_space_membership(access, caller, slug, allowed_roles, lock_agent).await?;
    if let OperationAccess::Write(write) = access {
        authorized.space = open_space(
            write,
            authorized.space.id,
            SpaceEntry::Target(authorized.role),
        )
        .await?;
    }
    Ok(authorized)
}

pub(super) async fn check_space_membership(
    access: OperationAccess<'_>,
    caller: &Caller,
    slug: &str,
    allowed_roles: &[SpaceRole],
    lock_agent: bool,
) -> Result<AuthorizedSpace, SpaceAccessError> {
    let handle = access.handle();
    handle.check_live_tenant(&caller.tenant_id).await?;
    let (space, slug) = tenant_space(handle.transaction(), caller, slug).await?;
    if let OperationAccess::Write(write) = access
        && write
            .current_operation()
            .is_some_and(WriteOperation::targets_space)
    {
        lorebay_http::record_write_target_if_unset(Some(space.id));
    }
    if lock_agent {
        share_agent_membership(handle, caller, space.id).await?;
    }
    let role = role_in_space(handle, caller, &space.id.to_string()).await?;
    if role.is_none()
        && let Some(error) =
            token_outside_space(handle.transaction(), caller, Some(space.id)).await?
    {
        return Err(error.into());
    }
    let role = role.ok_or(SpaceAccessError::NotFound)?;
    if !allowed_roles.contains(&role) {
        if role == SpaceRole::Viewer
            && let Some(refusal) =
                local_viewer_refusal(handle.transaction(), caller, &space).await?
        {
            return Err(refusal);
        }
        return Err(SpaceAccessError::PermissionRequired);
    }
    Ok(AuthorizedSpace { space, slug, role })
}

pub(super) async fn local_viewer_refusal(
    transaction: &DatabaseTransaction,
    caller: &Caller,
    space: &Model,
) -> Result<Option<SpaceAccessError>, DbErr> {
    let Some(agent) = caller.agent_id() else {
        return Ok(None);
    };
    let members = MemberRepository::builder()
        .token_space(caller.token_space())
        .connection(transaction)
        .build();
    let Some(sponsor) = members
        .by_space_and_account(&space.id.to_string(), caller.person_id())
        .await?
    else {
        return Ok(None);
    };
    let local_viewer = sponsor.own_role == "viewer"
        || members.by_agent(space.id, agent).await?.is_some_and(|row| {
            row.state == "active"
                && row.account_id == sponsor.account_id
                && row.own_role == "viewer"
        });
    Ok(local_viewer.then(|| SpaceAccessError::ViewerOnly {
        space: space.name.clone(),
    }))
}

pub(super) async fn share_agent_membership(
    handle: OperationHandle<'_>,
    caller: &Caller,
    space: Uuid,
) -> Result<(), DbErr> {
    if matches!(handle, OperationHandle::Write(..))
        && let Some(agent) = caller.agent_id()
    {
        MemberRepository::builder()
            .token_space(caller.token_space())
            .connection(handle.transaction())
            .build()
            .share_agent(space, agent)
            .await?;
    }
    Ok(())
}

pub(super) async fn token_outside_space(
    tx: &DatabaseTransaction,
    caller: &Caller,
    space: Option<Uuid>,
) -> Result<Option<CallerError>, SpaceAccessError> {
    let Some(token) = caller.token.as_ref().filter(|token| token.space.is_some()) else {
        return Ok(None);
    };
    if space == token.space {
        return Ok(None);
    }
    if let Some(id) = space
        && read_role(tx, caller.person_id(), &id.to_string())
            .await?
            .is_none()
    {
        return Ok(None);
    }
    Ok(Some(CallerError::Refused(space_refusal(tx, token).await?)))
}

pub(crate) async fn role_in_space(
    handle: OperationHandle<'_>,
    caller: &Caller,
    space_id: &str,
) -> Result<Option<SpaceRole>, SpaceAccessError> {
    let transaction = handle.transaction();
    if caller
        .token_space()
        .is_some_and(|id| Some(id) != stored_id(space_id))
    {
        return Ok(None);
    }
    if !caller.is_agent() {
        return read_role(transaction, caller.person_id(), space_id).await;
    }
    let agent = require_stored_id(caller.agent()?)?;
    let Some(space) = stored_id(space_id) else {
        return Ok(None);
    };
    let Some(member) = MemberRepository::builder()
        .token_space(caller.token_space())
        .connection(transaction)
        .build()
        .by_agent(space, agent)
        .await?
        .filter(|row| row.account_id.to_string() == caller.person_id)
    else {
        return Ok(None);
    };
    if member.state != "active" {
        refuse_membership(transaction, handle.catalogs(), caller, &member).await?;
    }
    let Some(sponsor) = read_role(transaction, caller.person_id(), space_id).await? else {
        return Ok(None);
    };
    let role = SpaceRole::try_from(member.role.as_str()).map_err(anyhow::Error::from)?;
    Ok(Some(if sponsor == SpaceRole::Viewer {
        SpaceRole::Viewer
    } else {
        role.for_agent()
    }))
}

pub(crate) async fn roles_in_spaces(
    handle: OperationHandle<'_>,
    caller: &Caller,
    spaces: &[Uuid],
) -> Result<HashMap<Uuid, SpaceRole>, SpaceAccessError> {
    let refusing = Some(handle.catalogs());
    membership_roles(handle.transaction(), refusing, caller, spaces).await
}

pub(super) async fn readable_space_roles(
    transaction: &DatabaseTransaction,
    caller: &Caller,
    spaces: &[Uuid],
) -> Result<HashMap<Uuid, SpaceRole>, SpaceAccessError> {
    membership_roles(transaction, None, caller, spaces).await
}

/// With `refusing`, an agent's inactive membership is refused in those words, else skipped.
async fn membership_roles(
    transaction: &DatabaseTransaction,
    refusing: Option<&Catalogs>,
    caller: &Caller,
    spaces: &[Uuid],
) -> Result<HashMap<Uuid, SpaceRole>, SpaceAccessError> {
    let repo = MemberRepository::builder()
        .token_space(caller.token_space())
        .connection(transaction)
        .build();
    let sponsors = repo
        .by_spaces_and_account(spaces, caller.person_id())
        .await?;
    let mut roles = HashMap::new();
    if caller.is_agent() {
        let agent = require_stored_id(caller.agent()?)?;
        let members = repo.agent_memberships(agent, spaces).await?;
        let sponsors = sponsors
            .iter()
            .map(|row| (row.space_id, row))
            .collect::<HashMap<_, _>>();
        for member in members
            .into_iter()
            .filter(|row| row.account_id.to_string() == caller.person_id())
        {
            if member.state != "active" {
                if let Some(catalogs) = refusing {
                    refuse_membership(transaction, catalogs, caller, &member).await?;
                }
                continue;
            }
            if let Some(sponsor) = sponsors.get(&member.space_id) {
                let role =
                    SpaceRole::try_from(member.role.as_str()).map_err(anyhow::Error::from)?;
                roles.insert(
                    member.space_id,
                    if sponsor.role == "viewer" {
                        SpaceRole::Viewer
                    } else {
                        role.for_agent()
                    },
                );
            }
        }
    } else {
        for member in sponsors {
            roles.insert(
                member.space_id,
                SpaceRole::try_from(member.role.as_str()).map_err(anyhow::Error::from)?,
            );
        }
    }
    Ok(roles)
}

pub(super) async fn refuse_membership(
    transaction: &DatabaseTransaction,
    catalogs: &Catalogs,
    caller: &Caller,
    member: &member::Model,
) -> Result<(), SpaceAccessError> {
    let id = member.space_id.to_string();
    let space = SpaceRepository::builder()
        .connection(transaction)
        .build()
        .live_by_id(&id)
        .await?
        .ok_or(SpaceAccessError::NotFound)?
        .name;
    let agent = member
        .agent_name
        .clone()
        .ok_or_else(|| DbErr::Type("Missing agent member name".into()))?;
    Err(match member.state.as_str() {
        "removed" => {
            if member.removed_cause.as_deref() == Some("space_archived") {
                let role = read_role(transaction, caller.person_id(), &id).await?;
                let archived = SpaceAccessError::unnamed_archive();
                return Err(role.map_or(SpaceAccessError::NotFound, |_| archived));
            }
            if member.removed_cause.as_deref() == Some(JOIN_WITHDRAWN_CAUSE) {
                let space = join_refusal_space_name(transaction, member, space).await?;
                let named = (agent, space);
                let error =
                    Box::pin(join_withdrawn_error((transaction, catalogs), member, named)).await?;
                return Err(error);
            }
            let sponsor = person_by_id(
                transaction,
                &caller.tenant_id,
                &member.account_id.to_string(),
            )
            .await?
            .map(|person| person.name)
            .unwrap_or_default();
            let space = departure_space_name(transaction, member).await?;
            let names = (agent, space, sponsor);
            removed_member_error(transaction, caller, member, names).await
        }
        "declined" => SpaceAccessError::AgentDeclined {
            agent,
            space: join_refusal_space_name(transaction, member, space).await?,
        },
        "pending" => {
            let space = join_refusal_space_name(transaction, member, space).await?;
            let detail = super::agent_members::pending_waiting_line(
                (transaction, catalogs),
                &caller.tenant_id,
                (&agent, &space),
                member.id,
            )
            .await
            .map_err(anyhow::Error::from)?;
            SpaceAccessError::AgentJoinWaiting { detail }
        }
        _ => SpaceAccessError::Database(DbErr::Type("Invalid agent membership state".into())),
    })
}

pub(crate) async fn check_active_person(
    handle: OperationHandle<'_>,
    caller: &Caller,
) -> Result<(), SpaceAccessError> {
    handle.check_live_tenant(&caller.tenant_id).await?;
    require_active_person(handle.transaction(), caller).await
}

/// `check_active_person`'s person check, for a caller that has only the transaction.
pub(crate) async fn require_active_person(
    transaction: &DatabaseTransaction,
    caller: &Caller,
) -> Result<(), SpaceAccessError> {
    PersonRepository::builder()
        .connection(transaction)
        .build()
        .by_id(&caller.tenant_id, caller.person_id())
        .await?
        .filter(|person| person.removed_at.is_none())
        .ok_or(TenantError::NotFound)?;
    Ok(())
}

fn viewer_only_words(space: Value) -> Message {
    message!(
        messages,
        "core-access-role-not-allowed-viewer",
        space = space
    )
}
