use crate::{OverLimit, TaskTextError};
use lorebay_messages::{Message, Value as MessageValue, message};
use lorebay_storage::{PurgeClass, Scope, ScopeKind};
use lorebay_types::{CursorBinding, Reference, SortKey, is_id_shaped, now_millis, sha256_hex};
use sea_orm::{DatabaseTransaction, DbErr, IntoActiveModel, Set};
use serde::Serialize;
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::slice::from_ref;
use std::sync::Arc;
use thiserror::Error;
use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::departure::{assign_owners, planned_owner_promotions};
use super::leave::{LeaveRecipients, resolve_leave_recipients, resolve_viewer_goal_targets};
use super::person_roles::returning_role;
use super::{MemberFacts, PersonMemberRoles, parse_role};
use crate::domain::pagination::{cursor_binding, decode_keyset, encode_keyset};
use crate::domain::request_routing::{
    PassingPlan, PlannedRoster, pass_ineligible_requests, pass_member_requests,
    preview_passing_requests,
};
use crate::domain::space_state::{open_spaces, space_hold_at};
use crate::domain::stored::{require_stored_id, stored_id, stored_time};
use crate::domain::{
    GoalError, offer_goals_in, pass_ineligible_goals, pass_ineligible_goals_with_targets,
    preview_passing_goals_with_targets,
};
use crate::domain::{
    PersonalContextScope, check_active_person, delete_revision_private_rows,
    erase_personal_context, has_revision_private_rows, role_in_space, stored_adders,
    stored_joining_role, stored_visibility, tenant_space, valid_host_reason_code,
};
use crate::entity::{member, space, space_person};
use crate::events::{ALREADY_OWNER, ALREADY_VIEWER};
use crate::messages;
use crate::operation::object_refs;
use crate::repository::{
    GoalRepository, GroupedPersonRecord, GroupedRosterAfter, GroupedRosterQuery,
    MemberRemovalActor, MemberRepository, PersonRepository, PersonalContextRepository,
    SpaceRepository, TenantRepository,
};
use crate::{
    AgentDepartureInput, AgentMembershipEffect, AgentMembershipError, CallContext, CallOperation,
    CallTarget, Caller, CallerError, Confirmation, ConfirmationFacts, ConfirmationOperation,
    ConfirmationTarget, FactName, HOST_WORDS_FACT, HostReason, KnowledgeProposalVendor,
    LibraryState, OperationHandle, PageOptions, PageSizeError, Preview, Refs, SpaceAccessError,
    SpaceAdders, SpaceEntry, SpaceReference, SpaceRole, SpaceRoleCap, SpaceVisibility, TargetSpace,
    TaskKeyword, TenantError, TenantKind, Write, WriteAsk, WriteOperation, WriteSubject,
    agent_work_reason, apply_agent_departure, end_locked_space_sponsored_agent_work, folded_words,
    lock_agent_departure, lock_sponsor_work, lock_tenant_for_person_change, lock_tenant_for_write,
    open_space, preview_agent_departure, require_live_tenant, resolve_space, retry_stale_plan,
};

/// Names a sponsored agent, optionally bound to sponsor and agent IDs for a keyed write.
#[derive(Clone, Copy, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct AgentMemberTarget<'a> {
    pub agent: &'a str,
    pub sponsor: &'a str,
    #[builder(default = None)]
    pub resolved: Option<(Uuid, Uuid)>,
}

/// Whether a destructive member change has been confirmed against its preview.
#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum RemovalConfirmation {
    Approved,
    Confirmed(String),
    #[default]
    Preview,
}

impl RemovalConfirmation {
    /// Maps a wire `(confirm, confirmation)` pair to a direct confirmation state.
    pub fn from_wire(confirm: Option<bool>, confirmation: Option<String>) -> Self {
        match (confirm, confirmation) {
            (Some(true), Some(value)) => Self::Confirmed(value),
            _ => Self::Preview,
        }
    }
}

/// Which member-family preview shape produced a preview or changed refusal.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum MemberPreviewKind {
    Leave,
    Removal,
    Viewer,
}

impl MemberPreviewKind {
    fn confirm_error(self, preview: MemberRemovalPreview) -> SpaceMemberError {
        let preview = Box::new(preview);
        match self {
            Self::Leave => SpaceMemberError::ConfirmLeavePreview(preview),
            Self::Removal => SpaceMemberError::ConfirmPreview(preview),
            Self::Viewer => SpaceMemberError::ConfirmViewerPreview(preview),
        }
    }
}

/// The current effects of removing one person from a space, or of making them a Viewer.
#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct MemberRemovalPreview {
    pub person_name: String,
    pub space_name: String,
    pub goals: Vec<PassingGoalPreview>,
    pub agents: Vec<AgentRemovalPreview>,
    pub requests: Vec<PassingRequestsPreview>,
    #[builder(default = 0)]
    pub requests_withdrawn: u64,
    #[builder(default = String::new())]
    pub confirmation: String,
}

impl MemberRemovalPreview {
    /// What a removal says before its effects.
    pub fn departure_lines(&self) -> [Message; 2] {
        let (person, space) = (&self.person_name, &self.space_name);
        [
            message!(
                messages,
                "core-validation-failed-member-removal-access",
                person = MessageValue::Text(person.clone()),
                space = MessageValue::Text(space.clone())
            ),
            message!(
                messages,
                "core-validation-failed-member-removal-work",
                person = MessageValue::Text(person.clone())
            ),
        ]
    }

    /// What leaving a space says before its effects.
    pub fn leave_lines(&self) -> [Message; 2] {
        let space = &self.space_name;
        [
            message!(
                messages,
                "core-validation-failed-member-leave-access",
                space = MessageValue::Text(space.clone())
            ),
            message!(messages, "core-validation-failed-member-leave-work"),
        ]
    }
}

/// Work affected when a sponsored agent leaves.
#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct AgentRemovalPreview {
    pub agent_id: String,
    pub agent_name: String,
    pub tasks_canceled: u64,
    pub planned_tasks_returned: u64,
    pub requests_withdrawn: u64,
    pub goals_released: u64,
    /// Canceled tasks the preview reader may read, ordered by space and key.
    pub canceled_tasks: Vec<crate::AgentDepartureKey>,
    /// Returned tasks the preview reader may read, ordered by space and key.
    pub returned_tasks: Vec<crate::AgentDepartureKey>,
    /// Released goals the preview reader may read, ordered by space and key.
    #[builder(default = Vec::new())]
    pub released_goals: Vec<crate::AgentDepartureKey>,
    /// Withdrawn requests the preview reader may read, ordered by space and key.
    pub withdrawn_requests: Vec<crate::AgentDepartureKey>,
    #[builder(default = Vec::new())]
    pub outside_withdrawn_requests: Vec<crate::DepartureRequestName>,
}

/// One owned goal passing to a remaining person.
#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct PassingGoalPreview {
    pub goal_id: String,
    pub key: String,
    pub title: String,
    pub recipient: PreviewPerson,
}

/// Open requests passing to one remaining person.
#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct PassingRequestsPreview {
    pub recipient: PreviewPerson,
    pub count: u64,
}

/// A named recipient of work or Space ownership in a preview.
#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct PreviewPerson {
    pub id: String,
    pub username: String,
    pub name: String,
}

#[derive(Debug, Error)]
#[non_exhaustive]
pub enum SpaceMemberError {
    #[error(transparent)]
    Access(#[from] SpaceAccessError),
    #[error(transparent)]
    Caller(#[from] CallerError),
    #[error("{}", self.message().english())]
    ConfirmLeavePreview(Box<MemberRemovalPreview>),
    #[error("{}", self.message().english())]
    ConfirmPreview(Box<MemberRemovalPreview>),
    #[error("{}", self.message().english())]
    ConfirmViewerPreview(Box<MemberRemovalPreview>),
    #[error(transparent)]
    Database(#[from] DbErr),
    #[error("{}", .0.english())]
    GoalOfferNotAllowed(Message),
    #[error("{}", .0.english())]
    GoalStateInvalid(Message),
    #[error(transparent)]
    Internal(#[from] anyhow::Error),
    #[error("{}", self.message().english())]
    InvalidCursor,
    #[error("{}", detail.english())]
    InvalidInput {
        field: &'static str,
        code: &'static str,
        detail: Message,
    },
    #[error(transparent)]
    InvalidPageSize(#[from] PageSizeError),
    #[error("{}", self.message().english())]
    JoinPreview { space_name: String },
    #[error("{}", self.message().english())]
    KeywordTooLong(OverLimit),
    #[error("{}", self.message().english())]
    LastOwner,
    #[error("{}", self.message().english())]
    NotFound,
    #[error("{}", self.message().english())]
    PreviewChanged {
        kind: MemberPreviewKind,
        preview: Box<MemberRemovalPreview>,
    },
    #[error("{}", self.message().english())]
    RemovedByLead { person: String, space: String },
    #[error("{}", self.message().english())]
    UserNotFound,
}

impl SpaceMemberError {
    pub const fn code(&self) -> &'static str {
        match self {
            Self::KeywordTooLong(_) => "request.invalid_query",
            Self::Access(error) => error.code(),
            Self::Caller(error) => error.code(),
            Self::ConfirmLeavePreview(_)
            | Self::ConfirmPreview(_)
            | Self::ConfirmViewerPreview(_)
            | Self::InvalidInput { .. }
            | Self::JoinPreview { .. } => "validation.failed",
            Self::Database(_) | Self::Internal(_) => "server.internal",
            Self::GoalOfferNotAllowed(_) => "goal.offer_not_allowed",
            Self::GoalStateInvalid(_) => "goal.state_invalid",
            Self::InvalidCursor | Self::InvalidPageSize(_) => "request.invalid_query",
            Self::LastOwner => "space.last_owner",
            Self::NotFound => "space.not_found",
            Self::PreviewChanged { .. } => "request.preview_changed",
            Self::RemovedByLead { .. } => "access.role_not_allowed",
            Self::UserNotFound => "member.not_in_tenant",
        }
    }

    /// The refusal's words; none for a failure that answers as a server error.
    pub fn message(&self) -> Message {
        match self {
            Self::KeywordTooLong(length) => TaskTextError::TooLong(*length).message(),
            Self::Access(error) => error.message(),
            Self::Caller(error) => error.message(),
            Self::Database(_) | Self::Internal(_) => Message::default(),
            Self::InvalidPageSize(error) => error.message(),
            Self::ConfirmLeavePreview(_) => {
                message!(messages, "core-validation-failed-member-leave-confirm")
            }
            Self::ConfirmPreview(_) => {
                message!(messages, "core-validation-failed-member-removal-confirm")
            }
            Self::ConfirmViewerPreview(_) => {
                message!(messages, "core-validation-failed-member-viewer-confirm")
            }
            Self::InvalidCursor => message!(messages, "request-invalid-query-invalid-cursor"),
            Self::JoinPreview { .. } => {
                message!(messages, "core-validation-failed-member-join-confirm")
            }
            Self::LastOwner => message!(messages, "space-last-owner"),
            Self::NotFound => message!(messages, "core-space-not-found-member"),
            Self::PreviewChanged { .. } => message!(messages, "core-preview-changed"),
            Self::RemovedByLead { person, space } => message!(
                messages,
                "core-access-role-not-allowed-member-removed",
                person = MessageValue::Text(person.clone()),
                space = MessageValue::Text(space.clone())
            ),
            Self::UserNotFound => message!(messages, "member-not-in-tenant"),
            Self::GoalOfferNotAllowed(detail) | Self::GoalStateInvalid(detail) => detail.clone(),
            Self::InvalidInput { detail, .. } => detail.clone(),
        }
    }
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct SpaceMember {
    pub person_id: String,
    pub username: String,
    /// The person's display name, or the sponsor's for an agent.
    pub name: String,
    pub role: SpaceRole,
    pub space_role_cap: Option<SpaceRoleCap>,
    pub through_reach: bool,
    pub agent_name: Option<String>,
    pub agent_id: Option<String>,
}

/// `added` is false when the person was already in the space; the call then changed nothing.
#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct MemberAddition {
    pub member: SpaceMember,
    pub added: bool,
}

/// The kind of membership to include in a space roster.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum SpaceMemberKind {
    Agent,
    Person,
}

#[derive(Clone, Debug, Default, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct SpaceMemberFilters {
    /// Matches a person's role under their cap.
    pub role: Option<SpaceRole>,
    pub kind: Option<SpaceMemberKind>,
    pub q: Option<TaskKeyword>,
    pub former: bool,
}

#[derive(Clone, Debug, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct SpaceMemberFormer {
    pub joined_at: i64,
    pub left_at: i64,
}

#[derive(Clone, Debug, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct SpaceMemberPerson {
    pub id: String,
    pub username: String,
    pub name: String,
}

