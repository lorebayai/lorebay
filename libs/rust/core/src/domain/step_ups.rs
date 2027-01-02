use chrono::TimeDelta;
use lorebay_http::ApiTime;
use sea_orm::sea_query::{Expr, OnConflict, Order, Query, SelectStatement};
use sea_orm::{ColumnTrait, DatabaseTransaction, DbErr, EntityTrait, QueryFilter, Set};
use serde::Serialize;
use typed_builder::TypedBuilder;
use utoipa::ToSchema;
use uuid::Uuid;

use super::id::primary_key;
use super::knowledge_held_edit::HeldEdits;
use super::person_request_input::validate_proposal_hash;
use super::person_request_list::{DecisionBound, proposal_difference_for};
use super::person_requests::{PersonRequest, read_request_in_tenant_with_held_edits};
use super::request_decide::{ReaderWrite, live_database_now, lock_for_reader, open_request_spaces};
use super::request_openings::ends_quietly;
use super::space_access::{READ_ROLES, check_space};
use super::spaces::SpaceIdentity;
use super::stored::{require_stored_id, stored_id};
use super::{PersonRequestError, PersonRequestStatus, RequestDecision};
use crate::entity::{space_goal, space_person_request, space_request_opener, space_step_up};
use crate::operation::object_refs;
use crate::repository::{GoalRepository, PersonRequestRepository};
use crate::{
    ActorChannel, CallTarget, Caller, LibrarySettings, LibraryState, SpaceEntry, TargetKind, Write,
    WriteOperation, open_space,
};

pub const STEP_UP_APPROVE_DECISION: &str = "approve";
const STEP_UP_WINDOW_MINUTES: i64 = 10;

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct StepUpDecision {
    #[serde(flatten)]
    pub decision: RequestDecision,
    /// True if the decision needs a proof the caller's browser does not already have.
    pub fresh_sign_in: bool,
}

#[derive(Clone, Debug, Serialize, ToSchema)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum StepUpOpener {
    Cli,
    Tool { name: String },
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct RequestStepUp {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub edit: Option<StepUpEdit>,
    pub decisions: Vec<StepUpDecision>,
    #[schema(required = true)]
    pub opener: Option<StepUpOpener>,
}

#[derive(Clone, Debug, Serialize, ToSchema)]
pub struct StepUpEdit {
    #[serde(flatten)]
    pub approval: super::goals::GoalApproval,
    pub review: super::goals::EditReview,
}

#[derive(Clone, Debug, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct StepUp {
    pub id: String,
    pub decision: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub request: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub goal: Option<String>,
    pub expires_at: ApiTime,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct CreatedStepUp {
    pub step_up: StepUp,
    pub link_token: String,
}

#[derive(Clone, Copy, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct CreateStepUpInput<'a> {
    pub request_id: Option<Uuid>,
    pub goal_id: Option<Uuid>,
    pub target: StepUpTarget<'a>,
}