#[derive(Clone, Debug, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct SpaceMemberAgentIdentity {
    pub id: String,
    pub name: String,
    /// Set on the member list only.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[builder(default = None)]
    pub vendor: Option<KnowledgeProposalVendor>,
}

#[derive(Clone, Copy, Debug, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum SpaceMemberAgentState {
    Active,
    Pending,
}

#[derive(Clone, Debug, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct SpaceMemberAgent {
    pub kind: &'static str,
    pub agent: SpaceMemberAgentIdentity,
    pub role: SpaceRole,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub state: Option<SpaceMemberAgentState>,
    pub joined_at: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub former: Option<SpaceMemberFormer>,
}

#[derive(Clone, Debug, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct SpaceMemberGroup {
    pub kind: &'static str,
    pub person: SpaceMemberPerson,
    pub role: SpaceRole,
    pub space_role_cap: Option<SpaceRoleCap>,
    pub through_reach: bool,
    pub joined_at: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub former: Option<SpaceMemberFormer>,
    pub agents: Vec<SpaceMemberAgent>,
}

#[derive(Clone, Debug, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct SpaceMembersPage {
    pub items: Vec<SpaceMemberGroup>,
    pub counts: super::SpaceMemberCounts,
    pub visibility: Option<SpaceVisibility>,
    pub next_cursor: Option<String>,
}

pub async fn read_role(
    transaction: &DatabaseTransaction,
    person_id: &str,
    space_id: &str,
) -> Result<Option<SpaceRole>, SpaceAccessError> {
    let Some(space) = SpaceRepository::builder()
        .connection(transaction)
        .build()
        .live_by_id(space_id)
        .await?
    else {
        return Ok(None);
    };
    require_live_tenant(transaction, &space.tenant_id.to_string()).await?;
    Ok(MemberRepository::builder()
        .connection(transaction)
        .build()
        .by_space_and_account(space_id, person_id)
        .await?
        .map(|row| {
            SpaceRole::try_from(row.role.as_str()).map_err(|error| DbErr::Type(error.to_string()))
        })
        .transpose()?)
}

async fn add_vendor_marks(
    state: &LibraryState,
    transaction: &DatabaseTransaction,
    tenant_id: &str,
    page: &mut SpaceMembersPage,
) -> Result<(), SpaceMemberError> {
    let agent_ids = page
        .items
        .iter()
        .flat_map(|group| &group.agents)
        .map(|agent| require_stored_id(&agent.agent.id))
        .collect::<Result<Vec<_>, _>>()?;
    let marks = state
        .agent_vendor_marks(
            transaction,
            require_stored_id(tenant_id)?,
            &agent_ids,
            state.read_time(),
        )
        .await
        .map_err(SpaceMemberError::Internal)?;
    let agents = page.items.iter_mut().flat_map(|group| &mut group.agents);
    for (agent, id) in agents.zip(agent_ids) {
        agent.agent.vendor = marks
            .get(&id)
            .filter(|_| !agent.agent.name.is_empty())
            .map(KnowledgeProposalVendor::from);
    }
    Ok(())
}

pub async fn list_space_members(
    state: &LibraryState,
    caller: &Caller,
    slug: &str,
    options: PageOptions,
    filters: SpaceMemberFilters,
) -> Result<SpaceMembersPage, SpaceMemberError> {
    TaskKeyword::check_length(filters.q.as_ref(), state.settings().core.texts.search)
        .map_err(SpaceMemberError::KeywordTooLong)?;
    options.validate(state.settings().core.pages.largest)?;
    state
        .run_read(
            caller,
            "list_members",
            CallTarget::Space(slug),
            async |handle| {
                let tx = handle.transaction();
                handle
                    .check_live_tenant(&caller.tenant_id)
                    .await
                    .map_err(SpaceAccessError::from)?;
                let (space, _) = tenant_space(tx, caller, slug).await?;
                check_role(
                    handle,
                    caller,
                    SpaceReference {
                        id: space.id.to_string(),
                    },
                    READ_ROLES,
                )
                .await?;
                let mut page =
                    list_space_members_page(tx, caller, &space, &options, &filters).await?;
                add_vendor_marks(state, tx, &caller.tenant_id, &mut page).await?;
                Ok(page)
            },
        )
        .await
}

/// Only Owners grant Owner, Admins every other role, and Contributors, where they may add, Contributor or Viewer.
pub fn check_space_member_add_role(
    caller_role: SpaceRole,
    adders: SpaceAdders,
    role: SpaceRole,
) -> Result<(), SpaceAccessError> {
    match (caller_role, adders) {
        (SpaceRole::Owner, _) => Ok(()),
        (SpaceRole::Admin, _) if role != SpaceRole::Owner => Ok(()),
        (SpaceRole::Contributor, SpaceAdders::Contributors)
            if matches!(role, SpaceRole::Contributor | SpaceRole::Viewer) =>
        {
            Ok(())
        }
        _ => Err(SpaceAccessError::PermissionRequired),
    }
}

/// Whether the caller, or an agent's sponsor, may add people to the space now; an agent must be in it.
pub(crate) async fn may_add_people_to(
    state: &LibraryState,
    handle: OperationHandle<'_>,
    caller: &Caller,
    reference: &str,
) -> Result<bool, SpaceMemberError> {
    match check_people_adder(state, handle, caller, reference).await {
        Ok(()) => Ok(true),
        Err(
            SpaceMemberError::Caller(_)
            | SpaceMemberError::Access(
                SpaceAccessError::AgentDeclined { .. }
                | SpaceAccessError::AgentJoinWithdrawn { .. }
                | SpaceAccessError::AgentDisconnected { .. }
                | SpaceAccessError::AgentJoinWaiting { .. }
                | SpaceAccessError::Archived { .. }
                | SpaceAccessError::Caller(_)
                | SpaceAccessError::Held { .. }
                | SpaceAccessError::NotFound
                | SpaceAccessError::PermissionRequired
                | SpaceAccessError::ViewerOnly { .. }
                | SpaceAccessError::SponsorRemoved(_)
                | SpaceAccessError::Tenant(TenantError::NotFound),
            ),
        ) => Ok(false),
        Err(error) => Err(error),
    }
}

async fn check_people_adder(
    state: &LibraryState,
    handle: OperationHandle<'_>,
    caller: &Caller,
    reference: &str,
) -> Result<(), SpaceMemberError> {
    let person = Caller {
        agent: None,
        agent_sign_in_id: None,
        agent_session_key: None,
        ..caller.clone()
    };
    // Viewer is the lowest role, so anyone who may add at all may add it.
    let space = member_add_space(handle, &person, reference, Some(SpaceRole::Viewer)).await?;
    let tx = handle.transaction();
    if caller.is_agent() {
        if role_in_space(handle, caller, &space.checked.id)
            .await?
            .is_none()
        {
            return Err(SpaceAccessError::NotFound.into());
        }
        let read = CallContext::builder()
            .caller(caller)
            .operation(CallOperation::Read("list_people"))
            .target(CallTarget::Space(&space.checked.id))
            .build();
        state.allow_caller_policy(tx, &read).await??;
    }
    space.ask_policy(state, tx, &person, reference).await
}

/// Adds a person, restarting the whole write if its admission facts change.
pub async fn add_space_member(
    state: &LibraryState,
    caller: &Caller,
    slug: &str,
    username: &str,
    role: impl Into<Option<SpaceRole>>,
) -> Result<MemberAddition, SpaceMemberError> {
    let role = role.into();
    retry_stale_plan(
        state.settings().core.write_tries,
        || {
            state.run_write(async |write| {
                add_space_member_in(write, caller, slug, (username, None), role)
                    .await
                    .map(|(addition, _)| addition)
            })
        },
        |error| matches!(error, SpaceMemberError::Access(SpaceAccessError::StalePlan)),
    )
    .await
}

/// Asks about an eligible addition in a read snapshot, including without operation registration.
pub async fn preview_add_member(
    state: &LibraryState,
    caller: &Caller,
    reference: &str,
    username: &str,
    role: impl Into<Option<SpaceRole>>,
) -> Result<Preview, SpaceMemberError> {
    let role = role.into();
    state
        .run_server_read(async |handle| {
            let (caller, space) =
                read_member_add_space(state, handle, caller, reference, role).await?;
            let tx = handle.transaction();
            space.ask_policy(state, tx, &caller, reference).await?;
            let target = member_add_target(tx, &caller, space, (username, None)).await?;
            if target.active().is_some() {
                return Ok(Preview::default());
            }
            Ok(state
                .preview_entitlements(tx, &target.ask(&caller, &target.person.id.to_string()))
                .await?)
        })
        .await
}

/// Resolves a space and grantable role before the transport claims a write key.
pub async fn resolve_add_member_space(
    state: &LibraryState,
    caller: &Caller,
    reference: &str,
    role: Option<SpaceRole>,
) -> Result<Uuid, SpaceMemberError> {
    state
        .run_server_read(async |handle| {
            let (_, space) = read_member_add_space(state, handle, caller, reference, role).await?;
            Ok(space.id)
        })
        .await
}

pub(crate) async fn authorize_add_member_repeat(
    state: &LibraryState,
    caller: &Caller,
    (reference, pinned): (&str, Uuid),
    role: Option<SpaceRole>,
) -> Result<(), SpaceMemberError> {
    state
        .run_server_read(async |handle| {
            let (caller, space) = read_member_add_space(state, handle, caller, reference, role)
                .await
                .map_err(stale_if_changed)?;
            if space.id != pinned {
                return Err(SpaceAccessError::StalePlan.into());
            }
            space
                .ask_policy(state, handle.transaction(), &caller, reference)
                .await
        })
        .await
}

/// Adds a person in the supplied write transaction.
/// On `SpaceAccessError::StalePlan`, roll back the whole transaction, including any host
/// writes and idempotency claim, and retry the original inputs with [`retry_stale_plan`].
pub async fn add_space_member_in(
    write: &mut Write<'_>,
    caller: &Caller,
    slug: &str,
    person: (&str, Option<Uuid>),
    role: impl Into<Option<SpaceRole>>,
) -> Result<(MemberAddition, Uuid), SpaceMemberError> {
    add_member_in(write, caller, (slug, None), person, role.into()).await
}

/// Adds a member to a space pinned by the transport before it claims a key.
/// On `SpaceAccessError::StalePlan`, roll back the whole transaction, including any host
/// writes and idempotency claim, and resolve the original inputs again with [`retry_stale_plan`].
pub async fn add_space_member_at_in(
    write: &mut Write<'_>,
    caller: &Caller,
    (reference, pinned): (&str, Uuid),
    username: &str,
    role: Option<SpaceRole>,
) -> Result<(MemberAddition, Uuid), SpaceMemberError> {
    add_member_in(
        write,
        caller,
        (reference, Some(pinned)),
        (username, None),
        role,
    )
    .await
}

#[derive(PartialEq)]
struct MemberAddSpace {
    id: Uuid,
    checked: TargetSpace,
    slug: String,
    visibility: Option<SpaceVisibility>,
    caller_role: SpaceRole,
    grant: SpaceRole,
}

impl MemberAddSpace {
    async fn ask_policy(
        &self,
        state: &LibraryState,
        tx: &DatabaseTransaction,
        caller: &Caller,
        reference: &str,
    ) -> Result<(), SpaceMemberError> {
        let call = CallContext::builder()
            .caller(caller)
            .operation(WriteOperation::AddMember)
            .target(CallTarget::Space(reference))
            .space(Some(&self.checked))
            .build();
        state.allow_call(tx, &call).await??;
        Ok(())
    }
}

#[derive(PartialEq)]
struct MemberAddTarget {
    space: MemberAddSpace,
    person: space_person::Model,
    membership: Option<member::Model>,
}

impl MemberAddTarget {
    fn grant(&self) -> Result<(SpaceRole, bool), DbErr> {
        let lead = matches!(self.space.caller_role, SpaceRole::Owner | SpaceRole::Admin);
        let role = if lead {
            self.space.grant
        } else {
            returning_role(self.space.grant, self.membership.as_ref())?
        };
        Ok((role, lead))
    }

    fn active(&self) -> Option<&member::Model> {
        self.membership.as_ref().filter(|row| row.state == "active")
    }

    fn ask<'a>(&'a self, caller: &'a Caller, person_id: &'a str) -> WriteAsk<'a> {
        WriteAsk {
            operation: WriteOperation::AddMember,
            caller: Some(caller),
            space_id: Some(&self.space.checked.id),
            subject: Some(WriteSubject::Person(person_id)),
        }
    }
}

async fn read_member_add_space(
    state: &LibraryState,
    handle: OperationHandle<'_>,
    caller: &Caller,
    reference: &str,
    role: Option<SpaceRole>,
) -> Result<(Caller, MemberAddSpace), SpaceMemberError> {
    caller.person()?;
    let caller = admission_caller(state.read_caller(handle.transaction(), caller).await)?;
    let space = member_add_space(handle, &caller, reference, role).await?;
    Ok((caller, space))
}

async fn member_add_space(
    handle: OperationHandle<'_>,
    caller: &Caller,
    reference: &str,
    role: Option<SpaceRole>,
) -> Result<MemberAddSpace, SpaceMemberError> {
    caller.person()?;
    check_active_person(handle, caller).await?;
    if reference.contains('\0') {
        return Err(SpaceAccessError::NotFound.into());
    }
    let tx = handle.transaction();
    let (space, slug) = tenant_space(tx, caller, reference).await?;
    let id = space.id.to_string();
    let caller_role = role_in_space(handle, caller, &id)
        .await?
        .ok_or(SpaceAccessError::NotFound)?;
    if space.state == "archived" {
        return Err(SpaceAccessError::Archived { space: space.name }.into());
    }
    if let Some(hold) = space_hold_at(tx, &space).await? {
        return Err(hold.refusal(handle.catalogs()).into());
    }
    let grant = role.map_or_else(|| stored_joining_role(&space.joining_role), Ok)?;
    check_space_member_add_role(caller_role, stored_adders(&space.adders)?, grant)?;
    Ok(MemberAddSpace {
        id: space.id,
        checked: TargetSpace {
            id,
            name: space.name,
        },
        slug,
        visibility: stored_visibility(space.visibility.as_deref())?,
        caller_role,
        grant,
    })
}

async fn member_add_target(
    tx: &DatabaseTransaction,
    caller: &Caller,
    space: MemberAddSpace,
    (username, bound): (&str, Option<Uuid>),
) -> Result<MemberAddTarget, SpaceMemberError> {
    let people = PersonRepository::builder().connection(tx).build();
    let (by_id, target) = match Reference::parse(username) {
        Reference::Id(id) => (
            true,
            people.by_id(&caller.tenant_id, &id.to_string()).await?,
        ),
        Reference::Name(name) if is_id_shaped(name) => {
            return Err(SpaceAccessError::NotFound.into());
        }
        Reference::Name(name) => (
            false,
            people.active_by_username(&caller.tenant_id, name).await?,
        ),
    };
    if by_id && target.is_none() {
        return Err(SpaceAccessError::NotFound.into());
    }
    if caller.tenant_kind == TenantKind::Personal
        && target
            .as_ref()
            .is_none_or(|person| person.id.to_string() != caller.person_id)
    {
        let tenant = TenantRepository::builder()
            .connection(tx)
            .build()
            .by_id(&caller.tenant_id)
            .await?
            .ok_or(SpaceAccessError::NotFound)?;
        return Err(
            SpaceAccessError::from(TenantError::PersonalNamespace { name: tenant.name }).into(),
        );
    }
    let person = target
        .filter(|person| person.removed_at.is_none())
        .ok_or(SpaceMemberError::UserNotFound)?;
    if bound.is_some_and(|id| id != person.id) {
        return Err(SpaceAccessError::StalePlan.into());
    }
    let membership = MemberRepository::builder()
        .connection(tx)
        .build()
        .any_by_space_and_account(&space.checked.id, &person.id.to_string())
        .await?;
    check_removed_by_lead(&space, &person.name, membership.as_ref())?;
    Ok(MemberAddTarget {
        space,
        person,
        membership,
    })
}

/// An addition the person may make now, as their own call would judge it before the limits.
pub(crate) async fn eligible_addition(
    handle: OperationHandle<'_>,
    caller: &Caller,
    (space, person): (&str, &str),
    role: Option<SpaceRole>,
) -> Result<EligibleAddition, SpaceMemberError> {
    let space = member_add_space(handle, caller, space, role).await?;
    let plan = member_add_target(handle.transaction(), caller, space, (person, None)).await?;
    Ok(EligibleAddition {
        role: plan.grant()?.0,
        person: plan.person,
    })
}

/// The right to add someone with this role, or the joining role, without judging whom.
pub(crate) async fn check_adder(
    handle: OperationHandle<'_>,
    caller: &Caller,
    space: &str,
    role: Option<SpaceRole>,
) -> Result<(), SpaceMemberError> {
    member_add_space(handle, caller, space, role).await?;
    Ok(())
}

pub(crate) struct EligibleAddition {
    pub person: space_person::Model,
    pub role: SpaceRole,
}

/// The addition in the current write, whose person and roster the caller has locked.
pub(crate) async fn add_member(
    write: &mut Write<'_>,
    caller: &Caller,
    (space, person): (&str, &str),
    role: SpaceRole,
) -> Result<(), SpaceMemberError> {
    let handle = OperationHandle::Read(write.transaction(), &write.state().settings().catalogs);
    let space = member_add_space(handle, caller, space, Some(role)).await?;
    let plan = member_add_target(write.transaction(), caller, space, (person, None)).await?;
    finish_member_add(write, caller, plan).await?;
    Ok(())
}

async fn add_member_in(
    write: &mut Write<'_>,
    caller: &Caller,
    (reference, pinned): (&str, Option<Uuid>),
    subject: (&str, Option<Uuid>),
    role: Option<SpaceRole>,
) -> Result<(MemberAddition, Uuid), SpaceMemberError> {
    caller.person()?;
    // Owned, so that later writes can borrow `write` again.
    let catalogs = Arc::clone(&write.state().settings().catalogs);
    let tx = write.transaction();
    let caller = admission_caller(write.state().read_caller(tx, caller).await)?;
    let handle = OperationHandle::Read(tx, &catalogs);
    let observed = member_add_space(handle, &caller, reference, role).await;
    let space = if let Some(id) = pinned {
        let space = observed.map_err(stale_if_changed)?;
        if space.id != id {
            return Err(SpaceAccessError::StalePlan.into());
        }
        space
    } else {
        observed?
    };
    write
        .begin_add_member(&caller, reference, &space.checked)
        .await??;
    write.check_space(&space.checked.id)?;
    let tx = write.transaction();
    let plan = member_add_target(tx, &caller, space, subject).await?;
    let refreshed = admission_caller(write.state().refresh_caller(tx, &caller).await)
        .map_err(stale_if_changed)?;
    check_admission_caller(&caller, &refreshed)?;
    lock_tenant_for_write(tx, &caller.tenant_id)
        .await
        .map_err(SpaceAccessError::from)
        .map_err(SpaceMemberError::from)
        .map_err(stale_if_changed)?;
    let handle = OperationHandle::Read(tx, &catalogs);
    recheck_member_add(handle, &caller, (reference, role), subject, &plan).await?;
    if plan.active().is_none() {
        let id = plan.person.id.to_string();
        let ask = plan.ask(&caller, &id);
        write
            .allow_write(&caller, ask.operation, ask.space_id, ask.subject)
            .await??;
    }
    let tx = write.transaction();
    let handle = OperationHandle::Read(tx, &catalogs);
    let person_id = plan.person.id;
    lock_member_person(tx, &caller, (subject.0, Some(person_id)))
        .await?
        .ok_or(SpaceAccessError::StalePlan)?;
    MemberRepository::builder()
        .connection(tx)
        .build()
        .lock_space(&plan.space.checked.id)
        .await?;
    let refreshed =
        admission_caller(write.state().read_caller(tx, &caller).await).map_err(stale_if_changed)?;
    check_admission_caller(&caller, &refreshed)?;
    recheck_member_add(handle, &caller, (reference, role), subject, &plan).await?;
    finish_member_add(write, &caller, plan).await
}

fn check_removed_by_lead(
    space: &MemberAddSpace,
    person: &str,
    membership: Option<&member::Model>,
) -> Result<(), SpaceMemberError> {
    let lead = matches!(space.caller_role, SpaceRole::Owner | SpaceRole::Admin);
    let cause = membership.and_then(|row| row.removed_cause.as_deref());
    if !lead && cause == Some("lead_removed") {
        return Err(SpaceMemberError::RemovedByLead {
            person: person.to_owned(),
            space: space.checked.name.clone(),
        });
    }
    Ok(())
}

fn admission_caller(result: anyhow::Result<Option<Caller>>) -> Result<Caller, SpaceMemberError> {
    let caller = result.map_err(|error| match error.downcast::<CallerError>() {
        Ok(error) => SpaceMemberError::from(error),
        Err(error) => match error.downcast::<TenantError>() {
            Ok(error) => SpaceAccessError::from(error).into(),
            Err(error) => error.into(),
        },
    })?;
    caller.ok_or_else(|| SpaceAccessError::NotFound.into())
}

fn check_admission_caller(expected: &Caller, refreshed: &Caller) -> Result<(), SpaceAccessError> {
    if expected != refreshed {
        return Err(SpaceAccessError::StalePlan);
    }
    Ok(())
}

fn stale_if_changed(error: SpaceMemberError) -> SpaceMemberError {
    match error {
        SpaceMemberError::NotFound
        | SpaceMemberError::UserNotFound
        | SpaceMemberError::RemovedByLead { .. }
        | SpaceMemberError::Caller(CallerError::AccountDeleted | CallerError::AccountStopped)
        | SpaceMemberError::Access(
            SpaceAccessError::NotFound
            | SpaceAccessError::Archived { .. }
            | SpaceAccessError::Held { .. }
            | SpaceAccessError::PermissionRequired
            | SpaceAccessError::ViewerOnly { .. }
            | SpaceAccessError::Tenant(TenantError::NotFound | TenantError::PersonalNamespace { .. }),
        ) => SpaceAccessError::StalePlan.into(),
        error => error,
    }
}

async fn recheck_member_add(
    handle: OperationHandle<'_>,
    caller: &Caller,
    (reference, role): (&str, Option<SpaceRole>),
    subject: (&str, Option<Uuid>),
    plan: &MemberAddTarget,
) -> Result<(), SpaceMemberError> {
    let tx = handle.transaction();
    let space = member_add_space(handle, caller, reference, role)
        .await
        .map_err(stale_if_changed)?;
    if plan.space != space {
        return Err(SpaceAccessError::StalePlan.into());
    }
    let current = member_add_target(tx, caller, space, subject)
        .await
        .map_err(stale_if_changed)?;
    if *plan != current {
        return Err(SpaceAccessError::StalePlan.into());
    }
    Ok(())
}