impl CreateStepUpInput<'_> {
    fn subject(self) -> Result<(TargetKind, Uuid), PersonRequestError> {
        match (self.request_id, self.goal_id, self.target) {
            (Some(id), None, _) => Ok((TargetKind::Request, id)),
            (None, Some(id), StepUpTarget::Goal) => Ok((TargetKind::Goal, id)),
            _ => Err(PersonRequestError::NotFound),
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub enum StepUpTarget<'a> {
    Approval,
    Goal,
    GoalChange {
        version: i64,
        edit_hash: Option<&'a str>,
    },
    Proposal {
        proposal: Uuid,
        hash: &'a str,
    },
}

impl StepUpTarget<'_> {
    pub fn decision(self) -> &'static str {
        match self {
            Self::Goal => "confirm",
            Self::Approval | Self::GoalChange { .. } | Self::Proposal { .. } => {
                STEP_UP_APPROVE_DECISION
            }
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub(super) struct StepUpFor<'a> {
    pub request: Option<Uuid>,
    pub goal: Option<Uuid>,
    pub target: StepUpTarget<'a>,
}

pub fn step_up_served(settings: &LibrarySettings) -> bool {
    settings.decision_pages.step_up
}

pub(super) fn approval_requires_step_up(
    settings: &LibrarySettings,
    row: &space_person_request::Model,
) -> bool {
    // Host-registered Approval kinds stay web-clickable without a step-up.
    if row.kind != "approval" || row.host_kind.is_some() {
        return false;
    }
    if row.gate.is_some() {
        return true;
    }
    row.operation
        .as_deref()
        .and_then(|name| settings.control_operations.get(name))
        .is_some_and(|control| !control.step_up_page_only())
}

pub fn step_up_decisions(
    settings: &LibrarySettings,
    request: &PersonRequest,
) -> Vec<StepUpDecision> {
    if !step_up_served(settings) || request.details.status != PersonRequestStatus::Pending {
        return Vec::new();
    }
    let serves_approve = request.details.decisions.iter().any(|decision| {
        decision.operation == "approve_request"
            && (decision.requires_step_up || decision.channel_limit == "step_up_page")
    });
    request
        .details
        .proposals
        .iter()
        .flat_map(|proposal| proposal.decisions.iter())
        .chain(request.details.decisions.iter())
        .filter(|decision| {
            decision.requires_step_up
                || decision.operation == "approve_goal"
                || decision.channel_limit == "step_up_page"
                || (serves_approve && decision.operation == "decline_request")
        })
        .cloned()
        .map(|decision| StepUpDecision {
            decision,
            fresh_sign_in: false,
        })
        .collect()
}

/// Checks that the request offers the target's decision with a step-up.
pub fn check_step_up_target(
    settings: &LibrarySettings,
    request: &PersonRequest,
    target: StepUpTarget<'_>,
) -> Result<(), PersonRequestError> {
    if !step_up_served(settings) || request.details.status != PersonRequestStatus::Pending {
        return Err(PersonRequestError::NotFound);
    }
    if matches!(target, StepUpTarget::Approval) {
        return request
            .details
            .decisions
            .iter()
            .any(|decision| decision.operation == "approve_request" && decision.requires_step_up)
            .then_some(())
            .ok_or(PersonRequestError::NotFound);
    }
    if let StepUpTarget::GoalChange { version, edit_hash } = target {
        return check_goal_change_target(request, version, edit_hash);
    }
    let StepUpTarget::Proposal { proposal, hash } = target else {
        return request
            .details
            .decisions
            .iter()
            .any(|decision| decision.operation == "confirm_goal" && decision.requires_step_up)
            .then_some(())
            .ok_or(PersonRequestError::NotFound);
    };
    let proposal_id_str = proposal.to_string();
    let Some(proposal) = request
        .details
        .proposals
        .iter()
        .find(|proposal| proposal.id == proposal_id_str)
    else {
        return Err(PersonRequestError::NotFound);
    };
    let Some(current_hash) = proposal.decisions.iter().find_map(|decision| {
        if !decision.requires_step_up || decision.operation != "approve_knowledge" {
            return None;
        }
        match &decision.bound {
            DecisionBound::Proposal { proposal, hash } if proposal == &proposal_id_str => {
                Some(hash.as_str())
            }
            _ => None,
        }
    }) else {
        return Err(PersonRequestError::NotFound);
    };
    if current_hash != hash {
        let difference = proposal_difference_for(&request.details, &proposal.id);
        return Err(PersonRequestError::ProposalChanged {
            proposal: Box::new(proposal.clone()),
            difference,
        });
    }
    Ok(())
}

pub async fn read_request_step_up(
    state: &LibraryState,
    caller: &Caller,
    request: &PersonRequest,
) -> Result<Option<RequestStepUp>, PersonRequestError> {
    if caller.is_agent() || caller.channel != Some(ActorChannel::Web) {
        return Ok(None);
    }
    let mut decisions = step_up_decisions(state.settings(), request);
    if decisions.is_empty() {
        return Ok(None);
    }
    let request_id = require_stored_id(&request.details.id)?;
    let person_id = require_stored_id(caller.person_id())?;
    let needs_fresh = decisions.iter().any(|decision| {
        decision.decision.operation == "approve_request"
            && decision.decision.channel_limit == "step_up_page"
    });
    let (row, session_is_fresh, control_needs_fresh) = state
        .run_server_read(async |handle| {
            let row = fresh_opener_in(handle.transaction(), request_id, person_id).await?;
            let session_is_fresh = state.session_is_fresh(handle.transaction(), caller).await?;
            let control_needs_fresh = if needs_fresh && !session_is_fresh {
                step_up_needs_fresh(
                    state.settings(),
                    handle.transaction(),
                    caller,
                    &request.details.id,
                )
                .await?
            } else {
                false
            };
            Ok::<_, PersonRequestError>((row, session_is_fresh, control_needs_fresh))
        })
        .await?;
    let edit = carried_edit(
        state,
        caller,
        request,
        row.as_ref().and_then(|row| row.edit.clone()),
    )
    .await?;
    if let Some(edit) = edit.as_ref() {
        sync_approval_step_up(&mut decisions, request, edit.review.requires_step_up);
    }
    for decision in &mut decisions {
        let control_step_up = decision.decision.operation == "approve_request"
            && decision.decision.channel_limit == "step_up_page";
        decision.fresh_sign_in = !session_is_fresh
            && (decision.decision.requires_step_up || (control_step_up && control_needs_fresh));
    }
    let opener = row.map(|row| match row.tool_name {
        Some(name) => StepUpOpener::Tool { name },
        None => StepUpOpener::Cli,
    });
    Ok(Some(RequestStepUp {
        decisions,
        opener,
        edit,
    }))
}

async fn step_up_needs_fresh(
    settings: &LibrarySettings,
    tx: &DatabaseTransaction,
    caller: &Caller,
    request_id: &str,
) -> Result<bool, PersonRequestError> {
    let Some(row) = PersonRequestRepository::builder()
        .connection(tx)
        .build()
        .read_in_tenant(&caller.tenant_id, request_id)
        .await?
    else {
        return Ok(false);
    };
    Ok(super::control_operations::of(settings, &row)?
        .is_some_and(|control| control.needs_fresh_sign_in()))
}

pub async fn create_step_up(
    write: &mut Write<'_>,
    caller: &Caller,
    input: CreateStepUpInput<'_>,
) -> Result<CreatedStepUp, PersonRequestError> {
    create_step_up_with_check(write, caller, input, async |_| {
        Ok::<_, PersonRequestError>(())
    })
    .await
}

/// Records a step-up after authorization checks pass and `check` succeeds, before inserting.
pub async fn create_step_up_with_check<E, F>(
    write: &mut Write<'_>,
    caller: &Caller,
    input: CreateStepUpInput<'_>,
    check: F,
) -> Result<CreatedStepUp, E>
where
    E: From<PersonRequestError>,
    F: AsyncFnOnce(&DatabaseTransaction) -> Result<(), E>,
{
    validate_target_hash(input.target)?;
    let (kind, id) = input.subject()?;
    let request_id_str = id.to_string();
    write
        .begin_operation(
            caller,
            WriteOperation::CreateStepUp,
            CallTarget::Object(kind, &request_id_str),
        )
        .await
        .map_err(PersonRequestError::from)?
        .map_err(PersonRequestError::from)?;
    let session_id = browser_session_id(caller)?;
    if let Some(goal_id) = input.goal_id {
        let goal = check_goal_step_up(write, caller, goal_id).await?;
        check(write.transaction()).await?;
        return insert_step_up(
            write,
            caller,
            (None, Some(goal.id), Some(goal.space_id), goal.link_token),
            (session_id, input.target),
        )
        .await
        .map_err(Into::into);
    }
    let (request, space) = read_request_in_tenant_with_held_edits(
        (write.handle(), write.state()),
        caller,
        &request_id_str,
        HeldEdits::Shown,
    )
    .await?;
    check_step_up_target(write.state().settings(), &request, input.target)?;
    open_request_step_up_space(write, caller, space.as_ref()).await?;
    check(write.transaction()).await?;
    let row = PersonRequestRepository::builder()
        .connection(write.transaction())
        .build()
        .read_in_tenant(&caller.tenant_id, &request.details.id)
        .await
        .map_err(PersonRequestError::from)?
        .ok_or(PersonRequestError::NotFound)?;
    insert_step_up(
        write,
        caller,
        (Some(row.id), None, row.space_id, row.link_token),
        (session_id, input.target),
    )
    .await
    .map_err(Into::into)
}

async fn open_request_step_up_space(
    write: &mut Write<'_>,
    caller: &Caller,
    space: Option<&SpaceIdentity>,
) -> Result<(), PersonRequestError> {
    let Some(space) = space else {
        return Ok(());
    };
    let authorized = check_space(write.access(), caller, &space.id, READ_ROLES).await?;
    let entry = SpaceEntry::Target(authorized.role);
    open_space(write, authorized.space.id, entry).await?;
    Ok(())
}

/// Returns current eligibility separately so Hosts can replay a recorded proof first.
pub async fn read_goal_step_up_target(
    state: &LibraryState,
    caller: &Caller,
    space: &str,
    goal: &str,
) -> Result<(Uuid, bool), PersonRequestError> {
    state
        .run_read(
            caller,
            "get_goal",
            CallTarget::Space(space),
            async |handle| {
                let authorized = check_space(
                    crate::OperationAccess::Read(handle),
                    caller,
                    space,
                    READ_ROLES,
                )
                .await?;
                let row = GoalRepository::builder()
                    .connection(handle.transaction())
                    .build()
                    .by_space_and_number(authorized.space.id, goal)
                    .await?
                    .ok_or(PersonRequestError::NotFound)?;
                let eligible = require_goal_step_up(state.settings(), caller, &row).is_ok();
                Ok((row.id, eligible))
            },
        )
        .await
}

fn require_goal_step_up(
    settings: &LibrarySettings,
    caller: &Caller,
    row: &space_goal::Model,
) -> Result<(), PersonRequestError> {
    if !step_up_served(settings)
        || settings
            .released
            .contains(crate::ACHIEVEMENT_REQUESTS_SURFACE)
        || row.state != "active"
        || row.kind != "finite"
        || Some(row.owner_person_id) != stored_id(caller.person_id())
        || row.confirmation_state.as_deref() != Some("waiting")
        || row.confirmation_claimed.unwrap_or_default() <= 0
    {
        return Err(PersonRequestError::NotFound);
    }
    Ok(())
}

async fn check_goal_step_up(
    write: &mut Write<'_>,
    caller: &Caller,
    id: Uuid,
) -> Result<space_goal::Model, PersonRequestError> {
    let row = GoalRepository::builder()
        .connection(write.transaction())
        .build()
        .by_id(&id.to_string())
        .await?
        .filter(|row| Some(row.tenant_id) == stored_id(&caller.tenant_id))
        .ok_or(PersonRequestError::NotFound)?;
    let authorized = check_space(
        write.access(),
        caller,
        &row.space_id.to_string(),
        READ_ROLES,
    )
    .await?;
    let row = GoalRepository::builder()
        .connection(write.transaction())
        .build()
        .lock_in_space(row.space_id, &id.to_string())
        .await?
        .ok_or(PersonRequestError::NotFound)?;
    require_goal_step_up(write.state().settings(), caller, &row)?;
    open_space(write, row.space_id, SpaceEntry::Target(authorized.role)).await?;
    Ok(row)
}

async fn insert_step_up(
    write: &mut Write<'_>,
    caller: &Caller,
    (request_id, goal_id, space_id, link_token): (Option<Uuid>, Option<Uuid>, Option<Uuid>, String),
    (session_id, target): (Uuid, StepUpTarget<'_>),
) -> Result<CreatedStepUp, PersonRequestError> {
    let now = live_database_now(write.transaction()).await?;
    let expires_at = now + TimeDelta::minutes(STEP_UP_WINDOW_MINUTES);
    let id = primary_key();
    let tenant_id = require_stored_id(&caller.tenant_id)?;
    let (proposal_id, hash) = match target {
        StepUpTarget::Approval | StepUpTarget::Goal => (None, None),
        StepUpTarget::GoalChange { edit_hash, .. } => (None, edit_hash.map(str::to_owned)),
        StepUpTarget::Proposal { proposal, hash } => (Some(proposal), Some(hash.to_owned())),
    };
    space_step_up::Entity::insert(space_step_up::ActiveModel {
        id: Set(id),
        tenant_id: Set(tenant_id),
        request_id: Set(request_id),
        goal_id: Set(goal_id),
        session_id: Set(session_id),
        decision: Set(target.decision().to_owned()),
        proposal_id: Set(proposal_id),
        proposal_hash: Set(hash),
        goal_version: Set(match target {
            StepUpTarget::GoalChange { version, .. } => Some(version),
            _ => None,
        }),
        expires_at: Set(expires_at.fixed_offset()),
        spent_at: Set(None),
        created_at: Set(now.fixed_offset()),
    })
    .exec_without_returning(write.transaction())
    .await?;
    write.record(
        WriteOperation::CreateStepUp,
        &caller.tenant_id,
        vec![object_refs(
            if goal_id.is_some() { "goal" } else { "request" },
            goal_id.or(request_id).ok_or(PersonRequestError::NotFound)?,
            space_id,
        )],
    );
    Ok(CreatedStepUp {
        step_up: StepUp {
            id: id.to_string(),
            decision: target.decision().to_owned(),
            request: request_id.map(|id| id.to_string()),
            goal: goal_id.map(|id| id.to_string()),
            expires_at: ApiTime(expires_at),
        },
        link_token,
    })
}

pub async fn read_step_up_by_id(
    state: &LibraryState,
    caller: &Caller,
    id: Uuid,
) -> Result<Option<StepUp>, PersonRequestError> {
    let session_id = browser_session_id(caller)?;
    let tenant_id = require_stored_id(&caller.tenant_id)?;
    let row = state
        .run_server_read(async |handle| {
            Ok::<_, PersonRequestError>(
                space_step_up::Entity::find_by_id(id)
                    .filter(space_step_up::Column::TenantId.eq(tenant_id))
                    .filter(space_step_up::Column::SessionId.eq(session_id))
                    .one(handle.transaction())
                    .await?,
            )
        })
        .await?;
    Ok(row.map(|row| StepUp {
        id: row.id.to_string(),
        decision: row.decision,
        request: row.request_id.map(|id| id.to_string()),
        goal: row.goal_id.map(|id| id.to_string()),
        expires_at: ApiTime(row.expires_at.to_utc()),
    }))
}

async fn step_up_pick(
    tx: &DatabaseTransaction,
    caller: &Caller,
    target: StepUpFor<'_>,
) -> Result<Option<(chrono::DateTime<chrono::Utc>, SelectStatement)>, PersonRequestError> {
    if caller.is_agent() || caller.channel != Some(ActorChannel::Web) {
        return Ok(None);
    }
    let Some(session_id) = caller.person_sign_in_id.as_deref().and_then(stored_id) else {
        return Ok(None);
    };
    let now = live_database_now(tx).await?;
    let mut pick = Query::select();
    pick.column(space_step_up::Column::Id)
        .from(space_step_up::Entity)
        .and_where(space_step_up::Column::SessionId.eq(session_id))
        .and_where(space_step_up::Column::Decision.eq(target.target.decision()))
        .and_where(space_step_up::Column::SpentAt.is_null())
        .and_where(space_step_up::Column::ExpiresAt.gt(now.fixed_offset()))
        .order_by(space_step_up::Column::CreatedAt, Order::Asc)
        .limit(1);
    if let Some(request) = target.request {
        pick.and_where(space_step_up::Column::RequestId.eq(request));
    } else if let Some(goal) = target.goal {
        pick.and_where(space_step_up::Column::GoalId.eq(goal));
    } else {
        return Ok(None);
    }
    if let StepUpTarget::Proposal { proposal, hash } = target.target {
        pick.and_where(space_step_up::Column::ProposalId.eq(proposal))
            .and_where(space_step_up::Column::ProposalHash.eq(hash));
    }
    apply_step_up_target_filters(&mut pick, target.target);
    Ok(Some((now, pick)))
}

pub(super) async fn has_step_up(
    tx: &DatabaseTransaction,
    caller: &Caller,
    target: StepUpFor<'_>,
) -> Result<bool, PersonRequestError> {
    let Some((_, pick)) = step_up_pick(tx, caller, target).await? else {
        return Ok(false);
    };
    Ok(space_step_up::Entity::find()
        .filter(space_step_up::Column::Id.in_subquery(pick))
        .one(tx)
        .await?
        .is_some())
}

pub(super) async fn spend_step_up(
    tx: &DatabaseTransaction,
    caller: &Caller,
    target: StepUpFor<'_>,
) -> Result<bool, PersonRequestError> {
    let Some((now, pick)) = step_up_pick(tx, caller, target).await? else {
        return Ok(false);
    };
    let result = space_step_up::Entity::update_many()
        .col_expr(
            space_step_up::Column::SpentAt,
            Expr::value(now.fixed_offset()),
        )
        .filter(space_step_up::Column::Id.in_subquery(pick))
        .exec(tx)
        .await?;
    Ok(result.rows_affected > 0)
}

fn apply_step_up_target_filters(pick: &mut SelectStatement, target: StepUpTarget<'_>) {
    match target {
        StepUpTarget::Approval => {
            pick.and_where(space_step_up::Column::GoalVersion.is_null())
                .and_where(space_step_up::Column::ProposalId.is_null())
                .and_where(space_step_up::Column::ProposalHash.is_null());
        }
        StepUpTarget::Goal => {
            pick.and_where(space_step_up::Column::GoalVersion.is_null())
                .and_where(space_step_up::Column::ProposalId.is_null());
        }
        StepUpTarget::GoalChange { version, edit_hash } => {
            match edit_hash {
                Some(hash) => {
                    pick.and_where(space_step_up::Column::ProposalHash.eq(hash));
                }
                None => {
                    pick.and_where(space_step_up::Column::ProposalHash.is_null());
                }
            }
            pick.and_where(space_step_up::Column::GoalVersion.eq(version))
                .and_where(space_step_up::Column::ProposalId.is_null());
        }
        StepUpTarget::Proposal { .. } => {
            pick.and_where(space_step_up::Column::GoalVersion.is_null());
        }
    }
}

pub(super) async fn fresh_opener_in(
    tx: &DatabaseTransaction,
    request_id: Uuid,
    person_id: Uuid,
) -> Result<Option<space_request_opener::Model>, DbErr> {
    let cutoff =
        (live_database_now(tx).await? - TimeDelta::minutes(STEP_UP_WINDOW_MINUTES)).fixed_offset();
    space_request_opener::Entity::find_by_id((request_id, person_id))
        .filter(space_request_opener::Column::SentAt.gt(cutoff))
        .one(tx)
        .await
}

pub async fn record_step_up_opener(
    state: &LibraryState,
    caller: &Caller,
    request_id: Uuid,
    tool_name: Option<&str>,
    edit: Option<&super::goals::GoalApproval>,
) -> Result<(), PersonRequestError> {
    let request_str = request_id.to_string();
    match state
        .run_retrying_write(async move |write| {
            record_opener_in(write, caller, &request_str, tool_name, edit).await
        })
        .await
    {
        Err(PersonRequestError::NotFound) => Ok(()),
        Err(PersonRequestError::Access(error)) if ends_quietly(&error) => Ok(()),
        result => result,
    }
}

async fn record_opener_in(
    write: &mut Write<'_>,
    caller: &Caller,
    request: &str,
    tool_name: Option<&str>,
    edit: Option<&super::goals::GoalApproval>,
) -> Result<(), PersonRequestError> {
    write.begin_side_write(caller, WriteOperation::RecordStepUpOpener)?;
    let discovered = PersonRequestRepository::builder()
        .connection(write.transaction())
        .build()
        .read_in_tenant(&caller.tenant_id, request)
        .await?
        .ok_or(PersonRequestError::NotFound)?;
    let (row, role) =
        lock_for_reader(write, caller, (&discovered, request), ReaderWrite::Opening).await?;
    let entry = role.map_or(SpaceEntry::Other, SpaceEntry::Target);
    open_request_spaces(write, &row, entry, None).await?;
    if row.status != "pending" {
        write.finish_without_record();
        return Ok(());
    }
    let sent_at = live_database_now(write.transaction()).await?.fixed_offset();
    let model = space_request_opener::ActiveModel {
        request_id: Set(row.id),
        person_id: Set(require_stored_id(caller.person_id())?),
        tenant_id: Set(row.tenant_id),
        tool_name: Set(tool_name.map(str::to_owned)),
        sent_at: Set(sent_at),
        edit: Set(edit
            .map(serde_json::to_value)
            .transpose()
            .map_err(anyhow::Error::from)?),
    };
    space_request_opener::Entity::insert(model)
        .on_conflict(
            OnConflict::columns([
                space_request_opener::Column::RequestId,
                space_request_opener::Column::PersonId,
            ])
            .update_columns([
                space_request_opener::Column::TenantId,
                space_request_opener::Column::ToolName,
                space_request_opener::Column::SentAt,
                space_request_opener::Column::Edit,
            ])
            .to_owned(),
        )
        .exec_without_returning(write.transaction())
        .await?;
    write.finish_without_record();
    Ok(())
}

fn browser_session_id(caller: &Caller) -> Result<Uuid, PersonRequestError> {
    if caller.is_agent() || caller.channel != Some(ActorChannel::Web) {
        return Err(PersonRequestError::BrowserOnly);
    }
    caller
        .person_sign_in_id
        .as_deref()
        .and_then(stored_id)
        .ok_or(PersonRequestError::BrowserOnly)
}

fn check_goal_change_target(
    request: &PersonRequest,
    version: i64,
    edit_hash: Option<&str>,
) -> Result<(), PersonRequestError> {
    if !is_goal_change(request) {
        return Err(PersonRequestError::NotFound);
    }
    let current = request
        .details
        .decisions
        .iter()
        .find_map(|decision| match decision.bound {
            DecisionBound::GoalVersion { version, .. }
                if decision.operation == "approve_goal"
                    && (edit_hash.is_some() || decision.requires_step_up) =>
            {
                Some(version)
            }
            _ => None,
        })
        .ok_or(PersonRequestError::NotFound)?;
    (current == version)
        .then_some(())
        .ok_or(PersonRequestError::GoalVersionChanged { current })
}

async fn carried_edit(
    state: &LibraryState,
    caller: &Caller,
    request: &PersonRequest,
    value: Option<serde_json::Value>,
) -> Result<Option<StepUpEdit>, PersonRequestError> {
    if step_up_served(state.settings())
        && request.details.status == PersonRequestStatus::Pending
        && is_goal_change(request)
        && request
            .details
            .decisions
            .iter()
            .any(|d| d.operation == "approve_goal")
        && let Some(value) = value
    {
        let approval: super::goals::GoalApproval =
            serde_json::from_value(value).map_err(anyhow::Error::from)?;
        let target = request
            .details
            .target
            .as_ref()
            .ok_or(PersonRequestError::NotFound)?;
        let space = request
            .details
            .space
            .as_ref()
            .ok_or(PersonRequestError::NotFound)?;
        let input = super::goals::GoalEditReviewInput {
            request: request.details.id.clone(),
            version: approval.version,
            edit: approval.edit.clone(),
        };
        match super::goals::review_goal_edits(state, caller, &space.id, &target.id, input).await {
            Ok(review) => return Ok(Some(StepUpEdit { approval, review })),
            Err(error) if error.problem().is_some() => {}
            Err(error) => return Err(anyhow::Error::from(error).into()),
        }
    }
    Ok(None)
}

fn sync_approval_step_up(
    decisions: &mut Vec<StepUpDecision>,
    request: &PersonRequest,
    requires_step_up: bool,
) {
    if let Some(decision) = decisions
        .iter_mut()
        .find(|d| d.decision.operation == "approve_goal")
    {
        decision.decision.requires_step_up = requires_step_up;
    } else if requires_step_up
        && let Some(mut decision) = request
            .details
            .decisions
            .iter()
            .find(|d| d.operation == "approve_goal")
            .cloned()
    {
        decision.requires_step_up = true;
        decisions.push(StepUpDecision {
            decision,
            fresh_sign_in: false,
        });
    }
}

fn validate_target_hash(target: StepUpTarget<'_>) -> Result<(), PersonRequestError> {
    if let StepUpTarget::Proposal { hash, .. } = target {
        validate_proposal_hash(hash)?;
    }
    if let StepUpTarget::GoalChange {
        edit_hash: Some(hash),
        ..
    } = target
    {
        validate_proposal_hash(hash).map_err(|error| PersonRequestError::Validation {
            field: "edit_hash",
            detail: error.message(),
        })?;
    }
    Ok(())
}

fn is_goal_change(request: &PersonRequest) -> bool {
    matches!(&request.details.words, Some(crate::RequestWords::Proposal(words)) if words.proposals.iter().any(|proposal| proposal.base_version.is_some()))
}