async fn finish_member_add(
    write: &mut Write<'_>,
    caller: &Caller,
    plan: MemberAddTarget,
) -> Result<(MemberAddition, Uuid), SpaceMemberError> {
    let person_id = plan.person.id;
    let id = plan.space.id;
    let (role, ends_lowered) = plan.grant()?;
    let reference = SpaceReference {
        id: plan.space.checked.id,
    };
    // The planned role already passed the add rules, which admit a Contributor in some spaces.
    let authorized = check_role(write.handle(), caller, reference, &[plan.space.caller_role])
        .await
        .map_err(SpaceMemberError::from)
        .map_err(stale_if_changed)?;
    let space = open_space(write, id, SpaceEntry::Target(authorized.role))
        .await
        .map_err(SpaceMemberError::from)
        .map_err(stale_if_changed)?;
    if let Some(existing) = plan.membership.as_ref().filter(|row| row.state == "active") {
        write.finish_without_record();
        return existing_member(plan.person, existing).map(|addition| (addition, person_id));
    }
    let roles = PersonMemberRoles::of(&plan.person, role)?;
    save_person_member(
        write,
        plan.membership,
        (space.tenant_id, id, person_id),
        roles,
        ends_lowered,
    )
    .await?;
    write.record(
        WriteOperation::AddMember,
        &caller.tenant_id,
        vec![object_refs("person", person_id, Some(id))],
    );
    Ok((
        member_addition(
            person_member(plan.person, role, roles.through_reach()),
            true,
        ),
        person_id,
    ))
}

/// Making a person a Viewer needs `confirm`; without it, `ConfirmViewerPreview` lists the effects.
pub async fn change_space_member_role_in(
    write: &mut Write<'_>,
    caller: &Caller,
    slug: &str,
    person: (&str, Option<Uuid>),
    (role, confirmation, goals): (SpaceRole, RemovalConfirmation, &BTreeMap<String, String>),
) -> Result<SpaceMember, SpaceMemberError> {
    caller.person()?;
    write
        .begin_operation(
            caller,
            WriteOperation::ChangeMember,
            CallTarget::Space(slug),
        )
        .await??;
    change_member_role(write, caller, slug, person, (role, confirmation, goals)).await
}

/// The role change in the current write, for the person's own call or their agent's approval.
pub(crate) async fn change_member_role(
    write: &mut Write<'_>,
    caller: &Caller,
    slug: &str,
    person: (&str, Option<Uuid>),
    (role, confirmation, goals): (SpaceRole, RemovalConfirmation, &BTreeMap<String, String>),
) -> Result<SpaceMember, SpaceMemberError> {
    let (target, account, space_name) =
        mutation_target(write, caller, slug, person, Some(role)).await?;
    if role == SpaceRole::Viewer && parse_role(&target.own_role)? == SpaceRole::Viewer {
        write.finish_without_record();
        return Ok(person_member(account, role, target.through_reach));
    }
    let goal_targets = if role == SpaceRole::Viewer {
        if account.id.to_string() == caller.person_id() && !goals.is_empty() {
            return Err(SpaceMemberError::InvalidInput {
                field: "goals",
                code: "invalid",
                detail: message!(messages, "core-validation-failed-member-viewer-self-goals"),
            });
        }
        resolve_viewer_goal_targets(write.transaction(), caller, &target, goals).await?
    } else {
        BTreeMap::new()
    };
    let roles = PersonMemberRoles::of(&account, role)?;
    if role == SpaceRole::Viewer {
        verify_person_viewer_confirmation(
            write,
            caller,
            &target,
            (&account.name, &space_name),
            confirmation,
        )
        .await?;
    }
    let changed = (target.space_id, target.account_id);
    let previous = parse_role(&target.role)?;
    let previous_own = parse_role(&target.own_role)?;
    let through_reach = target.through_reach;
    let mut model = target.into_active_model();
    roles.set_on(&mut model);
    if account.id.to_string() != caller.person_id() {
        if role.rank() < previous_own.rank() {
            model.lowered_role = Set(Some(role.as_str().to_owned()));
            model.lowered_at = Set(Some(write.clock_time().fixed_offset()));
        } else if role != previous_own || through_reach {
            model.lowered_role = Set(None);
            model.lowered_at = Set(None);
        }
    }
    model.updated_at = Set(stored_time(now_millis().map_err(anyhow::Error::from)?)?);
    MemberRepository::builder()
        .connection(write.transaction())
        .build()
        .update(model)
        .await?;
    let authorized = (roles.authorized(), previous);
    apply_role_effects(write, caller, changed, authorized, &goal_targets).await?;
    Ok(person_member(account, role, roles.through_reach()))
}

async fn apply_role_effects(
    write: &mut Write<'_>,
    caller: &Caller,
    (affected_space, changed_person): (Uuid, Uuid),
    (authorized, previous): (SpaceRole, SpaceRole),
    goal_targets: &BTreeMap<Uuid, Uuid>,
) -> Result<(), SpaceMemberError> {
    let tenant = &caller.tenant_id;
    let refs = object_refs("person", changed_person, Some(affected_space));
    let transfers = if authorized != SpaceRole::Owner {
        pass_ineligible_goals(
            write,
            tenant,
            &[affected_space],
            (changed_person, None),
            ("role_changed", None),
        )
        .await?
    } else {
        Vec::new()
    };
    let effects = if authorized == SpaceRole::Viewer {
        end_locked_space_sponsored_agent_work(
            write,
            tenant,
            &changed_person.to_string(),
            (affected_space, AgentMembershipEffect::Keep),
            "sponsor_role_changed",
        )
        .await?
    } else {
        crate::AgentDeparture::default()
    };
    pass_ineligible_requests(
        write,
        tenant,
        &[affected_space],
        changed_person,
        ("role_changed", None),
    )
    .await?;
    let offers: Vec<(Uuid, Uuid)> = transfers
        .into_iter()
        .filter_map(|(_, goal_id, _, to)| {
            goal_targets
                .get(&goal_id)
                .copied()
                .filter(|&recipient| recipient != to)
                .map(|recipient| (goal_id, recipient))
        })
        .collect();
    if !offers.is_empty() {
        offer_goals_in(write, caller, affected_space, &offers)
            .await
            .map_err(goal_offer_error)?;
    }
    let metadata = match previous {
        SpaceRole::Viewer => Some((ALREADY_VIEWER.into(), json!(true))),
        SpaceRole::Owner => Some((ALREADY_OWNER.into(), json!(true))),
        _ => None,
    };
    let metadata = metadata.into_iter().collect();
    write.record_metadata(WriteOperation::ChangeMember, tenant, vec![refs], metadata);
    write.record_departure(&effects)?;
    Ok(())
}

/// Changes an active agent's space role within its sponsor's authorized role.
#[expect(
    clippy::too_many_arguments,
    reason = "Direct callers supply the agent and sponsor references without a resolved target."
)]
pub async fn change_agent_member_role(
    state: &LibraryState,
    caller: &Caller,
    slug: &str,
    agent: &str,
    sponsor: &str,
    role: SpaceRole,
) -> Result<SpaceMember, SpaceMemberError> {
    let target = AgentMemberTarget {
        agent,
        sponsor,
        resolved: None,
    };
    state
        .run_retrying_write(async |write| {
            change_agent_member_role_in(write, caller, slug, target, role).await
        })
        .await
}

/// Applies the agent role change and any Viewer effects in the same write.
pub async fn change_agent_member_role_in(
    write: &mut Write<'_>,
    caller: &Caller,
    slug: &str,
    target: AgentMemberTarget<'_>,
    role: SpaceRole,
) -> Result<SpaceMember, SpaceMemberError> {
    change_agent_member_role_confirmed_in(
        write,
        caller,
        slug,
        target,
        (role, RemovalConfirmation::Approved),
    )
    .await
}

/// A Viewer change with `Preview` or missing value returns its effects without changing the agent.
pub async fn change_agent_member_role_confirmed_in(
    write: &mut Write<'_>,
    caller: &Caller,
    slug: &str,
    target: AgentMemberTarget<'_>,
    change: (SpaceRole, RemovalConfirmation),
) -> Result<SpaceMember, SpaceMemberError> {
    caller.person()?;
    write
        .begin_operation(
            caller,
            WriteOperation::ChangeMember,
            CallTarget::Space(slug),
        )
        .await??;
    change_agent_role(write, caller, slug, target, change).await
}

/// The agent's role change in the current write, shared as `change_member_role` is.
pub(crate) async fn change_agent_role(
    write: &mut Write<'_>,
    caller: &Caller,
    slug: &str,
    target: AgentMemberTarget<'_>,
    (role, confirmation): (SpaceRole, RemovalConfirmation),
) -> Result<SpaceMember, SpaceMemberError> {
    validate_agent_member_target(target)?;
    let tx = write.transaction();
    lock_tenant_for_write(tx, &caller.tenant_id)
        .await
        .map_err(SpaceAccessError::from)?;
    let sponsor = lock_sponsor_person(tx, caller, target).await?;
    let (authorized, _) = check_locked_space(write.handle(), caller, slug).await?;
    let space_id = require_stored_id(&authorized.space.id)?;
    let space = open_space(write, space_id, SpaceEntry::Target(authorized.role)).await?;
    let sponsor = sponsor.ok_or(SpaceMemberError::NotFound)?;
    let sponsor_role = active_sponsor_role(tx, space_id, sponsor.id).await?;
    let member = find_agent_member(tx, space_id, sponsor.id, target).await?;
    check_agent_role_cap(role, sponsor_role)?;
    let now = now_millis().map_err(anyhow::Error::from)?;
    let (agent_id, agent_name) = agent_member_identity(&member)?;
    let agent_name = agent_name.to_owned();
    let departure = (role == SpaceRole::Viewer).then(|| {
        agent_viewer_departure_input(
            write,
            caller,
            (&agent_name, &space.name),
            (agent_id, space_id, now),
        )
    });
    let locked_rows = if let Some(input) = &departure {
        prepare_agent_viewer_departure(
            write,
            caller,
            confirmation,
            (input, &agent_name, &space.name),
            (space_id, sponsor.id, agent_id),
        )
        .await?
    } else {
        None
    };
    apply_agent_role_change(
        write,
        caller,
        member,
        (sponsor, agent_id, &agent_name, space_id, role, now),
        (departure, locked_rows),
    )
    .await
}

fn agent_viewer_departure_input(
    write: &Write<'_>,
    caller: &Caller,
    (agent_name, space_name): (&str, &str),
    (agent_id, space_id, now): (Uuid, Uuid, i64),
) -> AgentDepartureInput {
    AgentDepartureInput {
        agent_id: agent_id.to_string(),
        space_id: Some(space_id.to_string()),
        cause: "agent_role_changed".into(),
        reason: agent_work_reason(
            agent_name,
            Some(space_name),
            write.state().settings().core.texts.reason,
        ),
        actor_id: Some(caller.person_id.clone()),
        now,
        membership: AgentMembershipEffect::Keep,
    }
}

async fn apply_agent_role_change(
    write: &mut Write<'_>,
    caller: &Caller,
    member: member::Model,
    (sponsor, agent_id, agent_name, space_id, role, now): (
        space_person::Model,
        Uuid,
        &str,
        Uuid,
        SpaceRole,
        i64,
    ),
    (departure, locked_rows): (Option<AgentDepartureInput>, Option<crate::DepartureRows>),
) -> Result<SpaceMember, SpaceMemberError> {
    let mut model = member.into_active_model();
    model.role = Set(role.as_str().to_owned());
    model.own_role = model.role.clone();
    model.updated_at = Set(stored_time(now)?);
    MemberRepository::builder()
        .connection(write.transaction())
        .build()
        .update(model)
        .await?;
    let effects = match (departure, locked_rows) {
        (Some(input), Some(rows)) => apply_agent_departure(write, &caller.tenant_id, &input, rows)
            .await
            .map_err(agent_member_error)?,
        (Some(input), None) => crate::end_agent_work(write, &caller.tenant_id, &input)
            .await
            .map_err(agent_member_error)?,
        (None, _) => crate::AgentDeparture::default(),
    };
    write.record(
        WriteOperation::ChangeMember,
        &caller.tenant_id,
        vec![object_refs("agent", agent_id, Some(space_id))],
    );
    write.record_departure(&effects)?;
    Ok(agent_member(sponsor, agent_id, agent_name, role))
}

async fn prepare_agent_viewer_departure(
    write: &mut Write<'_>,
    caller: &Caller,
    confirmation: RemovalConfirmation,
    (input, agent_name, space_name): (&AgentDepartureInput, &str, &str),
    (space_id, sponsor_id, agent_id): (Uuid, Uuid, Uuid),
) -> Result<Option<crate::DepartureRows>, SpaceMemberError> {
    match confirmation {
        RemovalConfirmation::Preview => Err(preview_agent_viewer(
            (write.transaction(), &write.state().settings().catalogs),
            caller,
            input,
            (agent_name.to_owned(), space_name.to_owned()),
            (space_id, sponsor_id, agent_id),
        )
        .await),
        RemovalConfirmation::Confirmed(token) => verify_agent_viewer_confirmation(
            write,
            caller,
            input,
            (agent_name, space_name),
            (space_id, sponsor_id, agent_id, &token),
        )
        .await
        .map(Some),
        RemovalConfirmation::Approved => Ok(None),
    }
}

async fn preview_agent_viewer(
    (tx, catalogs): (&DatabaseTransaction, &lorebay_messages::Catalogs),
    caller: &Caller,
    input: &AgentDepartureInput,
    (agent_name, space_name): (String, String),
    (space_id, sponsor_id, agent_id): (Uuid, Uuid, Uuid),
) -> SpaceMemberError {
    let effects = match preview_agent_departure(tx, &caller.tenant_id, input, catalogs).await {
        Ok(effects) => effects,
        Err(error) => return agent_member_error(error),
    };
    let mut preview = agent_viewer_preview(input, agent_name, space_name, effects);
    let target = ConfirmationTarget::AgentMember {
        space: space_id,
        sponsor: sponsor_id,
        agent: agent_id,
    };
    match build_member_confirmation(ConfirmationOperation::MakeAgentViewer, target, &mut preview) {
        Ok(_) => MemberPreviewKind::Viewer.confirm_error(preview),
        Err(error) => error,
    }
}

async fn verify_agent_viewer_confirmation(
    write: &mut Write<'_>,
    caller: &Caller,
    input: &AgentDepartureInput,
    (agent_name, space_name): (&str, &str),
    (space_id, sponsor_id, agent_id, token): (Uuid, Uuid, Uuid, &str),
) -> Result<crate::DepartureRows, SpaceMemberError> {
    let rows = lock_agent_departure(write, &caller.tenant_id, input)
        .await
        .map_err(agent_member_error)?;
    let now = write.pick_now().await?;
    let effects = rows
        .effective_counts(write.transaction(), now, &write.state().settings().catalogs)
        .await
        .map_err(agent_member_error)?;
    let preview =
        agent_viewer_preview(input, agent_name.to_owned(), space_name.to_owned(), effects);
    let target = ConfirmationTarget::AgentMember {
        space: space_id,
        sponsor: sponsor_id,
        agent: agent_id,
    };
    verify_member_preview(
        MemberPreviewKind::Viewer,
        ConfirmationOperation::MakeAgentViewer,
        target,
        preview,
        Some(token),
    )?;
    Ok(rows)
}

fn agent_viewer_preview(
    input: &AgentDepartureInput,
    agent_name: String,
    space_name: String,
    effects: crate::AgentDeparture,
) -> MemberRemovalPreview {
    MemberRemovalPreview {
        person_name: agent_name.clone(),
        space_name,
        goals: Vec::new(),
        agents: vec![AgentRemovalPreview {
            agent_id: input.agent_id.clone(),
            agent_name,
            tasks_canceled: effects.working_tasks,
            planned_tasks_returned: effects.planned_assignments,
            requests_withdrawn: effects.requests,
            goals_released: effects.released_goals,
            canceled_tasks: Vec::new(),
            returned_tasks: Vec::new(),
            released_goals: Vec::new(),
            withdrawn_requests: Vec::new(),
            outside_withdrawn_requests: Vec::new(),
        }],
        requests: Vec::new(),
        requests_withdrawn: 0,
        confirmation: String::new(),
    }
}

pub(crate) fn check_agent_role_cap(
    role: SpaceRole,
    sponsor_role: SpaceRole,
) -> Result<(), SpaceMemberError> {
    if role.rank() > SpaceRole::Contributor.rank() || role.rank() > sponsor_role.rank() {
        return Err(SpaceMemberError::InvalidInput {
            field: "role",
            code: "invalid",
            detail: message!(messages, "core-validation-failed-member-agent-role"),
        });
    }
    Ok(())
}

fn agent_member_error(error: AgentMembershipError) -> SpaceMemberError {
    match error {
        AgentMembershipError::Space(error) => error.into(),
        AgentMembershipError::Caller(error) => error.into(),
        error => SpaceMemberError::Internal(error.into()),
    }
}

fn goal_offer_error(error: GoalError) -> SpaceMemberError {
    match error {
        GoalError::Access(error) => error.into(),
        GoalError::Caller(error) => error.into(),
        GoalError::Database(error) => error.into(),
        GoalError::Internal(error) => error.into(),
        GoalError::OfferNotAllowed(detail) => SpaceMemberError::GoalOfferNotAllowed(detail),
        GoalError::StateInvalid(detail) => SpaceMemberError::GoalStateInvalid(detail),
        error => SpaceMemberError::Internal(error.into()),
    }
}

fn agent_member(
    sponsor: space_person::Model,
    agent_id: Uuid,
    agent_name: &str,
    role: SpaceRole,
) -> SpaceMember {
    SpaceMember {
        person_id: sponsor.id.to_string(),
        username: sponsor.username,
        name: sponsor.name,
        role,
        space_role_cap: None,
        through_reach: false,
        agent_name: Some(agent_name.to_owned()),
        agent_id: Some(agent_id.to_string()),
    }
}

pub async fn remove_space_member(
    state: &LibraryState,
    caller: &Caller,
    slug: &str,
    username: &str,
    confirmation: RemovalConfirmation,
) -> Result<(), SpaceMemberError> {
    let recipients = LeaveRecipients::default();
    state
        .run_retrying_write(async |write| {
            remove_space_member_in(
                write,
                caller,
                slug,
                (username, None),
                (confirmation, &recipients),
            )
            .await
        })
        .await
}

pub async fn remove_space_member_in(
    write: &mut Write<'_>,
    caller: &Caller,
    slug: &str,
    person: (&str, Option<Uuid>),
    (confirmation, recipients): (RemovalConfirmation, &LeaveRecipients),
) -> Result<(), SpaceMemberError> {
    caller.person()?;
    write
        .begin_operation(
            caller,
            WriteOperation::RemoveMember,
            CallTarget::Space(slug),
        )
        .await??;
    remove_member(write, caller, slug, person, (confirmation, recipients)).await
}

/// The removal in the current write, shared as `change_member_role` is.
pub(crate) async fn remove_member(
    write: &mut Write<'_>,
    caller: &Caller,
    slug: &str,
    person: (&str, Option<Uuid>),
    (confirmation, recipients): (RemovalConfirmation, &LeaveRecipients),
) -> Result<(), SpaceMemberError> {
    let (target, account, space_name) = mutation_target(write, caller, slug, person, None).await?;
    let resolved =
        resolve_leave_recipients(write.transaction(), caller, &target, recipients).await?;
    let removing_lead = (target.account_id.to_string() != caller.person_id)
        .then(|| require_stored_id(&caller.person_id))
        .transpose()?;
    let remover = match removing_lead {
        Some(lead) => Remover::Lead {
            lead,
            goals: resolved.goals,
            requests: resolved.requests,
        },
        None => Remover::Themself {
            operation: WriteOperation::RemoveMember,
            goals: resolved.goals,
            requests: resolved.requests,
        },
    };
    let token = match confirmation {
        RemovalConfirmation::Approved => None,
        RemovalConfirmation::Preview => Some(None),
        RemovalConfirmation::Confirmed(token) => {
            lock_person_member_work(
                write,
                (target.tenant_id, target.space_id, target.account_id),
                MemberWorkLock::All,
                &[],
            )
            .await?;
            Some(Some(token))
        }
    };
    if let Some(token) = token {
        let empty = BTreeMap::new();
        let plan = remover_plan(&remover, &empty);
        let preview = removal_preview_with_targets(
            write,
            caller,
            &target,
            (account.name, space_name),
            RemovalPreviewPlan {
                membership: AgentMembershipEffect::Remove,
                passing: plan.passing,
                goal_default: removing_lead,
                goal_targets: plan.goal_targets,
                approval: None,
            },
        )
        .await?;
        verify_person_member_preview(
            MemberPreviewKind::Removal,
            ConfirmationOperation::RemoveMember,
            &target,
            preview,
            token.as_deref(),
        )?;
    }
    apply_member_removal(write, &caller.tenant_id, target, remover).await
}

/// Which rows a person-family member change must lock before reading preview facts or mutating.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum MemberWorkLock {
    All,
    GoalAndRequestOnly,
    LowerToViewer,
}

/// Locks a person's personal context, owned goals, sponsored agents and open work in canonical order.
pub(crate) async fn lock_person_member_work(
    write: &Write<'_>,
    (tenant, space, person): (Uuid, Uuid, Uuid),
    scope: MemberWorkLock,
    approved: &[Uuid],
) -> anyhow::Result<()> {
    let transaction = write.transaction();
    let removes = scope == MemberWorkLock::All;
    if removes {
        let context = PersonalContextRepository::builder()
            .connection(transaction)
            .build();
        context.lock_doc_by_person(tenant, space, person).await?;
        context
            .lock_proposals_for_person(tenant, space, person)
            .await?;
    }
    let spaces = [space];
    let (agents, ended): (Vec<Uuid>, Vec<Uuid>) = if scope != MemberWorkLock::GoalAndRequestOnly {
        let members = MemberRepository::builder()
            .connection(transaction)
            .build()
            .current_agents_in_spaces(&spaces, None, Some(person))
            .await?;
        let agents = members.iter().filter_map(|row| row.agent_id).collect();
        let ended = members.iter().filter(|_| removes).map(|row| row.id);
        (agents, ended.collect())
    } else {
        (Vec::new(), Vec::new())
    };
    // The person's own goals pass on too, so they lock in the same pass as the work's goals.
    let owned = GoalRepository::builder()
        .connection(transaction)
        .build()
        .owned_ids_in_spaces(&spaces, &[person])
        .await?;
    let target = (person, approved, owned.as_slice());
    lock_sponsor_work(write, (&spaces, &agents), &ended, target, |_, _| true).await?;
    Ok(())
}

async fn verify_person_viewer_confirmation(
    write: &Write<'_>,
    caller: &Caller,
    target: &member::Model,
    (person_name, space_name): (&str, &str),
    confirmation: RemovalConfirmation,
) -> Result<(), SpaceMemberError> {
    let token = match confirmation {
        RemovalConfirmation::Approved => return Ok(()),
        RemovalConfirmation::Preview => None,
        RemovalConfirmation::Confirmed(token) => {
            lock_person_member_work(
                write,
                (target.tenant_id, target.space_id, target.account_id),
                MemberWorkLock::LowerToViewer,
                &[],
            )
            .await?;
            Some(token)
        }
    };
    let preview = removal_preview(
        write,
        caller,
        target,
        (person_name.to_owned(), space_name.to_owned()),
        (AgentMembershipEffect::Keep, None, None),
    )
    .await?;
    verify_person_member_preview(
        MemberPreviewKind::Viewer,
        ConfirmationOperation::MakePersonViewer,
        target,
        preview,
        token.as_deref(),
    )
}

pub(super) fn verify_person_member_preview(
    kind: MemberPreviewKind,
    operation: ConfirmationOperation,
    target: &member::Model,
    preview: MemberRemovalPreview,
    token: Option<&str>,
) -> Result<(), SpaceMemberError> {
    verify_member_preview(
        kind,
        operation,
        ConfirmationTarget::SpaceMember {
            space: target.space_id,
            person: target.account_id,
        },
        preview,
        token,
    )
}

fn build_member_confirmation(
    operation: ConfirmationOperation,
    target: ConfirmationTarget,
    preview: &mut MemberRemovalPreview,
) -> Result<Confirmation, SpaceMemberError> {
    let facts = MemberFacts::capture(preview).map_err(|error| anyhow::anyhow!("{error}"))?;
    let expected = Confirmation {
        operation,
        target,
        facts: ConfirmationFacts::Member(facts),
    };
    preview.confirmation = expected.encode()?;
    Ok(expected)
}

pub(super) fn verify_member_preview(
    kind: MemberPreviewKind,
    operation: ConfirmationOperation,
    target: ConfirmationTarget,
    mut preview: MemberRemovalPreview,
    token: Option<&str>,
) -> Result<(), SpaceMemberError> {
    let expected = build_member_confirmation(operation, target, &mut preview)?;
    match token {
        None => Err(kind.confirm_error(preview)),
        Some(submitted) if Confirmation::verify(submitted, &expected) => Ok(()),
        Some(_) => Err(SpaceMemberError::PreviewChanged {
            kind,
            preview: Box::new(preview),
        }),
    }
}

/// A Host removes a person from one space as the server, in its own write, with its reason.
/// Changes nothing if the person isn't in the space; `LastOwner` if no one can take the space.
pub async fn remove_space_member_for_host(
    write: &mut Write<'_>,
    tenant: &str,
    space: Uuid,
    person: Uuid,
    reason: HostReason,
) -> Result<(), SpaceMemberError> {
    write.begin_task_time(WriteOperation::RemoveMember)?;
    let reason = clean_host_reason(write, reason)?;
    let Some(target) = lock_host_removal_target(write, tenant, space, person).await? else {
        write.finish_without_record();
        return Ok(());
    };
    write.archived_removal = Some(space);
    let removed = remove_for_host(write, tenant, target, reason).await;
    write.archived_removal = None;
    removed
}

async fn remove_for_host(
    write: &mut Write<'_>,
    tenant: &str,
    target: member::Model,
    reason: HostReason,
) -> Result<(), SpaceMemberError> {
    open_spaces(write, &[target.space_id], SpaceEntry::Other).await?;
    promote_host_removal_successors(write, tenant, &target).await?;
    apply_member_removal(write, tenant, target, Remover::Host(reason)).await
}

fn clean_host_reason(
    write: &Write<'_>,
    reason: HostReason,
) -> Result<HostReason, SpaceMemberError> {
    if !valid_host_reason_code(reason.code) {
        return Err(SpaceMemberError::InvalidInput {
            field: "code",
            code: "invalid",
            detail: message!(messages, "core-validation-failed-host-reason-code"),
        });
    }
    crate::host_reason_values(write.handle().catalogs(), reason.code, &reason.words)
        .ok_or_else(|| anyhow::anyhow!("Unregistered Host reason: {}", reason.code))?;
    Ok(reason)
}

async fn lock_host_removal_target(
    write: &Write<'_>,
    tenant: &str,
    space: Uuid,
    person: Uuid,
) -> Result<Option<member::Model>, SpaceMemberError> {
    let transaction = write.transaction();
    lock_tenant_for_person_change(transaction, tenant)
        .await
        .map_err(SpaceAccessError::from)?;
    // With no caller, opening a space trusts the tenant on its own row.
    SpaceRepository::builder()
        .connection(transaction)
        .build()
        .live_by_id(&space.to_string())
        .await?
        .filter(|row| Some(row.tenant_id) == stored_id(tenant))
        .ok_or(SpaceAccessError::NotFound)?;
    PersonRepository::builder()
        .connection(transaction)
        .build()
        .lock_by_id(tenant, &person.to_string())
        .await?;
    let members = MemberRepository::builder().connection(transaction).build();
    members.lock_spaces(&[space]).await?;
    Ok(members
        .by_space_and_account(&space.to_string(), &person.to_string())
        .await?)
}

async fn promote_host_removal_successors(
    write: &mut Write<'_>,
    tenant: &str,
    target: &member::Model,
) -> Result<(), SpaceMemberError> {
    let roster = MemberRepository::builder()
        .connection(write.transaction())
        .build()
        .active_in_spaces(tenant, &[target.space_id])
        .await?;
    let (promotions, people) =
        planned_owner_promotions(write.transaction(), tenant, from_ref(target), &roster, &[])
            .await?;
    let another_owner = roster
        .iter()
        .any(|row| row.account_id != target.account_id && row.role == "owner");
    // A person's space-role cap can keep a planned successor below Owner.
    let mut successor_owns = false;
    for person in people
        .iter()
        .filter(|person| promotions.iter().any(|(_, id)| *id == person.id))
    {
        successor_owns |=
            PersonMemberRoles::of(person, SpaceRole::Owner)?.authorized() == SpaceRole::Owner;
    }
    if target.role == "owner" && !another_owner && !successor_owns {
        return Err(SpaceMemberError::LastOwner);
    }
    // Owners are in place before the departing person's goals and requests pass on.
    assign_owners(write, tenant, &promotions, &roster, &people).await?;
    Ok(())
}

pub(super) enum Remover {
    Host(HostReason),
    Lead {
        lead: Uuid,
        goals: BTreeMap<Uuid, Uuid>,
        requests: Option<Uuid>,
    },
    Themself {
        operation: WriteOperation,
        goals: BTreeMap<Uuid, Uuid>,
        requests: Option<Uuid>,
    },
}

struct RemoverPlan<'a> {
    actor: MemberRemovalActor,
    sponsor_cause: &'static str,
    member_cause: &'static str,
    removing_lead: Option<Uuid>,
    passing: PassingPlan<'a>,
    goal_targets: &'a BTreeMap<Uuid, Uuid>,
    operation: WriteOperation,
}

fn remover_plan<'a>(remover: &'a Remover, empty: &'a BTreeMap<Uuid, Uuid>) -> RemoverPlan<'a> {
    match remover {
        Remover::Host(_) => RemoverPlan {
            actor: MemberRemovalActor::Server,
            sponsor_cause: "sponsor_removed",
            member_cause: "member_removed",
            removing_lead: None,
            passing: PassingPlan::Automatic {
                cause: "member_removed",
                preferred: None,
            },
            goal_targets: empty,
            operation: WriteOperation::RemoveMember,
        },
        Remover::Lead {
            lead,
            goals: _,
            requests,
        } => RemoverPlan {
            actor: MemberRemovalActor::Lead,
            sponsor_cause: "sponsor_removed",
            member_cause: "member_removed",
            removing_lead: Some(*lead),
            passing: match requests {
                Some(recipient) => PassingPlan::NamedRemoval {
                    lead: *lead,
                    recipient: *recipient,
                },
                None => PassingPlan::Automatic {
                    cause: "member_removed",
                    preferred: Some(*lead),
                },
            },
            goal_targets: empty,
            operation: WriteOperation::RemoveMember,
        },
        Remover::Themself {
            operation,
            goals,
            requests,
        } => RemoverPlan {
            actor: MemberRemovalActor::SelfDeparture,
            sponsor_cause: "sponsor_left",
            member_cause: "member_left",
            removing_lead: None,
            passing: PassingPlan::Automatic {
                cause: "member_left",
                preferred: *requests,
            },
            goal_targets: goals,
            operation: *operation,
        },
    }
}

pub(super) async fn apply_member_removal(
    write: &mut Write<'_>,
    tenant: &str,
    target: member::Model,
    remover: Remover,
) -> Result<(), SpaceMemberError> {
    let affected_space = target.space_id;
    let changed_person = target.account_id;
    let refs = object_refs("person", target.account_id, Some(target.space_id));
    let empty_goals = BTreeMap::new();
    let plan = remover_plan(&remover, &empty_goals);
    let passing = plan.passing;
    let operation = plan.operation;
    let offers = match &remover {
        Remover::Lead { lead, goals, .. } => Some((*lead, goals.clone())),
        Remover::Host(_) | Remover::Themself { .. } => None,
    };
    retire_removed_member(write, &target, plan.actor).await?;
    pass_ineligible_goals_with_targets(
        write,
        tenant,
        &[affected_space],
        (changed_person, None),
        (plan.member_cause, plan.removing_lead, plan.goal_targets),
    )
    .await?;
    let effects = end_locked_space_sponsored_agent_work(
        write,
        tenant,
        &changed_person.to_string(),
        (affected_space, crate::AgentMembershipEffect::Remove),
        plan.sponsor_cause,
    )
    .await?;
    pass_member_requests(write, tenant, &[affected_space], changed_person, passing).await?;
    if let Some((lead, goals)) = offers {
        offer_lead_removed_goals(write, affected_space, lead, &goals).await?;
    }
    record_removal(
        write,
        tenant,
        refs,
        (operation, effects.removal_metadata(), remover),
    );
    write.record_departure(&effects)?;
    Ok(())
}

async fn offer_lead_removed_goals(
    write: &mut Write<'_>,
    space_id: Uuid,
    lead: Uuid,
    goals: &BTreeMap<Uuid, Uuid>,
) -> Result<(), SpaceMemberError> {
    let offers: Vec<(Uuid, Uuid)> = goals
        .iter()
        .filter(|&(_, &recipient)| recipient != lead)
        .map(|(&goal_id, &recipient)| (goal_id, recipient))
        .collect();
    if offers.is_empty() {
        return Ok(());
    }
    let caller = write
        .caller()
        .cloned()
        .ok_or_else(|| anyhow::anyhow!("Missing removing lead caller"))?;
    offer_goals_in(write, &caller, space_id, &offers)
        .await
        .map_err(goal_offer_error)
}

fn record_removal(
    write: &mut Write<'_>,
    tenant: &str,
    refs: Refs,
    (operation, mut metadata, remover): (WriteOperation, BTreeMap<String, Value>, Remover),
) {
    if operation == WriteOperation::LeaveSpace {
        metadata.insert("before_state".into(), json!("active"));
    }
    let mut names = BTreeMap::new();
    if let Remover::Host(reason) = remover {
        metadata.insert("cause".into(), json!(reason.code));
        // Event fields hold no text, so the words are a moment fact.
        let scopes = refs.space_id.map(|id| Scope {
            kind: ScopeKind::Space,
            id,
        });
        let words = FactName {
            name: reason.words.english(),
            scopes: scopes.into_iter().collect(),
        };
        names.insert(HOST_WORDS_FACT, words);
    }
    write.record_metadata_with_names(operation, tenant, (vec![refs], metadata), names);
}

async fn retire_removed_member(
    write: &mut Write<'_>,
    target: &member::Model,
    actor: MemberRemovalActor,
) -> Result<(), SpaceMemberError> {
    let keys = (target.tenant_id, target.space_id, target.account_id);
    let context_repo = PersonalContextRepository::builder()
        .connection(write.transaction())
        .build();
    context_repo
        .lock_doc_by_person(keys.0, keys.1, keys.2)
        .await?;
    context_repo
        .lock_proposals_for_person(keys.0, keys.1, keys.2)
        .await?;
    let retired_revision = target.context_revision;
    let registry = match retired_revision {
        Some(rev) if has_revision_private_rows(write.transaction(), keys, rev).await? => {
            Some((rev, write.personal_context_erasure()?.registry().clone()))
        }
        _ => None,
    };
    let member_repo = MemberRepository::builder()
        .connection(write.transaction())
        .build();
    member_repo
        .remove_person(target.id, now_millis().map_err(anyhow::Error::from)?, actor)
        .await?;
    member_repo
        .rotate_context_revision(keys.0, target.id, Uuid::now_v7())
        .await?;
    if let Some((rev, registry)) = registry {
        delete_revision_private_rows(write.transaction(), keys, rev).await?;
        let record = erase_personal_context(
            write.transaction(),
            &registry,
            &[PersonalContextScope::Revision {
                id: rev,
                tenant_id: keys.0,
                space_id: keys.1,
                person_id: keys.2,
            }],
            PurgeClass::Hour,
        )
        .await
        .map_err(anyhow::Error::from)?;
        write.record_erasure(record);
    }
    Ok(())
}

pub(super) const READ_ROLES: &[SpaceRole] = &[
    SpaceRole::Owner,
    SpaceRole::Admin,
    SpaceRole::Contributor,
    SpaceRole::Viewer,
];
const MANAGE_ROLES: &[SpaceRole] = &[SpaceRole::Owner, SpaceRole::Admin];

pub(super) async fn save_person_member(
    write: &Write<'_>,
    existing: Option<member::Model>,
    (tenant, space, person): (Uuid, Uuid, Uuid),
    roles: PersonMemberRoles,
    ends_lowered: bool,
) -> Result<(), DbErr> {
    let now = write.clock_time().fixed_offset();
    let repository = MemberRepository::builder()
        .connection(write.transaction())
        .build();
    if let Some(existing) = existing {
        let mut model = existing.into_active_model();
        model.state = Set("active".to_owned());
        roles.set_on(&mut model);
        if ends_lowered {
            model.lowered_role = Set(None);
            model.lowered_at = Set(None);
        }
        model.created_at = Set(now);
        model.updated_at = Set(now);
        model.removed_at = Set(None);
        model.removed_cause = Set(None);
        model.owner_transferred_at = Set(None);
        model.context_revision = Set(Some(Uuid::now_v7()));
        repository.update(model).await?;
    } else {
        let mut model = member::ActiveModel {
            agent_id: Set(None),
            agent_name: Set(None),
            agent_name_folded: Set(None),
            state: Set("active".to_owned()),
            id: Set(Uuid::now_v7()),
            tenant_id: Set(tenant),
            space_id: Set(space),
            account_id: Set(person),
            context_revision: Set(Some(Uuid::now_v7())),
            created_at: Set(now),
            updated_at: Set(now),
            ..Default::default()
        };
        roles.set_on(&mut model);
        repository.insert(model).await?;
    }
    Ok(())
}

async fn list_space_members_page(
    transaction: &DatabaseTransaction,
    caller: &Caller,
    space: &space::Model,
    options: &PageOptions,
    filters: &SpaceMemberFilters,
) -> Result<SpaceMembersPage, SpaceMemberError> {
    let space_id = &space.id.to_string();
    let scope = serde_json::to_string(&(
        space_id,
        filters.role,
        filters.kind,
        filters.q.as_ref().map(TaskKeyword::as_str),
        filters.former,
    ))
    .map_err(anyhow::Error::from)?;
    let binding = cursor_binding(format!("members:{}", sha256_hex(&scope)), 4, caller);
    let after = roster_after(&binding, options)?;
    let repository = MemberRepository::builder().connection(transaction).build();
    let mut records = repository
        .list_grouped_people(GroupedRosterQuery {
            tenant: &caller.tenant_id,
            space_id,
            filters,
            after: after.as_ref(),
            limit: options.page_size + 1,
        })
        .await?;
    let has_more = records.len() as u64 > options.page_size;
    records.truncate(options.page_size as usize);
    let next_cursor = records.last().filter(|_| has_more).map(|record| {
        encode_keyset(
            &binding,
            SortKey::Text(record.name_folded.clone()),
            record.id,
        )
    });
    let people: Vec<_> = records.iter().map(|record| record.id).collect();
    let agents = if people.is_empty() || filters.kind == Some(SpaceMemberKind::Person) {
        Vec::new()
    } else {
        repository
            .agents_for_people(space_id, &people, filters.former)
            .await?
    };
    let items = records
        .into_iter()
        .map(|record| member_group(record, &agents, filters))
        .collect::<Result<Vec<_>, _>>()?;
    let counts = repository
        .space_member_counts(&caller.tenant_id, &[space.id])
        .await?
        .remove(&space.id)
        .unwrap_or_default();
    Ok(SpaceMembersPage {
        items,
        counts,
        visibility: stored_visibility(space.visibility.as_deref())?,
        next_cursor,
    })
}

fn member_group(
    record: GroupedPersonRecord,
    agents: &[member::Model],
    filters: &SpaceMemberFilters,
) -> Result<SpaceMemberGroup, DbErr> {
    let role = parse_role(&record.own_role)?;
    let cap = record
        .space_role_cap
        .as_deref()
        .map(parse_role)
        .transpose()?;
    let sponsor_role = role.capped(cap);
    let words = filters.q.as_ref().map(|q| folded_words(q.as_str()));
    let matches = |folded: &str| {
        words.as_ref().is_none_or(|words| {
            !words.is_empty() && words.iter().all(|word| folded.contains(word.as_str()))
        })
    };
    let person_matches = filters.kind.is_none() && matches(&record.name_folded);
    let mut nested = agents
        .iter()
        .filter(|agent| agent.account_id == record.id)
        .filter(|_| filters.kind != Some(SpaceMemberKind::Person))
        .filter(|agent| {
            person_matches || matches(agent.agent_name_folded.as_deref().unwrap_or_default())
        })
        .map(|agent| member_agent(agent, sponsor_role))
        .collect::<Result<Vec<_>, _>>()?;
    nested.retain(|agent| filters.role.is_none_or(|role| agent.role == role));
    let joined_at = record.created_at.timestamp_millis();
    Ok(SpaceMemberGroup {
        kind: "person",
        person: SpaceMemberPerson {
            id: record.id.to_string(),
            username: record.username,
            name: record.name,
        },
        role,
        space_role_cap: SpaceRoleCap::from_stored(
            record.space_role_cap.as_deref(),
            record.space_role_cap_set_by.as_deref(),
        ),
        through_reach: record.through_reach,
        joined_at,
        former: (record.state == "removed")
            .then(|| {
                record.removed_at.map(|at| SpaceMemberFormer {
                    joined_at,
                    left_at: at.timestamp_millis(),
                })
            })
            .flatten(),
        agents: nested,
    })
}

fn member_agent(
    record: &member::Model,
    sponsor_role: SpaceRole,
) -> Result<SpaceMemberAgent, DbErr> {
    let admitted_at = record.admitted_at.filter(|_| record.state != "pending");
    let joined_at = admitted_at.map(|at| at.timestamp_millis());
    let former = if record.state == "removed" {
        joined_at
            .zip(record.removed_at)
            .map(|(joined_at, at)| SpaceMemberFormer {
                joined_at,
                left_at: at.timestamp_millis(),
            })
    } else {
        None
    };
    Ok(SpaceMemberAgent {
        kind: "agent",
        agent: SpaceMemberAgentIdentity {
            id: record
                .agent_id
                .ok_or_else(|| DbErr::Type("Missing agent ID".into()))?
                .to_string(),
            name: record.agent_name.clone().unwrap_or_default(),
            vendor: None,
        },
        role: parse_role(&record.role)?.capped(Some(sponsor_role.for_agent())),
        state: match record.state.as_str() {
            "active" => Some(SpaceMemberAgentState::Active),
            "pending" => Some(SpaceMemberAgentState::Pending),
            _ => None,
        },
        joined_at,
        former,
    })
}

fn existing_member(
    account: space_person::Model,
    existing: &member::Model,
) -> Result<MemberAddition, SpaceMemberError> {
    let member = person_member(
        account,
        parse_role(&existing.own_role)?,
        existing.through_reach,
    );
    Ok(member_addition(member, false))
}

fn member_addition(member: SpaceMember, added: bool) -> MemberAddition {
    MemberAddition::builder()
        .member(member)
        .added(added)
        .build()
}

pub(super) fn person_member(
    account: space_person::Model,
    role: SpaceRole,
    through_reach: bool,
) -> SpaceMember {
    let cap = SpaceRoleCap::of(&account);
    SpaceMember::builder()
        .person_id(account.id.to_string())
        .username(account.username)
        .name(account.name)
        .role(role)
        .space_role_cap(cap)
        .through_reach(through_reach)
        .agent_name(None)
        .agent_id(None)
        .build()
}

fn roster_after(
    binding: &CursorBinding,
    options: &PageOptions,
) -> Result<Option<GroupedRosterAfter>, SpaceMemberError> {
    decode_keyset(
        binding,
        options.cursor.as_deref(),
        SpaceMemberError::InvalidCursor,
    )?
    .map(|position| match position.sort_key {
        SortKey::Text(name) => Ok(GroupedRosterAfter {
            name,
            id: position.id,
        }),
        _ => Err(SpaceMemberError::InvalidCursor),
    })
    .transpose()
}

async fn mutation_target(
    write: &Write<'_>,
    caller: &Caller,
    slug: &str,
    person: (&str, Option<Uuid>),
    role: Option<SpaceRole>,
) -> Result<(member::Model, space_person::Model, String), SpaceMemberError> {
    let transaction = write.transaction();
    lock_tenant_for_write(transaction, &caller.tenant_id)
        .await
        .map_err(SpaceAccessError::from)?;
    let target_person = lock_member_person(transaction, caller, person).await?;
    let (authorized, space_name) = check_locked_space(write.handle(), caller, slug).await?;
    let account = target_person.ok_or(SpaceMemberError::NotFound)?;
    let target = MemberRepository::builder()
        .connection(transaction)
        .build()
        .by_space_and_account(&authorized.space.id, &account.id.to_string())
        .await?
        .ok_or(SpaceMemberError::NotFound)?;
    if !may_change_role(authorized.role, Some(parse_role(&target.own_role)?), role) {
        return Err(SpaceAccessError::PermissionRequired.into());
    }
    let space = open_space(write, target.space_id, SpaceEntry::Target(authorized.role)).await?;
    if write.current_operation() == Some(WriteOperation::RemoveMember)
        && target.account_id.to_string() == caller.person_id()
        && let Some(hold) = space_hold_at(transaction, &space).await?
    {
        return Err(hold.refusal(&write.state().settings().catalogs).into());
    }
    keep_an_owner(transaction, &caller.tenant_id, &target, role).await?;
    Ok((target, account, space_name))
}

/// Only an Owner changes an Owner or makes one.
pub(crate) fn may_change_role(
    caller: SpaceRole,
    held: Option<SpaceRole>,
    wanted: Option<SpaceRole>,
) -> bool {
    caller == SpaceRole::Owner
        || (held != Some(SpaceRole::Owner) && wanted != Some(SpaceRole::Owner))
}

/// Refuses to leave the space without an Owner; `role` is none for a removal.
pub(crate) async fn keep_an_owner(
    transaction: &DatabaseTransaction,
    tenant: &str,
    target: &member::Model,
    role: Option<SpaceRole>,
) -> Result<(), SpaceMemberError> {
    if target.role != "owner" || role == Some(SpaceRole::Owner) {
        return Ok(());
    }
    let owners = MemberRepository::builder()
        .connection(transaction)
        .build()
        .active_in_space(tenant, &target.space_id.to_string())
        .await?
        .into_iter()
        .filter(|member| member.role == "owner")
        .count();
    if owners <= 1 {
        return Err(SpaceMemberError::LastOwner);
    }
    Ok(())
}

pub(super) struct AuthorizedSpace {
    pub(super) space: SpaceReference,
    pub(super) role: SpaceRole,
}

async fn check_space(
    handle: OperationHandle<'_>,
    caller: &Caller,
    slug: &str,
    allowed: &[SpaceRole],
) -> Result<AuthorizedSpace, SpaceAccessError> {
    let space = resolve_space(handle.transaction(), caller, slug).await?;
    check_role(handle, caller, space, allowed).await
}

async fn check_locked_space(
    handle: OperationHandle<'_>,
    caller: &Caller,
    slug: &str,
) -> Result<(AuthorizedSpace, String), SpaceAccessError> {
    let transaction = handle.transaction();
    let (space, _) = tenant_space(transaction, caller, slug).await?;
    let name = space.name;
    let space = SpaceReference {
        id: space.id.to_string(),
    };
    MemberRepository::builder()
        .connection(transaction)
        .build()
        .lock_space(&space.id)
        .await?;
    Ok((check_role(handle, caller, space, MANAGE_ROLES).await?, name))
}

pub(super) async fn check_role(
    handle: OperationHandle<'_>,
    caller: &Caller,
    space: SpaceReference,
    allowed: &[SpaceRole],
) -> Result<AuthorizedSpace, SpaceAccessError> {
    let role = role_in_space(handle, caller, &space.id)
        .await?
        .ok_or(SpaceAccessError::NotFound)?;
    if !allowed.contains(&role) {
        return Err(SpaceAccessError::PermissionRequired);
    }
    Ok(AuthorizedSpace { space, role })
}

/// Resolves an active person in the caller's tenant by username or ID before a keyed write.
pub async fn resolve_tenant_person_id(
    state: &LibraryState,
    caller: &Caller,
    person: &str,
) -> Result<Uuid, SpaceMemberError> {
    state
        .run_read(caller, "get_space", CallTarget::None, async |handle| {
            let repo = PersonRepository::builder()
                .connection(handle.transaction())
                .build();
            let found = match Reference::parse(person) {
                Reference::Id(id) => repo
                    .by_id(&caller.tenant_id, &id.to_string())
                    .await?
                    .filter(|row| row.removed_at.is_none()),
                Reference::Name(name) if is_id_shaped(name) => None,
                Reference::Name(name) => repo.active_by_username(&caller.tenant_id, name).await?,
            };
            found.map(|row| row.id).ok_or(SpaceMemberError::NotFound)
        })
        .await
}

/// Reads the current membership for a committed write's answer.
pub async fn read_space_member(
    state: &LibraryState,
    caller: &Caller,
    space: &str,
    person: &str,
) -> Result<SpaceMember, SpaceMemberError> {
    state
        .run_read(
            caller,
            "get_space",
            CallTarget::Space(space),
            async |handle| {
                let authorized = check_space(handle, caller, space, READ_ROLES).await?;
                let people = PersonRepository::builder()
                    .connection(handle.transaction())
                    .build();
                let person = people
                    .by_id(&caller.tenant_id, person)
                    .await?
                    .ok_or(SpaceMemberError::NotFound)?;
                let member = MemberRepository::builder()
                    .connection(handle.transaction())
                    .build()
                    .by_space_and_account(&authorized.space.id, &person.id.to_string())
                    .await?
                    .ok_or(SpaceMemberError::NotFound)?;
                Ok(person_member(
                    person,
                    parse_role(&member.own_role)?,
                    member.through_reach,
                ))
            },
        )
        .await
}

/// Resolves the sponsor and agent IDs after checking that the role change can target the space.
pub async fn resolve_space_agent_member(
    state: &LibraryState,
    caller: &Caller,
    space: &str,
    agent: &str,
    sponsor: &str,
) -> Result<(Uuid, Uuid), SpaceMemberError> {
    let target = AgentMemberTarget {
        agent,
        sponsor,
        resolved: None,
    };
    let (sponsor, member) = read_agent_member_target(state, caller, space, target).await?;
    Ok((
        sponsor.id,
        member.agent_id.ok_or(SpaceMemberError::NotFound)?,
    ))
}

/// Reads the current active agent membership by its sponsor and agent IDs for replay.
pub async fn read_space_agent_member(
    state: &LibraryState,
    caller: &Caller,
    space: &str,
    sponsor: &str,
    agent: &str,
) -> Result<SpaceMember, SpaceMemberError> {
    let ids = (require_stored_id(sponsor)?, require_stored_id(agent)?);
    let target = AgentMemberTarget {
        agent,
        sponsor,
        resolved: Some(ids),
    };
    let (sponsor, member) = read_agent_member_target(state, caller, space, target).await?;
    let (agent_id, agent_name) = agent_member_identity(&member)?;
    Ok(agent_member(
        sponsor,
        agent_id,
        agent_name,
        parse_role(&member.role)?,
    ))
}

async fn read_agent_member_target(
    state: &LibraryState,
    caller: &Caller,
    space: &str,
    target: AgentMemberTarget<'_>,
) -> Result<(space_person::Model, member::Model), SpaceMemberError> {
    caller.person()?;
    state
        .run_read(
            caller,
            WriteOperation::ChangeMember,
            CallTarget::Space(space),
            async |handle| {
                let tx = handle.transaction();
                let (space, _) = tenant_space(tx, caller, space).await?;
                let reference = SpaceReference {
                    id: space.id.to_string(),
                };
                check_role(handle, caller, reference, MANAGE_ROLES).await?;
                // Archiving removes agents from the space, so check the space before looking them up.
                if space.state == "archived" {
                    return Err(SpaceAccessError::Archived { space: space.name }.into());
                }
                if let Some(hold) = space_hold_at(tx, &space).await? {
                    return Err(hold.refusal(handle.catalogs()).into());
                }
                validate_agent_member_target(target)?;
                let people = PersonRepository::builder().connection(tx).build();
                let sponsor = match target.resolved {
                    Some((id, _)) => people
                        .by_id(&caller.tenant_id, &id.to_string())
                        .await?
                        .filter(|row| row.removed_at.is_none()),
                    None => match Reference::parse(target.sponsor) {
                        Reference::Id(id) => people
                            .by_id(&caller.tenant_id, &id.to_string())
                            .await?
                            .filter(|row| row.removed_at.is_none()),
                        Reference::Name(name) if is_id_shaped(name) => None,
                        Reference::Name(name) => {
                            people.active_by_username(&caller.tenant_id, name).await?
                        }
                    },
                };
                let sponsor = sponsor.ok_or(SpaceMemberError::NotFound)?;
                active_sponsor_role(tx, space.id, sponsor.id).await?;
                let member = find_agent_member(tx, space.id, sponsor.id, target).await?;
                Ok((sponsor, member))
            },
        )
        .await
}

fn validate_agent_member_target(target: AgentMemberTarget<'_>) -> Result<(), SpaceMemberError> {
    for (field, value) in [("sponsor", target.sponsor), ("member", target.agent)] {
        if value.trim().is_empty() || value.contains('\0') {
            return Err(SpaceMemberError::InvalidInput {
                field,
                code: "invalid",
                detail: message!(messages, "core-validation-failed-nonblank-reference"),
            });
        }
    }
    Ok(())
}

async fn lock_sponsor_person(
    tx: &DatabaseTransaction,
    caller: &Caller,
    target: AgentMemberTarget<'_>,
) -> Result<Option<space_person::Model>, DbErr> {
    let people = PersonRepository::builder().connection(tx).build();
    if let Some((id, _)) = target.resolved {
        return people
            .lock_active_by_id(&caller.tenant_id, &id.to_string())
            .await;
    }
    match Reference::parse(target.sponsor) {
        Reference::Id(id) => {
            people
                .lock_active_by_id(&caller.tenant_id, &id.to_string())
                .await
        }
        Reference::Name(name) if is_id_shaped(name) => Ok(None),
        Reference::Name(name) => {
            people
                .lock_active_by_username(&caller.tenant_id, name)
                .await
        }
    }
}

pub(crate) async fn active_sponsor_role(
    tx: &DatabaseTransaction,
    space: Uuid,
    sponsor: Uuid,
) -> Result<SpaceRole, SpaceMemberError> {
    let member = MemberRepository::builder()
        .connection(tx)
        .build()
        .by_space_and_account(&space.to_string(), &sponsor.to_string())
        .await?
        .ok_or(SpaceMemberError::NotFound)?;
    Ok(parse_role(&member.role)?)
}

pub(crate) async fn find_agent_member(
    tx: &DatabaseTransaction,
    space: Uuid,
    sponsor: Uuid,
    target: AgentMemberTarget<'_>,
) -> Result<member::Model, SpaceMemberError> {
    let members = MemberRepository::builder().connection(tx).build();
    let agent_id = match target.resolved {
        Some((_, id)) => Some(id),
        None => match Reference::parse(target.agent) {
            Reference::Id(id) => Some(id),
            Reference::Name(name) if is_id_shaped(name) => {
                return Err(SpaceMemberError::NotFound);
            }
            Reference::Name(_) => None,
        },
    };
    if let Some(id) = agent_id {
        return members
            .by_agent(space, id)
            .await?
            .filter(|row| row.account_id == sponsor && row.state == "active")
            .ok_or(SpaceMemberError::NotFound);
    }
    let name = target.agent.to_lowercase();
    members
        .active_agents_for_sponsor(space, sponsor)
        .await?
        .into_iter()
        .find(|row| {
            row.agent_name
                .as_ref()
                .is_some_and(|agent| agent.to_lowercase() == name)
        })
        .ok_or(SpaceMemberError::NotFound)
}

fn agent_member_identity(member: &member::Model) -> Result<(Uuid, &str), SpaceMemberError> {
    member
        .agent_id
        .zip(member.agent_name.as_deref())
        .ok_or(SpaceMemberError::NotFound)
}

pub(super) async fn lock_member_person(
    transaction: &DatabaseTransaction,
    caller: &Caller,
    (person, resolved): (&str, Option<Uuid>),
) -> Result<Option<space_person::Model>, DbErr> {
    let people = PersonRepository::builder().connection(transaction).build();
    if let Some(id) = resolved {
        return people
            .lock_active_by_id(&caller.tenant_id, &id.to_string())
            .await;
    }
    match Reference::parse(person) {
        Reference::Id(id) => {
            people
                .lock_active_by_id(&caller.tenant_id, &id.to_string())
                .await
        }
        Reference::Name(name) if is_id_shaped(name) => Ok(None),
        Reference::Name(name) => {
            people
                .lock_active_by_username(&caller.tenant_id, name)
                .await
        }
    }
}

pub(super) struct RemovalPreviewPlan<'a> {
    pub(super) membership: AgentMembershipEffect,
    pub(super) passing: PassingPlan<'a>,
    pub(super) goal_default: Option<Uuid>,
    pub(super) goal_targets: &'a BTreeMap<Uuid, Uuid>,
    pub(super) approval: Option<Uuid>,
}

pub(crate) async fn removal_preview(
    write: &Write<'_>,
    caller: &Caller,
    target: &member::Model,
    names: (String, String),
    (membership, removing_lead, approval): (AgentMembershipEffect, Option<Uuid>, Option<Uuid>),
) -> Result<MemberRemovalPreview, SpaceMemberError> {
    let empty_goals = BTreeMap::new();
    removal_preview_with_targets(
        write,
        caller,
        target,
        names,
        RemovalPreviewPlan {
            membership,
            passing: PassingPlan::Automatic {
                cause: "member_removed",
                preferred: removing_lead,
            },
            goal_default: removing_lead,
            goal_targets: &empty_goals,
            approval,
        },
    )
    .await
}

pub(super) async fn removal_preview_with_targets(
    write: &Write<'_>,
    caller: &Caller,
    target: &member::Model,
    names: (String, String),
    plan: RemovalPreviewPlan<'_>,
) -> Result<MemberRemovalPreview, SpaceMemberError> {
    // Goals come before agents' work, so a list takes its locks in the write's order.
    let (tenant, space) = (&caller.tenant_id, target.space_id);
    let goals = preview_passing_goals_with_targets(
        write,
        tenant,
        space,
        (target.account_id, plan.goal_default, plan.goal_targets),
        PlannedRoster::Departs,
    )
    .await?;
    let now = write.pick_now().await?;
    let readable = crate::departure_work_readable(write, tenant, Some(caller), &[space])
        .await
        .map_err(anyhow::Error::from)?;
    let (agents, withdrawn) = crate::preview_sponsored_agent_departures(
        write,
        &caller.tenant_id,
        (
            &target.account_id.to_string(),
            readable.get(&space).copied().unwrap_or_default(),
        ),
        (target.space_id, plan.membership, plan.approval),
        now,
    )
    .await
    .map_err(anyhow::Error::from)?;
    let (requests, requests_withdrawn) = preview_passing_requests(
        (write, now),
        &caller.tenant_id,
        target.space_id,
        (target.account_id, plan.passing),
        (
            &withdrawn,
            match plan.membership {
                AgentMembershipEffect::Keep => PlannedRoster::Lowered {
                    to: SpaceRole::Viewer,
                    new_owners: &[],
                },
                AgentMembershipEffect::Remove => PlannedRoster::Departs,
            },
            &goals,
        ),
    )
    .await?;
    Ok(MemberRemovalPreview {
        person_name: names.0,
        space_name: names.1,
        goals,
        agents,
        requests,
        requests_withdrawn,
        confirmation: String::new(),
    })
}
