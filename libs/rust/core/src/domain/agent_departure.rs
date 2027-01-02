use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::slice::from_ref;

use chrono::{DateTime, Utc};
use lorebay_http::{Claim, KeyedWrite, RecordedOutcome, claim_write};
use lorebay_messages::{Message, Value as MessageValue, message};
use lorebay_storage::{Scope, ScopeKind};
use lorebay_types::{Reference, is_id_shaped};
use sea_orm::{DatabaseTransaction, DbErr, Set};
use serde::Serialize;
use serde_json::Value;
use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::TaskTextError;
use super::agent_members::AgentMembershipError;
use super::decision_notifications::request_access;
use super::goals::{current_plan_pursuers, end_departed_pursuits};
use super::id::encode_task_id;
use super::key::{KeyKind, format_key};
use super::request_arrivals::{NewArrival, queue_withdrawal};
use super::request_decide::{
    HoldAction, holds_by_deadline, pick_holder_accounts, settle_or_take_back_hold_with,
};
use super::request_notifications::request_row_words;
use super::request_routing::{lock_held_void_entries, pending_departure_requests};
use super::space_access::tenant_space;
use super::space_hold::HoldEpisodes;
use super::stored::{require_stored_id, stored_id, stored_time};
use super::task_leases::{
    cancel_target, flags, held_child_recipients, queue_held_parent_cancellations,
    record_flag_change, task_claim, task_episodes,
};
use super::task_links::queue_upstream_canceled;
use super::task_state::record_goal_states;
use super::tenants::namespace_name;
use crate::entity::{
    member, space, space_agent_approval, space_goal, space_goal_pursuit, space_person,
    space_person_request, space_request_hold, space_task,
};
use crate::messages;
use crate::operation::{OperationAccess, object_refs};
use crate::repository::sync_request_attachments;
use crate::repository::{
    AgentApprovalRepository, AgentFileVersionRepository, DepartureSpaces, GoalPursuitRepository,
    GoalRepository, KnowledgeProposalRepository, KnowledgeRepository, MemberRepository,
    OutsideParty, PersonRepository, PersonRequestRepository, RequestHoldRepository,
    SpaceRepository, TaskRepository,
};
use crate::{
    AGENT_REMOVED, AgentIdentity, ArchivePreview, ArchivedAgent, CallContext, CallOperation,
    CallTarget, Caller, CallerError, EventKind, FactName, FrozenGoal, LibraryState,
    OperationHandle, OrgRole, PersonWordPlace, Refs, Refusal, RefusalKind, ServerWordsInput,
    SpaceAccessError, SpaceEntry, SpaceReference, States, TARGET_PUBLIC_ID, TenantError,
    WorkTransition, Write, WriteOperation, lock_tenant_for_write, read_role,
};
use crate::{StoredReason, grapheme_prefix};

pub(super) const SPACE_ARCHIVED_REASON: &str = "work_end.space_archived";

/// Complete effects within the requested membership scope.
///
/// Counts cover all effects; caller-filtered key lists may be shorter.
/// Removed and declined memberships do not contribute to `spaces`.
#[derive(Clone, Debug, Default, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct AgentDeparture {
    #[serde(skip)]
    #[builder(default = Vec::new())]
    pub work_transitions: Vec<WorkTransition>,
    /// Pre-change sponsor-owned task keys for removal notices.
    #[serde(skip)]
    #[builder(default = Vec::new())]
    pub removal_task_keys: Vec<AgentDepartureKey>,
    pub spaces: u64,
    pub working_tasks: u64,
    pub planned_assignments: u64,
    pub requests: u64,
    pub released_goals: u64,
    #[builder(default = Vec::new())]
    pub canceled_task_keys: Vec<AgentDepartureKey>,
    #[builder(default = Vec::new())]
    pub returned_task_keys: Vec<AgentDepartureKey>,
    #[builder(default = Vec::new())]
    pub withdrawn_request_keys: Vec<AgentDepartureKey>,
    #[builder(default = Vec::new())]
    pub released_goal_keys: Vec<AgentDepartureKey>,
}

#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct AgentDepartureKey {
    pub space_id: String,
    pub key: String,
    /// The work title, given only where the preview reader may read it.
    pub title: String,
    /// The task's, request's or Goal's record ID.
    // Stored removal facts name work by space and key alone.
    #[serde(skip)]
    pub id: String,
}

#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct DepartureRequestName {
    pub id: String,
    pub title: String,
    pub space_id: Option<String>,
    pub key: Option<String>,
}

pub(crate) fn departure_request_name(
    row: &space_person_request::Model,
    catalogs: &lorebay_messages::Catalogs,
) -> DepartureRequestName {
    let key = row
        .number
        .map(|number| format_key(KeyKind::Request, number));
    let title = request_row_words(row, catalogs).unwrap_or_default();
    DepartureRequestName {
        id: row.id.to_string(),
        title,
        space_id: row.space_id.map(|id| id.to_string()),
        key,
    }
}

impl AgentDeparture {
    pub(crate) fn removal_metadata(&self) -> BTreeMap<String, Value> {
        [(
            "canceled_tasks".into(),
            serde_json::json!(
                self.removal_task_keys
                    .iter()
                    .map(|item| &item.key)
                    .collect::<Vec<_>>()
            ),
        )]
        .into()
    }

    pub(crate) fn org_removal_metadata(&self) -> BTreeMap<String, Value> {
        let mut metadata = self.removal_metadata();
        if !self.removal_task_keys.is_empty() {
            metadata.insert(
                "canceled_task_spaces".into(),
                serde_json::json!(
                    self.removal_task_keys
                        .iter()
                        .map(|item| {
                            serde_json::json!({"space_id": item.space_id, "key": item.key})
                        })
                        .collect::<Vec<_>>()
                ),
            );
        }
        metadata
    }

    fn counted(mut self) -> Self {
        self.removal_task_keys.sort();
        self.canceled_task_keys.sort();
        self.returned_task_keys.sort();
        self.withdrawn_request_keys.sort();
        self.released_goal_keys.sort();
        self.released_goals = self.released_goal_keys.len() as u64;
        self.working_tasks = self.canceled_task_keys.len() as u64;
        self.planned_assignments = self.returned_task_keys.len() as u64;
        self.requests = self.withdrawn_request_keys.len() as u64;
        self
    }
}

/// Host-authorized departure in one space, or the whole tenant when unscoped.
///
/// `cause` is the departure code; `reason` holds authored words or a catalog reason
/// shared by the tasks, pursuits and requests it ends.
/// Use [`agent_work_reason`] for generated reasons.
#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct AgentDepartureInput {
    pub agent_id: String,
    pub space_id: Option<String>,
    pub cause: String,
    pub reason: StoredReason,
    pub actor_id: Option<String>,
    pub now: i64,
    pub membership: AgentMembershipEffect,
}

impl AgentDepartureInput {
    fn task_canceler(&self) -> Result<Option<Uuid>, DbErr> {
        match self.cause.as_str() {
            "agent_disconnected" | "agent_removed" => {
                self.actor_id.as_deref().map(require_stored_id).transpose()
            }
            _ => Ok(None),
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AgentMembershipEffect {
    Keep,
    Remove,
}

#[derive(Clone, Debug, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct AgentRemoval {
    pub outcome: String,
    pub agent: AgentIdentity,
    /// The name and slug are empty for a former member.
    pub space: super::SpaceIdentity,
    pub effects: AgentDeparture,
}

/// Projects work keys through the person's current memberships and read policy.
/// Counts retain the complete departure scope, including spaces the person cannot read.
pub async fn readable_agent_departure(
    state: &LibraryState,
    caller: &Caller,
    effects: AgentDeparture,
) -> Result<AgentDeparture, AgentMembershipError> {
    caller.person()?;
    state
        .run_server_read(async |handle| {
            readable_agent_departure_in(state, handle.transaction(), caller, effects).await
        })
        .await
}

/// Filters departure keys in the transaction where an approval is prepared.
async fn readable_agent_departure_in(
    state: &LibraryState,
    transaction: &DatabaseTransaction,
    caller: &Caller,
    mut effects: AgentDeparture,
) -> Result<AgentDeparture, AgentMembershipError> {
    let handle = OperationHandle::Read(transaction, &state.settings().catalogs);
    handle
        .check_live_tenant(&caller.tenant_id)
        .await
        .map_err(SpaceAccessError::from)?;
    let spaces = effects
        .canceled_task_keys
        .iter()
        .chain(&effects.returned_task_keys)
        .chain(&effects.withdrawn_request_keys)
        .chain(&effects.released_goal_keys)
        .map(|item| require_stored_id(&item.space_id))
        .collect::<Result<BTreeSet<_>, _>>()?;
    let roles = super::space_access::roles_in_spaces(
        handle,
        caller,
        &spaces.into_iter().collect::<Vec<_>>(),
    )
    .await?;
    let (readable_tasks, readable_requests, readable_goals) = readable_work_spaces(
        state,
        handle.transaction(),
        caller,
        &roles.keys().copied().collect::<Vec<_>>(),
    )
    .await?;
    effects
        .canceled_task_keys
        .retain(|item| readable_tasks.contains(&item.space_id));
    effects
        .returned_task_keys
        .retain(|item| readable_tasks.contains(&item.space_id));
    effects
        .withdrawn_request_keys
        .retain(|item| readable_requests.contains(&item.space_id));
    effects
        .released_goal_keys
        .retain(|item| readable_goals.contains(&item.space_id));
    effects.work_transitions.clear();
    effects.removal_task_keys.clear();
    Ok(effects)
}

/// The complete departure counts and the work keys the approver may read, in the current write.
pub async fn agent_departure_approval_values(
    write: &Write<'_>,
    approver: &Caller,
    input: &AgentDepartureInput,
) -> Result<Vec<crate::ApprovalValue>, AgentMembershipError> {
    let lines = agent_departure_reading(write, approver, input, None).await?;
    Ok(lines.into_iter().map(|line| line.value).collect())
}

/// `agent_departure_approval_values`, with what approving each line agrees to.
/// `approval` is the request being read, which its own lines leave out.
pub async fn agent_departure_reading(
    write: &Write<'_>,
    approver: &Caller,
    input: &AgentDepartureInput,
    approval: Option<Uuid>,
) -> Result<Vec<crate::ReadingLine>, AgentMembershipError> {
    let tenant = &approver.tenant_id;
    // Settling due holds uses the same instant, so the counts cover what it reopens.
    let now = write.pick_now().await?;
    let effects = preview_departure(
        write.transaction(),
        tenant,
        input,
        (approval, now),
        &write.state().settings().catalogs,
    )
    .await?;
    let effects =
        readable_agent_departure_in(write.state(), write.transaction(), approver, effects).await?;
    let mut lines = vec![effects_line(&effects)];
    let groups = departure_approval_groups(effects);
    let ids = groups
        .iter()
        .flat_map(|(_, keys)| keys.iter())
        .map(|key| require_stored_id(&key.space_id))
        .collect::<Result<BTreeSet<_>, _>>()?;
    let spaces = SpaceRepository::builder()
        .connection(write.transaction())
        .build()
        .identities(
            &approver.tenant_id,
            &ids.into_iter().collect::<Vec<_>>(),
            &write.state().settings().catalogs,
        )
        .await?;
    for (name, keys) in groups {
        let (named, claims): (Vec<_>, Vec<_>) = keys
            .iter()
            .filter_map(|key| {
                let space = spaces.get(&require_stored_id(&key.space_id).ok()?)?;
                let claim = (key.id.clone(), 1);
                let named = message!(
                    messages,
                    "request-agent-departure-key",
                    work = MessageValue::Text(if key.title.is_empty() {
                        key.key.clone()
                    } else {
                        format!("{} {}", key.key, key.title)
                    }),
                    space = MessageValue::Text(space.name.clone())
                );
                Some((named.english(), claim))
            })
            .unzip();
        if !named.is_empty() {
            let named = named.join(", ");
            lines.push(crate::ReadingLine::counted(name.english(), named, claims));
        }
    }
    Ok(lines)
}

fn effects_line(effects: &AgentDeparture) -> crate::ReadingLine {
    let counts = [
        ("", 1),
        ("spaces", effects.spaces),
        ("goals", effects.released_goals),
        ("tasks", effects.working_tasks),
        ("planned", effects.planned_assignments),
        ("requests", effects.requests),
    ];
    let name = message!(messages, "request-agent-departure-label").english();
    let summary = departure_approval_summary(effects).english();
    crate::ReadingLine::counted(name, summary, counts)
}

fn departure_approval_summary(effects: &AgentDeparture) -> Message {
    message!(
        messages,
        "request-agent-departure-effects",
        spaces = approval_count(effects.spaces),
        goals = approval_count(effects.released_goals),
        tasks = approval_count(effects.working_tasks),
        planned = approval_count(effects.planned_assignments),
        requests = approval_count(effects.requests)
    )
}

fn departure_approval_groups(effects: AgentDeparture) -> [(Message, Vec<AgentDepartureKey>); 4] {
    [
        (
            message!(messages, "request-agent-departure-tasks"),
            effects.canceled_task_keys,
        ),
        (
            message!(messages, "request-agent-departure-planned"),
            effects.returned_task_keys,
        ),
        (
            message!(messages, "request-agent-departure-requests"),
            effects.withdrawn_request_keys,
        ),
        (
            message!(messages, "request-agent-departure-goals"),
            effects.released_goal_keys,
        ),
    ]
}

fn approval_count(value: u64) -> MessageValue {
    MessageValue::Count(i64::try_from(value).unwrap_or(i64::MAX))
}

fn departure_key(
    id: Uuid,
    space: Uuid,
    kind: KeyKind,
    number: i64,
    title: &str,
) -> AgentDepartureKey {
    AgentDepartureKey {
        space_id: space.to_string(),
        key: format_key(kind, number),
        title: title.to_owned(),
        id: id.to_string(),
    }
}

async fn disconnection_reason(
    transaction: &DatabaseTransaction,
    caller: &Caller,
    limit: usize,
) -> Result<StoredReason, AgentMembershipError> {
    let actor = PersonRepository::builder()
        .connection(transaction)
        .build()
        .by_id(&caller.tenant_id, caller.person_id())
        .await?
        .ok_or(AgentMembershipError::NotFound)?;
    Ok(agent_work_reason(&actor.name, None, limit))
}

/// Formats a single-line task/request reason within the task character limit.
///
/// `space` selects a Viewer role change; `None` selects a disconnection. Only
/// interpolated names are shortened, preserving the rule wording.
pub fn agent_work_reason(name: &str, space: Option<&str>, limit: usize) -> StoredReason {
    if let Some(space) = space {
        let rule = " became a Viewer of ";
        let space = bounded_reason_name(space, (limit - rule.len()) / 2);
        let name = bounded_reason_name(name, limit - rule.len() - space.chars().count());
        StoredReason::coded(
            "work_end.became_viewer",
            message!(
                messages,
                "work-end-became-viewer",
                name = MessageValue::Text(name),
                space = MessageValue::Text(space)
            ),
        )
    } else {
        let rule = "disconnected by ";
        StoredReason::coded(
            "work_end.disconnected",
            message!(
                messages,
                "work-end-disconnected",
                name = MessageValue::Text(bounded_reason_name(name, limit - rule.len()))
            ),
        )
    }
}

pub(in crate::domain) fn bounded_reason_name(name: &str, limit: usize) -> String {
    let result: String = name
        .chars()
        .map(|ch| {
            if ch.is_control() || matches!(ch, '\u{2028}' | '\u{2029}') {
                ' '
            } else {
                ch
            }
        })
        .collect();
    if result.chars().count() > limit {
        return format!("{}…", grapheme_prefix(&result, limit.saturating_sub(1)));
    }
    result
}

/// Resolves a person's removal space through membership or a matching sponsored agent.
pub async fn read_agent_removal_space(
    state: &LibraryState,
    caller: &Caller,
    space: &str,
    agent: &str,
    sponsor: Option<&str>,
) -> Result<SpaceReference, AgentMembershipError> {
    state
        .run_read(
            caller,
            WriteOperation::RemoveAgent,
            CallTarget::Space(space),
            async |handle| {
                caller.person()?;
                let access = super::space_access::check_space(
                    OperationAccess::Read(handle),
                    caller,
                    space,
                    super::space_access::READ_ROLES,
                )
                .await;
                match access {
                    Ok(authorized) => {
                        return Ok(SpaceReference {
                            id: authorized.space.id.to_string(),
                        });
                    }
                    Err(SpaceAccessError::NotFound)
                        if sponsor.is_some()
                            && state
                                .permissions(handle.transaction(), caller)
                                .await?
                                .iter()
                                .any(|permission| permission == "manage_agents") => {}
                    Err(error) => return Err(error.into()),
                }
                let resolved = crate::resolve_space(handle.transaction(), caller, space).await?;
                let agent = stored_id(agent).ok_or(SpaceAccessError::NotFound)?;
                let member = MemberRepository::builder()
                    .connection(handle.transaction())
                    .build()
                    .by_agent(require_stored_id(&resolved.id)?, agent)
                    .await?
                    .ok_or(SpaceAccessError::NotFound)?;
                authorize_removal_replay(state, handle, caller, (&resolved.id, &member, sponsor))
                    .await?;
                Ok(resolved)
            },
        )
        .await
}

pub async fn preview_agent_departure(
    transaction: &DatabaseTransaction,
    tenant: &str,
    input: &AgentDepartureInput,
    catalogs: &lorebay_messages::Catalogs,
) -> Result<AgentDeparture, AgentMembershipError> {
    let now = super::request_decide::live_database_now(transaction).await?;
    preview_departure(transaction, tenant, input, (None, now), catalogs).await
}

pub(super) async fn preview_departure(
    transaction: &DatabaseTransaction,
    tenant: &str,
    input: &AgentDepartureInput,
    (approval, now): (Option<Uuid>, DateTime<Utc>),
    catalogs: &lorebay_messages::Catalogs,
) -> Result<AgentDeparture, AgentMembershipError> {
    let mut rows = departure_rows(transaction, tenant, input, usize::MAX).await?;
    rows.requests.retain(|row| Some(row.id) != approval);
    let mut departure = rows.effective_counts(transaction, now, catalogs).await?;
    if disconnects(input) {
        let asker = OutsideParty::Agent(require_stored_id(&input.agent_id)?);
        let outside = pending_outside_requests(transaction, tenant, asker, now).await?;
        let others = outside.iter().filter(|row| Some(row.id) != approval);
        departure.requests += others.count() as u64;
    }
    Ok(departure)
}

/// A disconnect, which ends the agent's access to the whole organization.
fn disconnects(input: &AgentDepartureInput) -> bool {
    input.space_id.is_none() && input.membership == AgentMembershipEffect::Remove
}

pub(crate) async fn open_outside_requests(
    transaction: &DatabaseTransaction,
    tenant: &str,
    asker: OutsideParty,
) -> anyhow::Result<Vec<space_person_request::Model>> {
    let mut rows = PersonRequestRepository::builder()
        .connection(transaction)
        .build()
        .open_outside_spaces(require_stored_id(tenant)?, asker)
        .await?;
    let ids: Vec<_> = rows.iter().map(|row| row.id).collect();
    // An agent's join keeps the ending it has.
    let joins: BTreeSet<_> = AgentApprovalRepository::builder()
        .connection(transaction)
        .build()
        .live_for_requests(&ids)
        .await?
        .into_iter()
        .filter(|row| row.state == "pending")
        .map(|row| row.request_id)
        .collect();
    rows.retain(|row| !joins.contains(&row.id));
    Ok(rows)
}

/// The open requests a departure would withdraw, without those a due hold has already decided.
pub(crate) async fn pending_outside_requests(
    transaction: &DatabaseTransaction,
    tenant: &str,
    asker: OutsideParty,
    now: DateTime<Utc>,
) -> anyhow::Result<Vec<space_person_request::Model>> {
    let mut rows = open_outside_requests(transaction, tenant, asker).await?;
    let ids: Vec<_> = rows.iter().map(|row| row.id).collect();
    let reopened = super::goals::reopened_gates_for_rows(transaction, &rows, now).await?;
    let pending: BTreeSet<_> = PersonRequestRepository::builder()
        .connection(transaction)
        .build()
        .pending_ids_at(&ids, now, &reopened)
        .await?
        .into_iter()
        .map(|(id, _)| id)
        .collect();
    rows.retain(|row| pending.contains(&row.id));
    Ok(rows)
}

/// Ends the open requests a disconnected agent or a departed person asked outside any space.
pub(crate) async fn withdraw_outside_requests(
    write: &mut Write<'_>,
    tenant: &str,
    asker: OutsideParty,
    (cause, reason): (&str, Option<&StoredReason>),
) -> anyhow::Result<u64> {
    let found = open_outside_requests(write.transaction(), tenant, asker).await?;
    if found.is_empty() {
        return Ok(0);
    }
    let ids: Vec<_> = found.iter().map(|row| row.id).collect();
    lock_held_void_entries(write.transaction(), &ids).await?;
    let mut rows = PersonRequestRepository::builder()
        .connection(write.transaction())
        .build()
        .locked_ids(&ids)
        .await?;
    take_back_departure_holds(write, &mut rows).await?;
    let ids: Vec<_> = rows.iter().map(|row| row.id).collect();
    crate::repository::AgentOrgJoinRepository::builder()
        .connection(write.transaction())
        .build()
        .delete_pending(&ids, None)
        .await?;
    let actor = write
        .caller()
        .and_then(|caller| stored_id(caller.person_id()));
    let now = write.now_millis()?;
    let repo = PersonRequestRepository::builder()
        .connection(write.transaction())
        .build();
    if let Some(reason) = reason {
        repo.withdraw_with_reasons(&BTreeMap::from([(reason, ids.clone())]), actor, now, cause)
            .await?;
    } else {
        repo.withdraw(&ids, actor, now, (cause, None)).await?;
    }
    for mut row in rows {
        row.status = "withdrawn".into();
        let (refs, mut metadata) = super::request_decide::event_parts(&row, "pending");
        metadata.insert("cause".into(), serde_json::json!(cause));
        metadata.insert("recipients".into(), serde_json::json!([]));
        write.record_kind_metadata(
            WriteOperation::WithdrawRequest,
            crate::REQUEST_WITHDRAWN,
            tenant,
            (refs, metadata),
        );
    }
    Ok(ids.len() as u64)
}

pub async fn end_agent_work(
    write: &mut Write<'_>,
    tenant: &str,
    input: &AgentDepartureInput,
) -> Result<AgentDeparture, AgentMembershipError> {
    let rows = lock_agent_departure(write, tenant, input).await?;
    apply_agent_departure(write, tenant, input, rows).await
}

pub(crate) async fn lock_agent_departure(
    write: &mut Write<'_>,
    tenant: &str,
    input: &AgentDepartureInput,
) -> Result<DepartureRows, AgentMembershipError> {
    if let StoredReason::Words(words) = &input.reason {
        crate::check_length(words, write.state().settings().core.texts.reason)
            .map_err(TaskTextError::TooLong)
            .map_err(anyhow::Error::from)?;
    }
    if let StoredReason::Coded { code, values } = &input.reason {
        let catalogs = write.handle().catalogs();
        if catalogs
            .storable_values(code, &input.reason.message(catalogs))
            .as_ref()
            != Some(values)
        {
            return Err(anyhow::anyhow!("Unregistered work end reason: {code}").into());
        }
    }
    lock_tenant_for_write(write.transaction(), tenant)
        .await
        .map_err(SpaceAccessError::from)?;
    if let Some(space) = &input.space_id {
        SpaceRepository::builder()
            .connection(write.transaction())
            .build()
            .live_by_id(space)
            .await?
            .filter(|row| row.tenant_id.to_string() == tenant)
            .ok_or(SpaceAccessError::NotFound)?;
    }
    let rows = locked_departure_rows(
        write.transaction(),
        tenant,
        input,
        write.state().settings().core.texts.reason,
    )
    .await?;
    rows.open_work_spaces(write).await?;
    Ok(rows)
}

pub(crate) async fn apply_agent_departure(
    write: &mut Write<'_>,
    tenant: &str,
    input: &AgentDepartureInput,
    rows: DepartureRows,
) -> Result<AgentDeparture, AgentMembershipError> {
    let mut departure = apply_departure(write, tenant, input, rows).await?;
    if disconnects(input) {
        let agent = require_stored_id(&input.agent_id)?;
        // A reconnect must find no open upload, or an old address would work again.
        AgentFileVersionRepository::builder()
            .connection(write.transaction())
            .build()
            .expire_agent_stores(require_stored_id(tenant)?, agent, stored_time(input.now)?)
            .await
            .map_err(SpaceAccessError::from)?;
        let asker = OutsideParty::Agent(agent);
        let words = (input.cause.as_str(), Some(&input.reason));
        departure.requests += withdraw_outside_requests(write, tenant, asker, words).await?;
    }
    Ok(departure)
}

async fn apply_departure(
    write: &mut Write<'_>,
    tenant: &str,
    input: &AgentDepartureInput,
    rows: DepartureRows,
) -> Result<AgentDeparture, AgentMembershipError> {
    apply_departure_with_reasons(write, tenant, input, rows, (&BTreeMap::new(), None)).await
}

async fn apply_departure_with_reasons(
    write: &mut Write<'_>,
    tenant: &str,
    input: &AgentDepartureInput,
    mut rows: DepartureRows,
    (space_reasons, archive_reason): (&BTreeMap<Uuid, StoredReason>, Option<&StoredReason>),
) -> Result<AgentDeparture, AgentMembershipError> {
    if input.cause != "space_archived" {
        take_back_departure_holds(write, &mut rows.requests).await?;
    }
    let mut counts = rows.counts(&write.state().settings().catalogs);
    counts.work_transitions = rows.transitions(&input.cause);
    let canceled = end_tasks(write, tenant, &rows, input, (space_reasons, archive_reason)).await?;
    let reasons = (&input.reason, space_reasons);
    end_departed_pursuits(write, tenant, &rows.pursuits, reasons).await?;
    if archive_reason.is_some() {
        queue_archive_cancellations(write, tenant, &rows, input.now)?;
    } else {
        queue_departure_cancellations(write, tenant, &rows, input)?;
        queue_departure_upstream(write, tenant, input, &canceled).await?;
        queue_pursuer_departure_cancellations(write, tenant, &rows.tasks, &canceled, input).await?;
    }
    let requests = rows.requests.iter().map(|row| row.id).collect::<Vec<_>>();
    let actor = input
        .actor_id
        .as_deref()
        .map(require_stored_id)
        .transpose()?;
    withdraw_departing_proposals(write, &requests, actor, input.now).await?;
    withdraw_departure_requests(
        write.transaction(),
        &rows,
        input,
        actor,
        (space_reasons, archive_reason),
    )
    .await?;
    queue_departure_withdrawals(write, &rows, input)?;
    finish_departure(write, tenant, input, (&rows, actor)).await?;
    Ok(counts)
}

async fn withdraw_departing_proposals(
    write: &mut Write<'_>,
    requests: &[Uuid],
    actor: Option<Uuid>,
    now: i64,
) -> Result<(), AgentMembershipError> {
    let proposals = KnowledgeProposalRepository::builder()
        .connection(write.transaction())
        .build()
        .children(requests)
        .await?
        .into_iter()
        .map(|(proposal, _)| proposal)
        .filter(|proposal| proposal.status == "pending")
        .collect::<Vec<_>>();
    super::knowledge_files::end_proposal_files(write, &proposals, actor)
        .await
        .map_err(anyhow::Error::from)?;
    let unpublished = proposals
        .iter()
        .filter(|proposal| proposal.action == "create")
        .map(|proposal| proposal.knowledge_id)
        .collect::<BTreeSet<_>>();
    KnowledgeRepository::builder()
        .connection(write.transaction())
        .build()
        .release_unpublished(&unpublished.into_iter().collect::<Vec<_>>(), now)
        .await?;
    KnowledgeProposalRepository::builder()
        .connection(write.transaction())
        .build()
        .withdraw_requests(requests, actor, now)
        .await?;
    Ok(())
}

async fn withdraw_departing_host_joins(
    write: &mut Write<'_>,
    tenant: &str,
    rows: &DepartureRows,
    input: &AgentDepartureInput,
    actor: Option<Uuid>,
) -> Result<(), AgentMembershipError> {
    let member_ids: Vec<Uuid> = rows.members.iter().map(|member| member.id).collect();
    AgentApprovalRepository::builder()
        .connection(write.transaction())
        .build()
        .withdraw_pending(&member_ids, actor, stored_time(input.now)?)
        .await?;
    let check_requests: Vec<_> = rows.host_joins.iter().map(|row| row.id).collect();
    if check_requests.is_empty() {
        return Ok(());
    }
    sync_request_attachments(write, &check_requests).await?;
    let departing: Vec<_> = rows
        .members
        .iter()
        .filter(|_| disconnects(input))
        .filter_map(|row| row.agent_id)
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    close_unblocked_host_requests(write, tenant, check_requests, (input, &departing), actor)
        .await?;
    Ok(())
}

async fn close_unblocked_host_requests(
    write: &mut Write<'_>,
    tenant: &str,
    check_requests: Vec<Uuid>,
    (input, departing): (&AgentDepartureInput, &[Uuid]),
    actor: Option<Uuid>,
) -> Result<(), AgentMembershipError> {
    let host_requests = PersonRequestRepository::builder()
        .connection(write.transaction())
        .build()
        .locked_ids(&check_requests)
        .await?;
    crate::repository::AgentOrgJoinRepository::builder()
        .connection(write.transaction())
        .build()
        .delete_pending(&check_requests, Some(departing))
        .await?;
    let now = stored_time(write.now_millis()?)?.with_timezone(&Utc);
    let pending = super::agent_org_join::host_requests_with_pending_joins(
        write.transaction(),
        &check_requests,
    )
    .await?;
    for mut host_req in host_requests {
        if host_req.status != "pending" || host_req.space_id.is_some() {
            continue;
        }
        if pending.contains(&host_req.id) {
            continue;
        }
        super::request_decide::settle_or_take_back(
            write,
            &mut host_req,
            now,
            HoldAction::Cancel("withdrawn"),
        )
        .await
        .map_err(anyhow::Error::from)?;
        if host_req.status != "pending" {
            continue;
        }
        withdraw_unblocked_host_request(write, tenant, host_req, input, actor).await?;
    }
    Ok(())
}

fn reason_without_space(reason: &StoredReason) -> StoredReason {
    let not_needed = || {
        StoredReason::coded(
            "work_end.not_needed",
            message!(messages, "work-end-not-needed"),
        )
    };
    let StoredReason::Coded { code, values } = reason else {
        return reason.clone();
    };
    let text = |key: &str| {
        values
            .get(key)
            .and_then(Value::as_str)
            .map(|value| MessageValue::Text(value.to_owned()))
    };
    match code.as_str() {
        "work_end.member_left" => match text("name") {
            Some(name) => StoredReason::coded(
                "work_end.member_left_no_space",
                message!(messages, "work-end-member-left-no-space", name = name),
            ),
            None => not_needed(),
        },
        "work_end.member_removed" => match text("name") {
            Some(name) => StoredReason::coded(
                "work_end.member_removed_no_space",
                message!(messages, "work-end-member-removed-no-space", name = name),
            ),
            None => not_needed(),
        },
        "work_end.member_removed_by" => match (text("name"), text("actor")) {
            (Some(name), Some(actor)) => StoredReason::coded(
                "work_end.member_removed_by_no_space",
                message!(
                    messages,
                    "work-end-member-removed-by-no-space",
                    name = name,
                    actor = actor
                ),
            ),
            _ => not_needed(),
        },
        "work_end.became_viewer" => match text("name") {
            Some(name) => StoredReason::coded(
                "work_end.became_viewer_no_space",
                message!(messages, "work-end-became-viewer-no-space", name = name),
            ),
            None => not_needed(),
        },
        SPACE_ARCHIVED_REASON => not_needed(),
        _ if values.contains_key("place") || values.contains_key("space") => not_needed(),
        _ => reason.clone(),
    }
}

async fn withdraw_unblocked_host_request(
    write: &mut Write<'_>,
    tenant: &str,
    mut host_req: space_person_request::Model,
    input: &AgentDepartureInput,
    actor: Option<Uuid>,
) -> Result<(), AgentMembershipError> {
    let reason = reason_without_space(&input.reason);
    PersonRequestRepository::builder()
        .connection(write.transaction())
        .build()
        .withdraw_with_reasons(
            &BTreeMap::from([(&reason, vec![host_req.id])]),
            actor,
            input.now,
            &input.cause,
        )
        .await?;
    host_req.status = "withdrawn".into();
    host_req.cause = Some(input.cause.clone());
    (
        host_req.reason,
        host_req.reason_code,
        host_req.reason_values,
    ) = reason.columns();
    let (refs, mut metadata) = super::request_decide::event_parts(&host_req, "pending");
    metadata.insert("cause".into(), serde_json::json!(input.cause));
    metadata.insert("recipients".into(), serde_json::json!([]));
    write.record_kind_metadata(
        WriteOperation::WithdrawRequest,
        crate::REQUEST_WITHDRAWN,
        tenant,
        (refs, metadata),
    );
    Ok(())
}

fn pending_attachment_survives(
    approvals: &[space_agent_approval::Model],
    ended_members: &BTreeSet<Uuid>,
) -> bool {
    approvals
        .iter()
        .any(|row| row.state == "pending" && !ended_members.contains(&row.member_id))
}

async fn withdraw_departure_requests(
    transaction: &DatabaseTransaction,
    rows: &DepartureRows,
    input: &AgentDepartureInput,
    actor: Option<Uuid>,
    (space_reasons, request_reason): (&BTreeMap<Uuid, StoredReason>, Option<&StoredReason>),
) -> Result<(), AgentMembershipError> {
    let base_reason = request_reason.unwrap_or(&input.reason);
    let org_reason = reason_without_space(base_reason);
    let mut groups = BTreeMap::<&StoredReason, Vec<_>>::new();
    for row in &rows.requests {
        let reason = if row.space_id.is_none() {
            &org_reason
        } else {
            row.from_task_id
                .and_then(|id| rows.cascaded.get(&id))
                .or_else(|| row.space_id.and_then(|space| space_reasons.get(&space)))
                .unwrap_or(base_reason)
        };
        groups.entry(reason).or_default().push(row.id);
    }
    let requests = PersonRequestRepository::builder()
        .connection(transaction)
        .build();
    requests
        .withdraw_with_reasons(&groups, actor, input.now, &input.cause)
        .await?;
    Ok(())
}

fn queue_departure_withdrawals(
    write: &mut Write<'_>,
    rows: &DepartureRows,
    input: &AgentDepartureInput,
) -> Result<(), AgentMembershipError> {
    // A disconnected agent reads the disconnect's refusal instead.
    let disconnected = disconnects(input).then(|| departing_agents(rows, input));
    let now = stored_time(input.now)?;
    let told = rows.requests.iter().filter(|row| {
        !disconnected.as_ref().is_some_and(|agents| {
            row.requester_agent_id
                .is_some_and(|agent| agents.contains(&agent))
        })
    });
    for row in told {
        queue_withdrawal(write, row, now);
    }
    Ok(())
}

fn departing_agents(rows: &DepartureRows, input: &AgentDepartureInput) -> BTreeSet<Uuid> {
    rows.members
        .iter()
        .filter_map(|row| row.agent_id)
        .chain(stored_id(&input.agent_id))
        .collect()
}

async fn take_back_departure_holds(
    write: &mut Write<'_>,
    requests: &mut Vec<space_person_request::Model>,
) -> Result<(), AgentMembershipError> {
    let now = stored_time(write.now_millis()?)?.with_timezone(&chrono::Utc);
    let ids: Vec<_> = requests.iter().map(|row| row.id).collect();
    let mut holds = RequestHoldRepository::builder()
        .connection(write.transaction())
        .build()
        .active_for_requests(&ids)
        .await?;
    // Settling a due hold runs that request's decision and host effects.
    let accounts = match requests.first() {
        Some(first) => pick_holder_accounts(write, first.tenant_id, &holds)
            .await
            .map_err(anyhow::Error::from)?,
        None => HashMap::new(),
    };
    for (request, hold) in holds_by_deadline(requests, &mut holds) {
        settle_or_take_back_hold_with(
            write,
            request,
            (now, HoldAction::End),
            (hold, Some(&accounts)),
        )
        .await
        .map_err(anyhow::Error::from)?;
    }
    requests.retain(|row| row.status == "pending");
    Ok(())
}

/// Applies sponsored work effects inside the cause's already-authorized write.
///
/// The Host supplies the membership scope and machine cause, changes access in
/// this same transaction, and commits once through `finish_write`. `Keep`
/// preserves pending joins for a Viewer change; `Remove` ends active and pending
/// memberships. Task/request reasons remain separate from machine cause codes.
pub async fn end_sponsored_agent_work(
    write: &mut Write<'_>,
    tenant: &str,
    person: &str,
    scope: (Uuid, AgentMembershipEffect),
    cause: &str,
) -> anyhow::Result<AgentDeparture> {
    end_sponsored(
        write,
        tenant,
        person,
        (Some(scope.0), scope.1),
        (cause, None),
    )
    .await
}

pub(crate) async fn end_locked_space_sponsored_agent_work(
    write: &mut Write<'_>,
    tenant: &str,
    person: &str,
    scope: (Uuid, AgentMembershipEffect),
    cause: &str,
) -> anyhow::Result<AgentDeparture> {
    let locked = BTreeSet::from([scope.0]);
    end_sponsored(
        write,
        tenant,
        person,
        (Some(scope.0), scope.1),
        (cause, Some(&locked)),
    )
    .await
}

pub(crate) async fn end_org_sponsored_agent_work(
    write: &mut Write<'_>,
    tenant: &str,
    person: &str,
    cause: &str,
    locked: &BTreeSet<Uuid>,
) -> anyhow::Result<AgentDeparture> {
    end_sponsored(
        write,
        tenant,
        person,
        (None, AgentMembershipEffect::Remove),
        (cause, Some(locked)),
    )
    .await
}

async fn end_sponsored(
    write: &mut Write<'_>,
    tenant: &str,
    person: &str,
    scope: (Option<Uuid>, AgentMembershipEffect),
    (cause, held): (&str, Option<&BTreeSet<Uuid>>),
) -> anyhow::Result<AgentDeparture> {
    lock_tenant_for_write(write.transaction(), tenant).await?;
    let rows = locked_sponsored_rows(write, tenant, person, scope, held).await?;
    rows.open_work_spaces(write).await?;
    let Some(agent) = rows.members.iter().find_map(|row| row.agent_id) else {
        return Ok(rows.counts(&write.state().settings().catalogs));
    };
    let actor = write.caller().map(|caller| caller.person_id.as_str());
    let input = AgentDepartureInput {
        agent_id: agent.to_string(),
        space_id: scope.0.map(|id| id.to_string()),
        cause: cause.into(),
        reason: sponsored_work_reason(
            write.transaction(),
            tenant,
            person,
            (actor, scope.0, cause),
            write.state().settings().core.texts.reason,
        )
        .await?,
        actor_id: actor.map(ToOwned::to_owned),
        now: super::time::now_millis()?,
        membership: scope.1,
    };
    Ok(apply_departure(write, tenant, &input, rows).await?)
}

fn record_agent_exits(write: &mut Write<'_>, tenant: &str, cause: &str, members: &[member::Model]) {
    let operation = write
        .current_operation()
        .unwrap_or(WriteOperation::RemoveMember);
    for (agent, space) in members
        .iter()
        .filter(|row| row.state == "active")
        .filter_map(|row| Some((row.agent_id?, row.space_id)))
    {
        write.record_kind_metadata(
            operation,
            AGENT_REMOVED,
            tenant,
            (
                vec![object_refs("agent", agent, Some(space))],
                departure_metadata(cause, "active"),
            ),
        );
    }
}

fn departure_metadata(cause: &str, before: &str) -> BTreeMap<String, Value> {
    [
        ("cause".into(), serde_json::json!(cause)),
        ("before_state".into(), serde_json::json!(before)),
    ]
    .into()
}

pub(super) async fn end_sponsored_work_in_spaces(
    write: &mut Write<'_>,
    tenant: &str,
    person: &space_person::Model,
    space_names: &BTreeMap<Uuid, &str>,
) -> anyhow::Result<BTreeMap<Uuid, Vec<WorkTransition>>> {
    if space_names.is_empty() {
        return Ok(BTreeMap::new());
    }
    let reason_limit = write.state().settings().core.texts.reason;
    let transaction = write.transaction();
    let spaces: Vec<_> = space_names.keys().copied().collect();
    // The cap already holds the space locks, so the eligible memberships stay fixed.
    let members = MemberRepository::builder()
        .connection(transaction)
        .build()
        .current_agents_in_spaces(&spaces, None, Some(person.id))
        .await?;
    let pairs: BTreeSet<_> = members
        .iter()
        .filter_map(|row| row.agent_id.map(|agent| (row.space_id, agent)))
        .collect();
    let agents: Vec<_> = pairs
        .iter()
        .map(|(_, agent)| *agent)
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    let Some(agent) = agents.first() else {
        return Ok(BTreeMap::new());
    };
    let spaces = member_spaces(&members);
    let in_scope = |space, agent| pairs.contains(&(space, agent));
    let locked = (person.id, &[][..], &[][..]);
    lock_sponsor_work(write, (&spaces, &agents), &[], locked, in_scope).await?;
    let rows = departure_rows_in_spaces(
        (transaction, reason_limit),
        &agents,
        DepartureSpaces::Selected(&spaces),
        (members, AgentMembershipEffect::Keep),
        in_scope,
    )
    .await?;
    let reasons = space_names
        .iter()
        .map(|(&id, &name)| {
            (
                id,
                agent_work_reason(&person.name, Some(name), reason_limit),
            )
        })
        .collect();
    let input = AgentDepartureInput {
        agent_id: agent.to_string(),
        space_id: None,
        cause: "sponsor_role_changed".into(),
        reason: agent_work_reason(&person.name, None, reason_limit),
        actor_id: write.caller().map(|caller| caller.person_id.clone()),
        now: super::time::now_millis()?,
        membership: AgentMembershipEffect::Keep,
    };
    let effects =
        apply_departure_with_reasons(write, tenant, &input, rows, (&reasons, None)).await?;
    departure_transitions_by_space(effects)
}

fn departure_transitions_by_space(
    effects: AgentDeparture,
) -> anyhow::Result<BTreeMap<Uuid, Vec<WorkTransition>>> {
    let mut by_space = BTreeMap::<_, Vec<_>>::new();
    for transition in effects.work_transitions {
        let space = transition
            .refs
            .space_id
            .ok_or_else(|| anyhow::anyhow!("sponsored work transition is missing its space"))?;
        by_space.entry(space).or_default().push(transition);
    }
    Ok(by_space)
}

async fn sponsored_members(
    transaction: &DatabaseTransaction,
    tenant: &str,
    person: &str,
    space: Option<Uuid>,
) -> Result<Vec<member::Model>, AgentMembershipError> {
    let spaces = DepartureSpaces::Tenant(require_stored_id(tenant)?, space);
    Ok(MemberRepository::builder()
        .connection(transaction)
        .build()
        .current_agents(spaces, None, Some(require_stored_id(person)?))
        .await?)
}

fn member_spaces(members: &[member::Model]) -> Vec<Uuid> {
    members
        .iter()
        .map(|row| row.space_id)
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect()
}

async fn locked_sponsored_rows(
    write: &Write<'_>,
    tenant: &str,
    person: &str,
    scope: (Option<Uuid>, AgentMembershipEffect),
    held: Option<&BTreeSet<Uuid>>,
) -> anyhow::Result<DepartureRows> {
    let transaction = write.transaction();
    let discovered = sponsored_members(transaction, tenant, person, scope.0).await?;
    if held.is_none() {
        MemberRepository::builder()
            .connection(transaction)
            .build()
            .lock_spaces(&member_spaces(&discovered))
            .await?;
    }
    let members = sponsored_members(transaction, tenant, person, scope.0).await?;
    let spaces = member_spaces(&members);
    let agents = members
        .iter()
        .filter_map(|row| row.agent_id)
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect::<Vec<_>>();
    let member_ids = members
        .iter()
        .filter(|_| scope.1 == AgentMembershipEffect::Remove)
        .map(|row| row.id)
        .collect::<Vec<_>>();
    lock_sponsor_work(
        write,
        (&spaces, &agents),
        &member_ids,
        (require_stored_id(person)?, &[][..], &[]),
        |_, _| true,
    )
    .await?;
    let mut rows = departure_rows_for(
        transaction,
        tenant,
        &agents,
        scope,
        write.state().settings().core.texts.reason,
    )
    .await?;
    if let Some(locked) = held {
        rows.retain_locked(locked);
    }
    Ok(rows)
}

fn member_departure_reason(
    (name, place, actor): (&str, &str, Option<&str>),
    left: bool,
    limit: usize,
) -> StoredReason {
    if left {
        let rule = " left ";
        let rest = limit.saturating_sub(rule.len());
        let place = bounded_reason_name(place, rest / 2);
        let name = bounded_reason_name(name, rest.saturating_sub(place.chars().count()));
        return StoredReason::coded(
            "work_end.member_left",
            message!(
                messages,
                "work-end-member-left",
                name = MessageValue::Text(name),
                place = MessageValue::Text(place)
            ),
        );
    }
    let Some(actor) = actor else {
        let rule = " was removed from ";
        let rest = limit.saturating_sub(rule.len());
        let place = bounded_reason_name(place, rest / 2);
        let name = bounded_reason_name(name, rest.saturating_sub(place.chars().count()));
        return StoredReason::coded(
            "work_end.member_removed",
            message!(
                messages,
                "work-end-member-removed",
                name = MessageValue::Text(name),
                place = MessageValue::Text(place)
            ),
        );
    };
    let rule = " was removed from  by ";
    let rest = limit.saturating_sub(rule.len());
    let share = rest / 3;
    let place = bounded_reason_name(place, share);
    let actor = bounded_reason_name(actor, share);
    let used = place.chars().count() + actor.chars().count();
    let name = bounded_reason_name(name, rest.saturating_sub(used));
    StoredReason::coded(
        "work_end.member_removed_by",
        message!(
            messages,
            "work-end-member-removed-by",
            name = MessageValue::Text(name),
            place = MessageValue::Text(place),
            actor = MessageValue::Text(actor)
        ),
    )
}

async fn departure_place(
    transaction: &DatabaseTransaction,
    tenant: &str,
    space: Option<Uuid>,
) -> Result<String, AgentMembershipError> {
    if space.is_some() {
        return SpaceRepository::builder()
            .connection(transaction)
            .build()
            .in_tenant(tenant)
            .await?
            .into_iter()
            .find(|row| Some(row.id) == space)
            .map(|row| row.name)
            .ok_or(AgentMembershipError::NotFound);
    }
    let found = crate::tenants_by_id(transaction, &[tenant.to_owned()])
        .await
        .map_err(anyhow::Error::from)?
        .remove(tenant)
        .ok_or(AgentMembershipError::NotFound)?;
    Ok(found.name)
}

async fn sponsored_work_reason(
    transaction: &DatabaseTransaction,
    tenant: &str,
    person: &str,
    (actor, space, cause): (Option<&str>, Option<Uuid>, &str),
    limit: usize,
) -> Result<StoredReason, AgentMembershipError> {
    let known = matches!(
        cause,
        "sponsor_role_changed"
            | "sponsor_left"
            | "sponsor_removed"
            | "person_left"
            | "person_removed"
    );
    if !known {
        return Ok(agent_work_reason("Lorebay", None, limit));
    }
    let people = PersonRepository::builder().connection(transaction).build();
    let subject = people
        .by_id(tenant, person)
        .await?
        .ok_or(AgentMembershipError::NotFound)?;
    let place = departure_place(transaction, tenant, space).await?;
    if cause == "sponsor_role_changed" {
        return Ok(agent_work_reason(&subject.name, Some(&place), limit));
    }
    let left = matches!(cause, "sponsor_left" | "person_left");
    let actor = match actor.filter(|_| !left) {
        Some(id) => people.by_id(tenant, id).await?.map(|row| row.name),
        None => None,
    };
    Ok(member_departure_reason(
        (&subject.name, &place, actor.as_deref()),
        left,
        limit,
    ))
}

/// Reads complete scoped effects in an existing transaction without changing work.
///
/// `Keep` preserves pending joins for Viewer changes. `Remove` includes active
/// and pending memberships and their join requests. The Host authorizes the
/// cause and scope before calling this function or [`end_sponsored_agent_work`].
pub async fn preview_sponsored_agent_departure(
    transaction: &DatabaseTransaction,
    tenant: &str,
    person: &str,
    scope: (Option<Uuid>, AgentMembershipEffect),
    catalogs: &lorebay_messages::Catalogs,
) -> Result<AgentDeparture, AgentMembershipError> {
    let agents = sponsored_members(transaction, tenant, person, scope.0)
        .await?
        .into_iter()
        .filter_map(|row| row.agent_id)
        .collect::<BTreeSet<_>>();
    let rows = departure_rows_for(
        transaction,
        tenant,
        &agents.into_iter().collect::<Vec<_>>(),
        scope,
        usize::MAX,
    )
    .await?;
    let now = super::request_decide::live_database_now(transaction).await?;
    rows.effective_counts(transaction, now, catalogs).await
}

pub async fn remove_agent(
    state: &LibraryState,
    caller: &Caller,
    space: &str,
    agent: &str,
    confirm: bool,
) -> Result<AgentRemoval, AgentMembershipError> {
    remove_agent_for_sponsor(
        state,
        caller,
        space,
        RemoveAgentInput::builder()
            .agent(agent)
            .confirm(confirm)
            .build(),
    )
    .await
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct RemoveAgentInput {
    pub agent: String,
    #[builder(default = None)]
    pub sponsor: Option<String>,
    pub confirm: bool,
}

enum RemoveAgentStep {
    Failed(AgentMembershipError),
    RefreshRole(Option<OrgRole>),
    Repeated,
}

impl From<anyhow::Error> for RemoveAgentStep {
    fn from(error: anyhow::Error) -> Self {
        Self::Failed(error.into())
    }
}

impl From<DbErr> for RemoveAgentStep {
    fn from(error: DbErr) -> Self {
        Self::Failed(error.into())
    }
}

impl From<CallerError> for RemoveAgentStep {
    fn from(error: CallerError) -> Self {
        Self::Failed(AgentMembershipError::Caller(error))
    }
}

impl From<SpaceAccessError> for RemoveAgentStep {
    fn from(error: SpaceAccessError) -> Self {
        Self::Failed(AgentMembershipError::Space(error))
    }
}

impl From<AgentMembershipError> for RemoveAgentStep {
    fn from(error: AgentMembershipError) -> Self {
        Self::Failed(error)
    }
}

/// Removes a sponsored agent from a space; removing another sponsor's agent requires `manage_agents`.
pub async fn remove_agent_for_sponsor(
    state: &LibraryState,
    caller: &Caller,
    space: &str,
    input: RemoveAgentInput,
) -> Result<AgentRemoval, AgentMembershipError> {
    remove_agent_for_sponsor_keyed(state, caller, space, input, None).await
}

pub async fn remove_agent_for_sponsor_keyed(
    state: &LibraryState,
    caller: &Caller,
    space: &str,
    input: RemoveAgentInput,
    keyed: Option<&KeyedWrite>,
) -> Result<AgentRemoval, AgentMembershipError> {
    // Reruns wrap the role refresh, so a refresh never restarts the count of stale attempts.
    crate::retry_stale_plan(
        state.settings().core.write_tries,
        || remove_agent_with_refreshed_role(state, caller, space, &input, keyed),
        |error| {
            matches!(
                error,
                AgentMembershipError::Space(SpaceAccessError::StalePlan)
            )
        },
    )
    .await
}

async fn remove_agent_with_refreshed_role(
    state: &LibraryState,
    caller: &Caller,
    space: &str,
    input: &RemoveAgentInput,
    keyed: Option<&KeyedWrite>,
) -> Result<AgentRemoval, AgentMembershipError> {
    let mut current_caller = caller.clone();
    loop {
        match try_remove_agent_for_sponsor(state, &current_caller, space, input, keyed).await {
            Ok(removal) => return Ok(removal),
            Err(RemoveAgentStep::Repeated) => {
                return replay_agent_removal(state, &current_caller, space, input).await;
            }
            Err(RemoveAgentStep::RefreshRole(role)) => current_caller.org_role = role,
            Err(RemoveAgentStep::Failed(error)) => return Err(error),
        }
    }
}

async fn try_remove_agent_for_sponsor(
    state: &LibraryState,
    caller: &Caller,
    space: &str,
    input: &RemoveAgentInput,
    keyed: Option<&KeyedWrite>,
) -> Result<AgentRemoval, RemoveAgentStep> {
    state
        .run_write(async |write| {
            let run = match keyed {
                Some(keyed) => match claim_write(write.transaction(), keyed)
                    .await
                    .map_err(AgentMembershipError::from)?
                {
                    Claim::Fresh(run) => Some(run),
                    Claim::Recorded(_) => return Err(RemoveAgentStep::Repeated),
                },
                None => None,
            };
            let result = remove_agent_in(write, caller, space, input).await?;
            if let Some(run) = run {
                run.record(
                    write.transaction(),
                    &RecordedOutcome::builder()
                        .status(200_u16)
                        .result_ids([
                            require_stored_id(&result.space.id)?,
                            require_stored_id(&result.agent.id)?,
                        ])
                        .build(),
                )
                .await
                .map_err(AgentMembershipError::from)?;
            }
            Ok(result)
        })
        .await
}

async fn remove_agent_in(
    write: &mut Write<'_>,
    caller: &Caller,
    space: &str,
    input: &RemoveAgentInput,
) -> Result<AgentRemoval, RemoveAgentStep> {
    let agent = input.agent.as_str();
    let confirm = input.confirm;
    write
        .begin_operation(
            caller,
            WriteOperation::RemoveAgent,
            CallTarget::Space(space),
        )
        .await??;
    caller.person()?;
    let (space, member) =
        locked_removal_target(write, caller, space, agent, input.sponsor.as_deref()).await?;
    let departure = removal_input(
        write.transaction(),
        caller,
        &member
            .agent_id
            .ok_or(AgentMembershipError::NotFound)?
            .to_string(),
        &space.id,
        write.state().settings().core.texts.reason,
    )
    .await?;
    let effects = if confirm && matches!(member.state.as_str(), "active" | "pending") {
        apply_agent_removal(write, caller, &member, &departure).await?
    } else {
        write.finish_without_record();
        preview_agent_departure(
            write.transaction(),
            &caller.tenant_id,
            &departure,
            &write.state().settings().catalogs,
        )
        .await?
    };
    Ok(AgentRemoval {
        outcome: if confirm { "done" } else { "preview" }.into(),
        agent: AgentIdentity {
            id: agent.into(),
            name: member.agent_name.ok_or(AgentMembershipError::NotFound)?,
        },
        space,
        effects,
    })
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct DepartureRows {
    cascaded: BTreeMap<Uuid, StoredReason>,
    members: Vec<member::Model>,
    tasks: Vec<space_task::Model>,
    requests: Vec<space_person_request::Model>,
    host_joins: Vec<space_person_request::Model>,
    pursuits: Vec<space_goal_pursuit::Model>,
    pursued_goals: Vec<space_goal::Model>,
}

pub(super) struct SpaceDeparture {
    space: Uuid,
    rows: DepartureRows,
    holds: BTreeMap<Uuid, space_request_hold::Model>,
}

impl SpaceDeparture {
    pub async fn read(
        transaction: &DatabaseTransaction,
        space: Uuid,
        reason_limit: usize,
    ) -> Result<Self, AgentMembershipError> {
        let members = MemberRepository::builder()
            .connection(transaction)
            .build()
            .current_agents_in_spaces(&[space], None, None)
            .await?;
        let agents: Vec<_> = members.iter().filter_map(|row| row.agent_id).collect();
        let member_ids: Vec<_> = members.iter().map(|row| row.id).collect();
        let tasks = TaskRepository::builder()
            .connection(transaction)
            .build()
            .open_for_agents(&agents, &[space])
            .await?;
        let (tasks, cascaded) = cascade_departure_tasks(
            transaction,
            tasks,
            &agents,
            |id, _| id == space,
            reason_limit,
        )
        .await?;
        let scope = (DepartureSpaces::Selected(&[space]), agents.as_slice());
        let pursuits = current_pursuits(transaction, scope, |_, _| true).await?;
        let pursued_goals = goals_of(transaction, &pursuits).await?;
        let (requests, host_joins): (Vec<_>, Vec<_>) = PersonRequestRepository::builder()
            .connection(transaction)
            .build()
            .pending_for_archive(space, &member_ids)
            .await?
            .into_iter()
            .partition(|request| request.space_id.is_some());
        let ids = requests.iter().map(|row| row.id).collect::<Vec<_>>();
        let holds = RequestHoldRepository::builder()
            .connection(transaction)
            .build()
            .active_for_requests(&ids)
            .await?;
        Ok(Self {
            space,
            rows: DepartureRows {
                cascaded,
                members,
                tasks,
                requests,
                host_joins,
                pursuits,
                pursued_goals,
            },
            holds,
        })
    }

    /// An approval read before it archives is answered by the click, not withdrawn by it.
    pub fn leave_out(&mut self, approval: Uuid) {
        self.rows.requests.retain(|row| row.id != approval);
    }

    pub async fn lock(
        &mut self,
        tx: &DatabaseTransaction,
        reason_limit: usize,
    ) -> Result<(), DbErr> {
        MemberRepository::builder()
            .connection(tx)
            .build()
            .lock_ids(
                &self
                    .rows
                    .members
                    .iter()
                    .map(|row| row.id)
                    .collect::<Vec<_>>(),
            )
            .await?;
        let pursuits = &self.rows.pursuits;
        let requests = &self.rows.requests;
        let goals = lock_departure_goals(tx, &self.rows.tasks, pursuits, requests, &[]).await?;
        let goal_reasons = goal_cancel_reasons(tx, &self.rows.tasks, &goals, reason_limit).await?;
        for task in &self.rows.tasks {
            if task.planner_person_id.is_some()
                && !self.rows.cascaded.contains_key(&task.id)
                && let Some(reason) = task.goal_id.and_then(|id| goal_reasons.get(&id))
            {
                self.rows.cascaded.insert(task.id, reason.clone());
            }
        }
        let tasks: BTreeSet<_> = self
            .rows
            .tasks
            .iter()
            .map(|row| row.id)
            .chain(self.rows.requests.iter().filter_map(|row| row.from_task_id))
            .collect();
        TaskRepository::builder()
            .connection(tx)
            .build()
            .lock_ids(&tasks.into_iter().collect::<Vec<_>>())
            .await?;
        let requests: Vec<_> = self
            .rows
            .requests
            .iter()
            .chain(&self.rows.host_joins)
            .map(|row| row.id)
            .collect();
        lock_held_void_entries(tx, &requests).await?;
        PersonRequestRepository::builder()
            .connection(tx)
            .build()
            .locked_ids(&requests)
            .await?;
        SpaceRepository::builder()
            .connection(tx)
            .build()
            .lock_by_id(&self.space.to_string())
            .await?;
        Ok(())
    }

    pub async fn preview(
        &self,
        write: &Write<'_>,
        caller: &Caller,
        space: Uuid,
    ) -> anyhow::Result<ArchivePreview> {
        let now = write.pick_now().await?;
        let counts = self.rows.counts(&write.state().settings().catalogs);
        let mut requests = self
            .rows
            .requests
            .iter()
            .filter(|row| row.status == "pending")
            .count() as u64;
        let picks: BTreeMap<_, _> = RequestHoldRepository::builder()
            .connection(write.transaction())
            .build()
            .resolve(self.holds.values().cloned().collect(), now)
            .await?
            .into_iter()
            .map(|pick| (pick.hold.request_id, pick))
            .collect();
        for row in &self.rows.requests {
            if let Some(pick) = picks.get(&row.id)
                && (pick.hold.kind == "not_me"
                    || super::request_decide::can_settle_hold_now(write, row, pick)
                        .await?
                        .is_some())
            {
                // A due pick has answered its request; every held Not me ends with it withdrawn.
                match (pick.hold.kind.as_str(), row.status.as_str()) {
                    ("pick", "pending") => requests -= 1,
                    ("not_me", "resolved") => requests += 1,
                    _ => {}
                }
            }
        }
        let mut agents = self
            .rows
            .members
            .iter()
            .filter_map(|row| {
                Some(ArchivedAgent {
                    id: row.agent_id?.to_string(),
                    name: row.agent_name.clone().unwrap_or_default(),
                })
            })
            .collect::<Vec<_>>();
        agents.sort_by(|a, b| (&a.name, &a.id).cmp(&(&b.name, &b.id)));
        let (goals_frozen, goals) = archive_goals(write, caller, space).await?;
        Ok(ArchivePreview {
            agents_disconnected: self.rows.members.len() as u64,
            tasks_canceled: counts.working_tasks,
            planned_tasks_returned: counts.planned_assignments,
            requests_withdrawn: requests,
            goals_frozen,
            agents,
            goals,
            confirmation: String::new(),
        })
    }

    pub async fn end(
        mut self,
        write: &mut Write<'_>,
        caller: &Caller,
        now: DateTime<Utc>,
        space_name: &str,
    ) -> anyhow::Result<AgentDeparture> {
        // Every hold ends before a task reconciles, which would settle a sibling still read here.
        let accounts = match self.rows.requests.first() {
            Some(first) => pick_holder_accounts(write, first.tenant_id, &self.holds).await?,
            None => HashMap::new(),
        };
        let mut held = Vec::new();
        for (row, hold) in holds_by_deadline(&mut self.rows.requests, &mut self.holds) {
            settle_or_take_back_hold_with(
                write,
                row,
                (now, HoldAction::Freeze),
                (hold, Some(&accounts)),
            )
            .await?;
            held.push(row.id);
        }
        for row in self
            .rows
            .requests
            .iter()
            .filter(|row| held.contains(&row.id))
        {
            super::task_leases::reconcile_request(write, row).await?;
        }
        let waited = self.rows.goal_ids(write.transaction()).await?;
        self.rows.requests.retain(|row| row.status == "pending");
        let input = AgentDepartureInput {
            agent_id: String::new(),
            space_id: Some(self.space.to_string()),
            cause: "space_archived".into(),
            reason: agent_work_reason("Lorebay", None, write.state().settings().core.texts.reason),
            actor_id: Some(caller.person_id.clone()),
            now: now.timestamp_millis(),
            membership: AgentMembershipEffect::Remove,
        };
        let rows = self.rows;
        let archived = StoredReason::coded(
            SPACE_ARCHIVED_REASON,
            message!(
                messages,
                "work-end-space-archived",
                space = MessageValue::Text(space_name.to_owned())
            ),
        );
        let departure = apply_departure_with_reasons(
            write,
            &caller.tenant_id,
            &input,
            rows,
            (&BTreeMap::new(), Some(&archived)),
        )
        .await?;
        wake_health(write, &waited, now).await?;
        Ok(departure)
    }
}

impl DepartureRows {
    fn work_spaces(&self) -> BTreeSet<Uuid> {
        self.members
            .iter()
            .map(|row| row.space_id)
            .chain(self.tasks.iter().map(|row| row.space_id))
            .chain(self.requests.iter().filter_map(|row| row.space_id))
            .chain(self.pursuits.iter().map(|row| row.space_id))
            .collect()
    }

    fn retain_locked(&mut self, locked: &BTreeSet<Uuid>) {
        self.requests.retain(|row| {
            row.from_task_id
                .is_some_and(|id| self.tasks.iter().any(|task| task.id == id))
                || row.kind == "agent_join"
                || row.space_id.is_some_and(|id| locked.contains(&id))
        });
    }

    async fn open_work_spaces(&self, write: &Write<'_>) -> Result<(), SpaceAccessError> {
        let spaces = self.work_spaces();
        super::space_state::open_spaces(
            write,
            &spaces.into_iter().collect::<Vec<_>>(),
            SpaceEntry::Other,
        )
        .await
    }

    fn returns(&self, task: &space_task::Model) -> bool {
        task.planner_person_id.is_some() && !self.cascaded.contains_key(&task.id)
    }

    fn transitions(&self, cause: &str) -> Vec<WorkTransition> {
        let tasks = self
            .tasks
            .iter()
            .map(|row| task_transition(row, self.returns(row), cause))
            .collect::<Vec<_>>();
        let task_refs = tasks
            .iter()
            .filter_map(|task| task.refs.record.as_ref().map(|record| (record.id, task)))
            .collect::<BTreeMap<_, _>>();
        let requests = self
            .requests
            .iter()
            .map(|row| Self::request_transition(row, cause, &task_refs))
            .collect::<Vec<_>>();
        tasks.into_iter().chain(requests).collect()
    }

    fn request_transition(
        row: &space_person_request::Model,
        cause: &str,
        tasks: &BTreeMap<Uuid, &WorkTransition>,
    ) -> WorkTransition {
        let mut transition = work_transition(
            crate::REQUEST_WITHDRAWN,
            object_refs("request", row.id, row.space_id),
            &row.number
                .map_or_else(String::new, |number| format_key(KeyKind::Request, number)),
            ("pending", "withdrawn"),
            cause,
        );
        transition.metadata = BTreeMap::from([
            (
                "kind".into(),
                serde_json::json!(super::person_request_list::request_wire_kind(row)),
            ),
            ("blocking".into(), serde_json::json!(row.blocking)),
            ("waits_on_before".into(), serde_json::json!(row.waits_on)),
            ("waits_on_after".into(), Value::Null),
            (
                "asker".into(),
                serde_json::json!(row.requester_agent_id.is_none().then_some(row.requested_by)),
            ),
            (
                "asker_agent".into(),
                serde_json::json!(row.requester_agent_id),
            ),
            (
                "asker_sponsor".into(),
                serde_json::json!(row.requester_agent_id.map(|_| row.requested_by)),
            ),
        ]);
        if cause == "space_archived" {
            transition
                .metadata
                .insert("recipients".into(), serde_json::json!([row.requested_by]));
        }
        if let Some(task) = row.from_task_id.and_then(|id| tasks.get(&id)) {
            transition.refs.outermost = task.refs.record.clone();
            transition.fact_names = task.fact_names.clone();
        }
        transition
    }

    pub(crate) async fn effective_counts(
        &self,
        transaction: &DatabaseTransaction,
        now: DateTime<Utc>,
        catalogs: &lorebay_messages::Catalogs,
    ) -> Result<AgentDeparture, AgentMembershipError> {
        let reopened =
            super::goals::reopened_gates_for_rows(transaction, &self.requests, now).await?;
        let pending = PersonRequestRepository::builder()
            .connection(transaction)
            .build()
            .pending_ids_at(
                &self.requests.iter().map(|row| row.id).collect::<Vec<_>>(),
                now,
                &reopened,
            )
            .await?
            .into_iter()
            .map(|(id, _)| id)
            .collect::<BTreeSet<_>>();
        Ok(self.counts_for_requests(Some(&pending), catalogs))
    }

    fn counts(&self, catalogs: &lorebay_messages::Catalogs) -> AgentDeparture {
        self.counts_for_requests(None, catalogs)
    }

    fn counts_for_requests(
        &self,
        pending: Option<&BTreeSet<Uuid>>,
        catalogs: &lorebay_messages::Catalogs,
    ) -> AgentDeparture {
        let sponsors = self
            .members
            .iter()
            .map(|row| row.account_id)
            .collect::<BTreeSet<_>>();
        AgentDeparture {
            removal_task_keys: self
                .tasks
                .iter()
                .filter(|row| !self.returns(row) && sponsors.contains(&task_sponsor(row)))
                .map(task_departure_key)
                .collect(),
            spaces: self
                .members
                .iter()
                .map(|row| row.space_id)
                .collect::<BTreeSet<_>>()
                .len() as u64,
            canceled_task_keys: self
                .tasks
                .iter()
                .filter(|row| !self.returns(row))
                .map(task_departure_key)
                .collect(),
            returned_task_keys: self
                .tasks
                .iter()
                .filter(|row| self.returns(row))
                .map(task_departure_key)
                .collect(),
            withdrawn_request_keys: self
                .requests
                .iter()
                .filter(|row| pending.is_none_or(|ids| ids.contains(&row.id)))
                .filter_map(|row| request_departure_key(row, catalogs))
                .collect(),
            released_goal_keys: self.pursued_goals.iter().map(goal_departure_key).collect(),
            ..AgentDeparture::default()
        }
        .counted()
    }
}

fn task_departure_key(row: &space_task::Model) -> AgentDepartureKey {
    departure_key(row.id, row.space_id, KeyKind::Task, row.number, &row.title)
}

fn request_departure_key(
    row: &space_person_request::Model,
    catalogs: &lorebay_messages::Catalogs,
) -> Option<AgentDepartureKey> {
    row.space_id.zip(row.number).map(|(space, number)| {
        let title = request_row_words(row, catalogs).unwrap_or_default();
        departure_key(row.id, space, KeyKind::Request, number, &title)
    })
}

fn goal_departure_key(goal: &space_goal::Model) -> AgentDepartureKey {
    departure_key(
        goal.id,
        goal.space_id,
        KeyKind::Goal,
        goal.number,
        &goal.title,
    )
}

async fn locked_departure_rows(
    transaction: &DatabaseTransaction,
    tenant: &str,
    input: &AgentDepartureInput,
    reason_limit: usize,
) -> Result<DepartureRows, AgentMembershipError> {
    let discovered = departure_rows(transaction, tenant, input, reason_limit).await?;
    let locked = discovered.work_spaces();
    MemberRepository::builder()
        .connection(transaction)
        .build()
        .lock_spaces(&locked.iter().copied().collect::<Vec<_>>())
        .await?;
    let after_members = departure_rows(transaction, tenant, input, reason_limit).await?;
    let DepartureRows {
        tasks,
        pursuits,
        requests,
        ..
    } = &after_members;
    lock_departure_goals(transaction, tasks, pursuits, requests, &[]).await?;
    let task_ids: BTreeSet<_> = after_members
        .tasks
        .iter()
        .map(|row| row.id)
        .chain(
            after_members
                .requests
                .iter()
                .filter_map(|row| row.from_task_id),
        )
        .collect();
    TaskRepository::builder()
        .connection(transaction)
        .build()
        .lock_ids(&task_ids.into_iter().collect::<Vec<_>>())
        .await?;
    let mut after_tasks = departure_rows(transaction, tenant, input, reason_limit).await?;
    after_tasks.retain_locked(&locked);
    let ids: Vec<_> = after_tasks
        .requests
        .iter()
        .chain(&after_tasks.host_joins)
        .map(|row| row.id)
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    lock_held_void_entries(transaction, &ids).await?;
    PersonRequestRepository::builder()
        .connection(transaction)
        .build()
        .locked_ids(&ids)
        .await?;
    let mut rows = departure_rows(transaction, tenant, input, reason_limit).await?;
    rows.retain_locked(&locked);
    Ok(rows)
}

async fn queue_departure_upstream(
    write: &mut Write<'_>,
    tenant: &str,
    input: &AgentDepartureInput,
    canceled: &[Uuid],
) -> anyhow::Result<()> {
    if input.cause != "agent_disconnected" {
        return queue_upstream_canceled(write, tenant, canceled, &[]).await;
    }
    let repo = TaskRepository::builder()
        .connection(write.transaction())
        .build();
    let ids = repo.open_child_ids(canceled).await?;
    let held: Vec<_> = repo
        .by_ids(&ids)
        .await?
        .into_iter()
        .filter(|child| matches!(child.state.as_str(), "working" | "waiting"))
        .collect();
    queue_upstream_canceled(write, tenant, canceled, &held_child_recipients(&held)).await?;
    queue_held_parent_cancellations(
        write,
        require_stored_id(tenant)?,
        &held,
        stored_time(input.now)?,
    );
    Ok(())
}

async fn end_tasks(
    write: &mut Write<'_>,
    tenant: &str,
    rows: &DepartureRows,
    input: &AgentDepartureInput,
    (space_reasons, archive_reason): (&BTreeMap<Uuid, StoredReason>, Option<&StoredReason>),
) -> Result<Vec<Uuid>, AgentMembershipError> {
    let transaction = write.transaction();
    let now = stored_time(input.now)?;
    let mut model = space_task::ActiveModel {
        holder: Set(None),
        holding_sign_in_id: Set(None),
        holding_session_key: Set(None),
        claimed_at: Set(None),
        claim_lapses_at: Set(None),
        claim_lease_started_at: Set(None),
        claim_lapsed_at: Set(None),
        lapsed_holder: Set(None),
        quiet: Set(false),
        state_changed_by: Set(input.task_canceler()?),
        state_changed_agent_id: Set(None),
        state_changed_at: Set(now),
        last_activity_at: Set(now),
        state: Set("canceled".into()),
        ended_at: Set(Some(now)),
        ..Default::default()
    };
    let repo = TaskRepository::builder().connection(transaction).build();
    let mut returned = BTreeMap::<_, Vec<_>>::new();
    let mut canceled = BTreeMap::<_, Vec<_>>::new();
    let mut canceled_rows = Vec::new();
    for task in &rows.tasks {
        let reason = archive_reason
            .filter(|_| task.holder.is_some())
            .or_else(|| rows.cascaded.get(&task.id))
            .or_else(|| space_reasons.get(&task.space_id))
            .unwrap_or(&input.reason);
        let groups = if rows.returns(task) {
            &mut returned
        } else {
            let mut canceled_row = task.clone();
            canceled_row.state = "canceled".into();
            canceled_rows.push(canceled_row);
            &mut canceled
        };
        groups.entry(reason).or_default().push(task.id);
    }
    repo.end_departed_tasks(&canceled, model.clone(), false)
        .await?;
    record_goal_states(transaction, &canceled_rows, now).await?;
    model.state = Set("planned".into());
    model.ended_at = Set(None);
    repo.end_departed_tasks(&returned, model, true).await?;
    record_departure_flags(write, tenant, &rows.tasks, input.now).await?;
    Ok(canceled.into_values().flatten().collect())
}

fn queue_archive_cancellations(
    write: &mut Write<'_>,
    tenant: &str,
    rows: &DepartureRows,
    now: i64,
) -> Result<(), AgentMembershipError> {
    let tenant = require_stored_id(tenant)?;
    let at = stored_time(now)?;
    for task in rows.tasks.iter().filter(|task| !rows.returns(task)) {
        if let Some(agent) = task.holder {
            let arrival = NewArrival::archive_cancellation((task.space_id, agent), task.id, at);
            write.queue_arrival(tenant, arrival);
        }
    }
    Ok(())
}

fn queue_departure_cancellations(
    write: &mut Write<'_>,
    tenant: &str,
    rows: &DepartureRows,
    input: &AgentDepartureInput,
) -> Result<(), AgentMembershipError> {
    // A removed agent cannot read the space, so a row for it would only surface if it rejoined.
    if input.membership == AgentMembershipEffect::Remove {
        return Ok(());
    }
    let tenant = require_stored_id(tenant)?;
    let actor = input.task_canceler()?;
    let now = stored_time(input.now)?;
    let held = rows
        .tasks
        .iter()
        .filter(|task| !rows.returns(task) && task.holder.is_some());
    for task in held {
        let (Some(agent), session) = cancel_target(task) else {
            continue;
        };
        let arrival =
            NewArrival::cancellation((task.space_id, agent), task.id, actor, session, now);
        write.queue_arrival(tenant, arrival);
    }
    Ok(())
}

async fn queue_pursuer_departure_cancellations(
    write: &mut Write<'_>,
    tenant: &str,
    tasks: &[space_task::Model],
    canceled: &[Uuid],
    input: &AgentDepartureInput,
) -> Result<(), AgentMembershipError> {
    let canceled_set: HashSet<Uuid> = canceled.iter().copied().collect();
    let canceled_tasks: Vec<_> = tasks
        .iter()
        .filter(|task| canceled_set.contains(&task.id))
        .cloned()
        .collect();
    let pursuers = current_plan_pursuers(write.transaction(), &canceled_tasks).await?;
    if pursuers.is_empty() {
        return Ok(());
    }
    let tenant = require_stored_id(tenant)?;
    let actor = input.task_canceler()?;
    let now = stored_time(input.now)?;
    for task in &canceled_tasks {
        if let Some(pursuit) = pursuers.get(&task.id) {
            let arrival = NewArrival::cancellation(
                (task.space_id, pursuit.agent_id),
                task.id,
                actor,
                None,
                now,
            );
            write.queue_arrival(tenant, arrival);
        }
    }
    Ok(())
}

async fn record_departure_flags(
    write: &mut Write<'_>,
    tenant: &str,
    tasks: &[space_task::Model],
    now: i64,
) -> Result<(), AgentMembershipError> {
    let final_rows = TaskRepository::builder()
        .connection(write.transaction())
        .build()
        .by_ids(&tasks.iter().map(|row| row.id).collect::<Vec<_>>())
        .await?;
    let episodes = task_episodes(write.transaction(), tasks).await?;
    let empty = HoldEpisodes::default();
    let settings = write.task_settings();
    let (lapse, stalled_after) = (settings.lapse, settings.stalled_after);
    for row in final_rows {
        if let Some(before) = tasks.iter().find(|before| before.id == row.id) {
            let pause = episodes.get(&row.space_id).unwrap_or(&empty);
            let at = (now, stalled_after);
            let before = flags(before, at, pause, task_claim(before, now, pause, lapse)?);
            let after = flags(&row, at, pause, task_claim(&row, now, pause, lapse)?);
            record_flag_change(
                write,
                tenant,
                &row,
                (&before, &after),
                stored_time(now)?.to_utc(),
            )?;
        }
    }
    Ok(())
}

async fn departure_rows(
    transaction: &DatabaseTransaction,
    tenant: &str,
    input: &AgentDepartureInput,
    reason_limit: usize,
) -> Result<DepartureRows, AgentMembershipError> {
    departure_rows_for(
        transaction,
        tenant,
        &[require_stored_id(&input.agent_id)?],
        (
            input
                .space_id
                .as_deref()
                .map(require_stored_id)
                .transpose()?,
            input.membership,
        ),
        reason_limit,
    )
    .await
}

async fn departure_rows_for(
    transaction: &DatabaseTransaction,
    tenant: &str,
    agents: &[Uuid],
    (space, membership): (Option<Uuid>, AgentMembershipEffect),
    reason_limit: usize,
) -> Result<DepartureRows, AgentMembershipError> {
    let spaces = DepartureSpaces::Tenant(require_stored_id(tenant)?, space);
    let members = MemberRepository::builder()
        .connection(transaction)
        .build()
        .current_agents(spaces, Some(agents), None)
        .await?;
    departure_rows_in_spaces(
        (transaction, reason_limit),
        agents,
        spaces,
        (members, membership),
        |_, _| true,
    )
    .await
}

async fn departure_rows_in_spaces(
    (transaction, reason_limit): (&DatabaseTransaction, usize),
    agents: &[Uuid],
    spaces: DepartureSpaces<'_>,
    (members, membership): (Vec<member::Model>, AgentMembershipEffect),
    in_scope: impl Fn(Uuid, Uuid) -> bool + Copy,
) -> Result<DepartureRows, AgentMembershipError> {
    let (tasks, cascaded) =
        departure_tasks(transaction, (spaces, agents), in_scope, reason_limit).await?;
    let member_ids = if membership == AgentMembershipEffect::Remove {
        members.iter().map(|row| row.id).collect::<Vec<_>>()
    } else {
        Vec::new()
    };
    let all_requests =
        departure_requests(transaction, &tasks, &member_ids, (spaces, agents), in_scope).await?;
    let (requests, host_joins): (Vec<_>, Vec<_>) = all_requests
        .into_iter()
        .partition(|row| row.space_id.is_some());
    let pursuits = current_pursuits(transaction, (spaces, agents), in_scope).await?;
    let pursued_goals = goals_of(transaction, &pursuits).await?;
    Ok(DepartureRows {
        cascaded,
        members,
        tasks,
        requests,
        host_joins,
        pursuits,
        pursued_goals,
    })
}

async fn departure_tasks(
    transaction: &DatabaseTransaction,
    (spaces, agents): (DepartureSpaces<'_>, &[Uuid]),
    in_scope: impl Fn(Uuid, Uuid) -> bool,
    reason_limit: usize,
) -> Result<(Vec<space_task::Model>, BTreeMap<Uuid, StoredReason>), AgentMembershipError> {
    let mut tasks = TaskRepository::builder()
        .connection(transaction)
        .build()
        .open_agent_work(agents, spaces)
        .await?;
    tasks.retain(|row| {
        row.holder
            .is_some_and(|agent| in_scope(row.space_id, agent))
    });
    cascade_departure_tasks(transaction, tasks, agents, in_scope, reason_limit).await
}

async fn departure_requests(
    transaction: &DatabaseTransaction,
    tasks: &[space_task::Model],
    member_ids: &[Uuid],
    (spaces, agents): (DepartureSpaces<'_>, &[Uuid]),
    in_scope: impl Fn(Uuid, Uuid) -> bool,
) -> Result<Vec<space_person_request::Model>, DbErr> {
    let mut requests = PersonRequestRepository::builder()
        .connection(transaction)
        .build()
        .pending_for_departure(
            &tasks.iter().map(|task| task.id).collect::<Vec<_>>(),
            member_ids,
            agents,
            spaces,
        )
        .await?;
    // Resolved offers close on Not me instead of reopening, so departure never takes their hold back.
    requests.retain(|row| {
        if row.take_option_id.is_some() && row.status == "resolved" {
            return false;
        }
        row.from_task_id
            .is_some_and(|id| tasks.iter().any(|task| task.id == id))
            || row.kind == "agent_join"
            || row.space_id.is_none()
            || (row.take_option_id.is_none()
                && row
                    .space_id
                    .zip(row.requester_agent_id)
                    .is_some_and(|(space, agent)| in_scope(space, agent)))
    });
    Ok(requests)
}

async fn current_pursuits(
    transaction: &DatabaseTransaction,
    (spaces, agents): (DepartureSpaces<'_>, &[Uuid]),
    in_scope: impl Fn(Uuid, Uuid) -> bool,
) -> Result<Vec<space_goal_pursuit::Model>, DbErr> {
    let mut pursuits = GoalPursuitRepository::builder()
        .connection(transaction)
        .build()
        .current_for_agents(spaces, agents)
        .await?;
    pursuits.retain(|row| in_scope(row.space_id, row.agent_id));
    Ok(pursuits)
}

async fn goals_of(
    transaction: &DatabaseTransaction,
    pursuits: &[space_goal_pursuit::Model],
) -> Result<Vec<space_goal::Model>, DbErr> {
    GoalRepository::builder()
        .connection(transaction)
        .build()
        .by_ids(&pursuits.iter().map(|row| row.goal_id).collect::<Vec<_>>())
        .await
}

/// Makes these goals' health due, so a restored space derives it for goals that no longer wait.
async fn wake_health(write: &Write<'_>, goals: &[Uuid], now: DateTime<Utc>) -> Result<(), DbErr> {
    if goals.is_empty() {
        return Ok(());
    }
    let due = space_goal::ActiveModel {
        health_due_at: Set(Some(now.fixed_offset())),
        ..Default::default()
    };
    GoalRepository::builder()
        .connection(write.transaction())
        .build()
        .update_revisions(goals, due)
        .await
}

/// Locks every affected goal in one ID-ordered pass.
async fn lock_departure_goals(
    transaction: &DatabaseTransaction,
    tasks: &[space_task::Model],
    pursuits: &[space_goal_pursuit::Model],
    requests: &[space_person_request::Model],
    owned: &[Uuid],
) -> Result<Vec<space_goal::Model>, DbErr> {
    let goal_ids = departure_goal_ids(transaction, tasks, pursuits, requests, owned).await?;
    GoalRepository::builder()
        .connection(transaction)
        .build()
        .lock_by_ids(&goal_ids)
        .await
}

async fn dropped_goal_reasons(
    transaction: &DatabaseTransaction,
    tasks: &[space_task::Model],
    reason_limit: usize,
) -> Result<BTreeMap<Uuid, StoredReason>, DbErr> {
    let mut goal_ids = tasks
        .iter()
        .filter(|task| task.planner_person_id.is_some())
        .filter_map(|task| task.goal_id)
        .collect::<Vec<_>>();
    goal_ids.sort_unstable();
    goal_ids.dedup();
    let goals = GoalRepository::builder()
        .connection(transaction)
        .build()
        .by_ids(&goal_ids)
        .await?;
    goal_cancel_reasons(transaction, tasks, &goals, reason_limit).await
}

async fn goal_cancel_reasons(
    transaction: &DatabaseTransaction,
    tasks: &[space_task::Model],
    goals: &[space_goal::Model],
    reason_limit: usize,
) -> Result<BTreeMap<Uuid, StoredReason>, DbErr> {
    let mut reasons = BTreeMap::new();
    let Some(tenant) = tasks.first().map(|task| task.tenant_id.to_string()) else {
        return Ok(reasons);
    };
    let inactive: Vec<_> = goals.iter().filter(|goal| goal.state != "active").collect();
    if inactive.is_empty() {
        return Ok(reasons);
    }
    let dropper_ids: Vec<String> = inactive
        .iter()
        .filter_map(|goal| goal.finished_by_person_id)
        .collect::<BTreeSet<_>>()
        .into_iter()
        .map(|id| id.to_string())
        .collect();
    let names = if dropper_ids.is_empty() {
        HashMap::new()
    } else {
        super::people::people_names(transaction, &tenant, &dropper_ids).await?
    };
    for goal in inactive {
        if let Some(reason) = super::task_leases::inactive_goal_reason(goal, &names, reason_limit) {
            reasons.insert(goal.id, reason);
        }
    }
    Ok(reasons)
}

async fn cascade_departure_tasks(
    transaction: &DatabaseTransaction,
    mut tasks: Vec<space_task::Model>,
    agents: &[Uuid],
    in_scope: impl Fn(Uuid, Uuid) -> bool,
    reason_limit: usize,
) -> Result<(Vec<space_task::Model>, BTreeMap<Uuid, StoredReason>), AgentMembershipError> {
    let repository = TaskRepository::builder().connection(transaction).build();
    let goal_reasons = dropped_goal_reasons(transaction, &tasks, reason_limit).await?;
    let parent_ids = tasks
        .iter()
        .filter_map(|task| task.parent_id)
        .collect::<BTreeSet<_>>();
    let parents = repository
        .by_ids(&parent_ids.into_iter().collect::<Vec<_>>())
        .await?;
    let canceled_parents = parents
        .iter()
        .filter(|parent| parent.state == "canceled")
        .map(|parent| (parent.id, parent.number))
        .collect::<BTreeMap<_, _>>();
    let mut frontier = BTreeMap::new();
    let mut cascaded = BTreeMap::new();
    for task in &tasks {
        if task.planner_person_id.is_none() {
            frontier.insert(task.id, task.number);
        } else if let Some(number) = task.parent_id.and_then(|id| canceled_parents.get(&id)) {
            cascaded.insert(task.id, cascade_reason(*number));
            frontier.insert(task.id, task.number);
        } else if let Some(reason) = task.goal_id.and_then(|id| goal_reasons.get(&id)) {
            cascaded.insert(task.id, reason.clone());
            frontier.insert(task.id, task.number);
        }
    }
    let mut seen = frontier.keys().copied().collect::<BTreeSet<_>>();
    let mut known = tasks.iter().map(|task| task.id).collect::<BTreeSet<_>>();
    while !frontier.is_empty() {
        let children = repository
            .planned_children(&frontier.keys().copied().collect::<Vec<_>>(), agents)
            .await?;
        let mut next = BTreeMap::new();
        for child in children {
            if child.state != "planned"
                && !child
                    .holder
                    .is_some_and(|agent| in_scope(child.space_id, agent))
            {
                continue;
            }
            if !seen.insert(child.id) {
                continue;
            }
            if let Some(number) = child.parent_id.and_then(|id| frontier.get(&id)) {
                cascaded.insert(child.id, cascade_reason(*number));
            }
            next.insert(child.id, child.number);
            if known.insert(child.id) {
                tasks.push(child);
            }
        }
        frontier = next;
    }
    Ok((tasks, cascaded))
}

// `approved` is a request the same write resolves; locked later, it would break the ID order.
pub(crate) async fn lock_sponsor_work(
    write: &Write<'_>,
    (spaces, agents): (&[Uuid], &[Uuid]),
    member_ids: &[Uuid],
    (person, approved, owned): (Uuid, &[Uuid], &[Uuid]),
    in_scope: impl Fn(Uuid, Uuid) -> bool + Copy,
) -> anyhow::Result<()> {
    let transaction = write.transaction();
    let scope = DepartureSpaces::Selected(spaces);
    let (tasks, _) = departure_tasks(transaction, (scope, agents), in_scope, usize::MAX).await?;
    let (mut waiting, _) = pending_departure_requests(transaction, spaces, person).await?;
    let before_tasks =
        departure_requests(transaction, &tasks, member_ids, (scope, agents), in_scope).await?;
    let task_ids = tasks
        .iter()
        .map(|row| row.id)
        .chain(
            waiting
                .iter()
                .chain(&before_tasks)
                .filter_map(|row| row.from_task_id),
        )
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect::<Vec<_>>();
    let pursuits = current_pursuits(transaction, (scope, agents), in_scope).await?;
    waiting.extend(before_tasks);
    let goals = lock_departure_goals(transaction, &tasks, &pursuits, &waiting, owned).await?;
    if !write.time_is_fixed() {
        super::goals::hold_after_close(write, &goals.iter().map(|g| g.id).collect::<Vec<_>>())
            .await?;
    }
    TaskRepository::builder()
        .connection(transaction)
        .build()
        .lock_ids(&task_ids)
        .await?;
    let requests =
        departure_requests(transaction, &tasks, member_ids, (scope, agents), in_scope).await?;
    let ids: Vec<_> = requests
        .iter()
        .chain(&waiting)
        .map(|row| row.id)
        .chain(approved.iter().copied())
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    lock_held_void_entries(transaction, &ids).await?;
    PersonRequestRepository::builder()
        .connection(transaction)
        .build()
        .locked_ids(&ids)
        .await?;
    Ok(())
}

async fn locked_removal_target(
    write: &Write<'_>,
    caller: &Caller,
    space: &str,
    agent: &str,
    sponsor: Option<&str>,
) -> Result<(super::SpaceIdentity, member::Model), RemoveAgentStep> {
    if let Some(sponsor) = sponsor {
        return locked_sponsored_removal(write, caller, space, agent, sponsor).await;
    }
    let (locked, member) = lock_planned_removal(write, caller, space, agent).await?;
    let authorized = super::space_access::check_space(
        write.access(),
        caller,
        &locked.id.to_string(),
        super::space_access::READ_ROLES,
    )
    .await?;
    let member = member.ok_or(AgentMembershipError::NotFound)?;
    if member.account_id.to_string() != caller.person_id
        && !matches!(
            authorized.role,
            super::SpaceRole::Admin | super::SpaceRole::Owner
        )
    {
        return Err(AgentMembershipError::from(SpaceAccessError::PermissionRequired).into());
    }
    Ok((authorized.identity(write.handle()).await?, member))
}

// Judges nothing about the member, so a stale plan never surfaces as that member's 404 or 403.
async fn lock_planned_removal(
    write: &Write<'_>,
    caller: &Caller,
    space: &str,
    agent: &str,
) -> Result<(space::Model, Option<member::Model>), AgentMembershipError> {
    write
        .access()
        .handle()
        .check_live_tenant(&caller.tenant_id)
        .await
        .map_err(SpaceAccessError::from)?;
    let (space, _) = tenant_space(write.transaction(), caller, space).await?;
    let member = match stored_id(agent) {
        Some(agent) => {
            lock_agent_space_member(write.transaction(), &caller.tenant_id, space.id, agent).await?
        }
        None => None,
    };
    write.check_planned_space(space.id)?;
    Ok((space, member))
}

async fn lock_agent_space_member(
    transaction: &DatabaseTransaction,
    tenant_id: &str,
    space_id: Uuid,
    agent_id: Uuid,
) -> Result<Option<member::Model>, AgentMembershipError> {
    let repo = MemberRepository::builder().connection(transaction).build();
    let Some(preview) = repo.by_agent(space_id, agent_id).await? else {
        return Ok(None);
    };
    PersonRepository::builder()
        .connection(transaction)
        .build()
        .lock_by_id(tenant_id, &preview.account_id.to_string())
        .await?;
    repo.lock_space(&space_id.to_string()).await?;
    SpaceRepository::builder()
        .connection(transaction)
        .build()
        .lock_by_id(&space_id.to_string())
        .await?
        .ok_or(AgentMembershipError::NotFound)?;
    Ok(repo
        .by_agent(space_id, agent_id)
        .await?
        .filter(|row| row.account_id == preview.account_id))
}

async fn refresh_locked_caller(
    write: &Write<'_>,
    caller: &Caller,
) -> Result<Caller, AgentMembershipError> {
    write
        .state()
        .refresh_caller(write.transaction(), caller)
        .await
        .map_err(|error| match error.downcast::<CallerError>() {
            Ok(caller_error) => AgentMembershipError::Caller(caller_error),
            Err(error) => match error.downcast::<TenantError>() {
                Ok(tenant_error) => AgentMembershipError::Space(tenant_error.into()),
                Err(error) => AgentMembershipError::Internal(error),
            },
        })?
        .ok_or(AgentMembershipError::Space(
            SpaceAccessError::PermissionRequired,
        ))
}

async fn locked_sponsored_removal(
    write: &Write<'_>,
    caller: &Caller,
    space: &str,
    agent: &str,
    sponsor: &str,
) -> Result<(super::SpaceIdentity, member::Model), RemoveAgentStep> {
    // Refresh and lock the actor's org link before space_person/member/space locks.
    let fresh_caller = refresh_locked_caller(write, caller).await?;
    if fresh_caller.org_role != caller.org_role {
        return Err(RemoveAgentStep::RefreshRole(fresh_caller.org_role));
    }
    let (space, member) = lock_planned_removal(write, &fresh_caller, space, agent).await?;
    let member = member.ok_or(AgentMembershipError::NotFound)?;
    let person = crate::person_by_id(
        write.transaction(),
        &fresh_caller.tenant_id,
        &member.account_id.to_string(),
    )
    .await
    .map_err(anyhow::Error::from)?
    .ok_or(AgentMembershipError::NotFound)?;
    if !matches_sponsor(sponsor, &person) {
        return Err(AgentMembershipError::NotFound.into());
    }
    require_sponsored_removal_permission(write, &fresh_caller, &member, person.name, &space.name)
        .await?;
    let opened = super::space_state::open_spaces_for(
        write,
        &[space.id],
        crate::SpaceEntry::Other,
        Some(&fresh_caller),
    )
    .await;
    if matches!(&opened, Err(SpaceAccessError::Archived { .. }))
        && read_role(
            write.transaction(),
            fresh_caller.person_id(),
            &space.id.to_string(),
        )
        .await?
        .is_none()
    {
        return Err(SpaceAccessError::unnamed_archive().into());
    }
    opened?;
    Ok((
        removal_space_identity(write.handle(), &fresh_caller, space.id).await?,
        member,
    ))
}

fn matches_sponsor(sponsor: &str, person: &crate::Person) -> bool {
    match Reference::parse(sponsor) {
        Reference::Id(id) => person.id == id.to_string(),
        Reference::Name(name) if is_id_shaped(name) => false,
        Reference::Name(name) => person.username == name,
    }
}

async fn require_sponsored_removal_permission(
    write: &Write<'_>,
    caller: &Caller,
    member: &member::Model,
    sponsor: String,
    space: &str,
) -> Result<(), AgentMembershipError> {
    if write
        .state()
        .permissions(write.transaction(), caller)
        .await?
        .iter()
        .any(|permission| permission == "manage_agents")
    {
        return Ok(());
    }
    let sentence =
        sponsored_removal_words(write, caller, member, sponsor, space.to_owned()).await?;
    Err(CallerError::Refused(
        Refusal::builder()
            .kind(RefusalKind::Rule)
            .code("access.role_not_allowed")
            .sentence(sentence)
            .build(),
    )
    .into())
}

async fn sponsored_removal_words(
    write: &Write<'_>,
    caller: &Caller,
    member: &member::Model,
    sponsor: String,
    space: String,
) -> anyhow::Result<Message> {
    let tenant = crate::tenants_by_id(write.transaction(), from_ref(&caller.tenant_id))
        .await?
        .remove(&caller.tenant_id)
        .ok_or_else(|| anyhow::anyhow!("Missing removal tenant"))?;
    let id = member.space_id.to_string();
    let member_role = read_role(write.transaction(), caller.person_id(), &id).await?;
    let input = ServerWordsInput::builder()
        .agent(member.agent_name.clone().unwrap_or_default())
        .sponsor(sponsor)
        .tenant(namespace_name(caller.tenant_kind, tenant.name).name)
        .space(member_role.map(|_| space))
        .action("remove")
        .build();
    Ok(write
        .state()
        .settings()
        .server_words
        .render_message(PersonWordPlace::SponsorOnlyAgentControl, &input, || {
            sponsored_removal_message(&input)
        })
        .unwrap_or_default())
}

fn sponsored_removal_message(input: &ServerWordsInput) -> Message {
    let agent = MessageValue::Text(input.agent.clone());
    let sponsor = MessageValue::Text(input.sponsor.clone());
    match &input.space {
        Some(space) => message!(
            messages,
            "core-sponsor-only-agent-control-in-space",
            sponsor = sponsor,
            agent = agent,
            space = MessageValue::Text(space.clone()),
        ),
        None => message!(
            messages,
            "core-sponsor-only-agent-control",
            sponsor = sponsor,
            agent = agent
        ),
    }
}

async fn end_memberships(
    write: &Write<'_>,
    tenant: &str,
    input: &AgentDepartureInput,
    members: &[member::Model],
) -> Result<(), AgentMembershipError> {
    if input.membership == AgentMembershipEffect::Remove {
        let actor_name = if let Some(actor) = input.actor_id.as_deref() {
            crate::person_by_id(write.transaction(), tenant, actor)
                .await
                .map_err(anyhow::Error::from)?
                .map(|person| person.name)
        } else {
            None
        };
        let removed_cause = match input.cause.as_str() {
            "space_archived" => "space_archived",
            "sponsor_left" => "sponsor_left",
            "sponsor_removed" => "sponsor_removed",
            _ => "agent_removed",
        };
        let return_needs_ok =
            input.cause == "agent_removed" && input.space_id.is_some() && actor_name.is_some();
        MemberRepository::builder()
            .connection(write.transaction())
            .build()
            .end_agents_with_cause(
                &members.iter().map(|row| row.id).collect::<Vec<_>>(),
                (removed_cause, return_needs_ok),
                actor_name,
                input.now,
            )
            .await?;
        if matches!(
            input.cause.as_str(),
            "agent_removed" | "space_archived" | "sponsor_left" | "sponsor_removed"
        ) {
            super::agent_departure_notice::remember_departures(
                write.transaction(),
                tenant,
                input,
                members,
            )
            .await?;
        }
    }
    Ok(())
}

async fn replay_agent_removal(
    state: &LibraryState,
    caller: &Caller,
    space: &str,
    input: &RemoveAgentInput,
) -> Result<AgentRemoval, AgentMembershipError> {
    state
        .run_read(
            caller,
            WriteOperation::RemoveAgent,
            CallTarget::Space(space),
            async |handle| {
                caller.person()?;
                handle
                    .check_live_tenant(&caller.tenant_id)
                    .await
                    .map_err(SpaceAccessError::from)?;
                let (space, _) = tenant_space(handle.transaction(), caller, space).await?;
                let member = MemberRepository::builder()
                    .connection(handle.transaction())
                    .build()
                    .by_agent(space.id, require_stored_id(&input.agent)?)
                    .await?
                    .ok_or(AgentMembershipError::NotFound)?;
                authorize_removal_replay(
                    state,
                    handle,
                    caller,
                    (&space.id.to_string(), &member, input.sponsor.as_deref()),
                )
                .await?;
                let effects = if input.confirm {
                    AgentDeparture::default()
                } else {
                    preview_agent_departure(
                        handle.transaction(),
                        &caller.tenant_id,
                        &removal_input(
                            handle.transaction(),
                            caller,
                            &input.agent,
                            &space.id.to_string(),
                            state.settings().core.texts.reason,
                        )
                        .await?,
                        &state.settings().catalogs,
                    )
                    .await?
                };
                Ok(AgentRemoval {
                    outcome: if input.confirm { "done" } else { "preview" }.into(),
                    agent: AgentIdentity {
                        id: input.agent.clone(),
                        name: member.agent_name.ok_or(AgentMembershipError::NotFound)?,
                    },
                    space: removal_space_identity(handle, caller, space.id).await?,
                    effects,
                })
            },
        )
        .await
}

async fn removal_space_identity(
    handle: OperationHandle<'_>,
    caller: &Caller,
    space: Uuid,
) -> Result<super::SpaceIdentity, AgentMembershipError> {
    let space = space.to_string();
    let mut identity = super::spaces::space_identity(handle, &space).await?;
    let membership = MemberRepository::builder()
        .connection(handle.transaction())
        .build()
        .any_by_space_and_account(&space, caller.person_id())
        .await?;
    if membership
        .as_ref()
        .is_some_and(|row| row.state == "removed")
    {
        identity.name.clear();
        identity.slug.clear();
    }
    if membership.is_none_or(|row| row.state != "active") {
        identity.hold = None;
    }
    Ok(identity)
}

pub(super) async fn removal_input(
    transaction: &DatabaseTransaction,
    caller: &Caller,
    agent: &str,
    space: &str,
    limit: usize,
) -> Result<AgentDepartureInput, AgentMembershipError> {
    Ok(AgentDepartureInput::builder()
        .agent_id(agent)
        .space_id(Some(space.into()))
        .cause("agent_removed")
        .reason(disconnection_reason(transaction, caller, limit).await?)
        .actor_id(Some(caller.person_id.clone()))
        .now(super::time::now_millis()?)
        .membership(AgentMembershipEffect::Remove)
        .build())
}

async fn authorize_removal_replay(
    state: &LibraryState,
    handle: OperationHandle<'_>,
    caller: &Caller,
    (space, member, sponsor): (&str, &member::Model, Option<&str>),
) -> Result<(), AgentMembershipError> {
    if let Some(sponsor) = sponsor {
        let person = crate::person_by_id(
            handle.transaction(),
            &caller.tenant_id,
            &member.account_id.to_string(),
        )
        .await
        .map_err(anyhow::Error::from)?
        .ok_or(AgentMembershipError::NotFound)?;
        if !matches_sponsor(sponsor, &person) {
            return Err(AgentMembershipError::NotFound);
        }
        if !state
            .permissions(handle.transaction(), caller)
            .await?
            .iter()
            .any(|permission| permission == "manage_agents")
        {
            return Err(SpaceAccessError::PermissionRequired.into());
        }
    } else {
        let authorized = super::space_access::check_space(
            OperationAccess::Read(handle),
            caller,
            space,
            super::space_access::READ_ROLES,
        )
        .await?;
        if member.account_id.to_string() != caller.person_id
            && !matches!(
                authorized.role,
                super::SpaceRole::Owner | super::SpaceRole::Admin
            )
        {
            return Err(SpaceAccessError::PermissionRequired.into());
        }
    }
    Ok(())
}

fn work_transition(
    kind: EventKind,
    mut refs: Refs,
    key: &str,
    (before, after): (&str, &str),
    cause: &str,
) -> WorkTransition {
    if let Some(record) = refs.record.as_mut() {
        record.key = Some(key.into());
    }
    WorkTransition::builder()
        .kind(kind)
        .refs(refs)
        .states(States {
            before: Some(before.into()),
            after: Some(after.into()),
        })
        .cause(cause)
        .build()
}

pub(super) fn cascade_reason(number: i64) -> StoredReason {
    StoredReason::coded(
        "work_end.task_canceled",
        message!(
            messages,
            "work-end-task-canceled",
            task = MessageValue::Text(format_key(KeyKind::Task, number))
        ),
    )
}

fn task_sponsor(task: &space_task::Model) -> Uuid {
    if task.state == "planned" {
        task.planner_person_id.unwrap_or(task.person_id)
    } else {
        task.person_id
    }
}

fn task_transition(row: &space_task::Model, returned: bool, cause: &str) -> WorkTransition {
    let mut transition = work_transition(
        if returned {
            crate::TASK_UNCLAIMED
        } else {
            crate::TASK_CANCELED
        },
        object_refs("task", row.id, Some(row.space_id)),
        &format_key(KeyKind::Task, row.number),
        (&row.state, if returned { "planned" } else { "canceled" }),
        cause,
    );
    let agent = if row.state == "planned" {
        row.planner_agent_id
    } else {
        row.agent_id
    };
    transition.metadata = BTreeMap::from([
        (
            TARGET_PUBLIC_ID.into(),
            Value::String(encode_task_id(row.random_id)),
        ),
        ("agent".into(), serde_json::json!(agent)),
    ]);
    if !returned {
        transition.recipients = vec![task_sponsor(row)];
    }
    transition.fact_names.insert(
        row.id,
        FactName {
            name: row.title.clone(),
            scopes: vec![
                Scope {
                    kind: ScopeKind::Space,
                    id: row.space_id,
                },
                Scope {
                    kind: ScopeKind::Record,
                    id: row.id,
                },
            ],
        },
    );
    transition
}

async fn archive_goals(
    write: &Write<'_>,
    caller: &Caller,
    space: Uuid,
) -> anyhow::Result<(u64, Vec<FrozenGoal>)> {
    let active = GoalRepository::builder()
        .connection(write.transaction())
        .build()
        .active_in_space(space)
        .await?;
    let frozen = active.len() as u64;
    if active.is_empty() {
        return Ok((0, Vec::new()));
    }
    let id = space.to_string();
    let call = CallContext {
        caller,
        operation: CallOperation::Read("get_goal"),
        target: CallTarget::Space(&id),
        space: None,
        person_add: None,
        new_agent: false,
        host_kind: None,
    };
    let goals = if write
        .state()
        .allow_call(write.transaction(), &call)
        .await?
        .is_ok()
    {
        active
            .into_iter()
            .map(|(goal_id, number, title)| FrozenGoal {
                goal_id: goal_id.to_string(),
                key: format_key(KeyKind::Goal, number),
                title,
            })
            .collect()
    } else {
        Vec::new()
    };
    Ok((frozen, goals))
}

pub(crate) async fn readable_work_spaces(
    state: &LibraryState,
    transaction: &DatabaseTransaction,
    caller: &Caller,
    spaces: &[Uuid],
) -> Result<(BTreeSet<String>, BTreeSet<String>, BTreeSet<String>), AgentMembershipError> {
    let mut tasks = BTreeSet::new();
    let mut requests = BTreeSet::new();
    let mut goals = BTreeSet::new();
    // The Host policy accepts one scoped operation per call.
    for space in spaces {
        let id = space.to_string();
        for (operation, readable) in [
            ("get_task", &mut tasks),
            ("get_request", &mut requests),
            ("get_goal", &mut goals),
        ] {
            let call = CallContext {
                caller,
                operation: CallOperation::Read(operation),
                target: CallTarget::Space(&id),
                space: None,
                person_add: None,
                new_agent: false,
                host_kind: None,
            };
            if state.allow_call(transaction, &call).await?.is_ok() {
                readable.insert(id.clone());
            }
        }
    }
    Ok((tasks, requests, goals))
}

pub(crate) async fn preview_sponsored_agent_departures(
    write: &Write<'_>,
    tenant: &str,
    (person, readable): (&str, ReadableDepartureWork),
    (space, membership, approval): (Uuid, AgentMembershipEffect, Option<Uuid>),
    now: DateTime<Utc>,
) -> Result<(Vec<crate::AgentRemovalPreview>, BTreeSet<Uuid>), AgentMembershipError> {
    let transaction = write.transaction();
    let mut members = sponsored_members(transaction, tenant, person, Some(space)).await?;
    let agents = members
        .iter()
        .filter_map(|row| row.agent_id)
        .collect::<Vec<_>>();
    if membership == AgentMembershipEffect::Keep {
        // An agent waiting to join isn't made a Viewer, and its join request stays open.
        members.retain(|row| row.state == "active");
    }
    let mut rows = departure_rows_for(
        transaction,
        tenant,
        &agents,
        (Some(space), membership),
        write.state().settings().core.texts.reason,
    )
    .await?;
    rows.requests.retain(|row| Some(row.id) != approval);
    let withdrawn = super::request_decide::effectively_pending_ids(
        write.state(),
        transaction,
        &rows.requests,
        now,
    )
    .await
    .map_err(anyhow::Error::from)?;
    let mut previews = agent_removal_previews(&members);
    let tasks = departure_task_agents(&rows, &agents);
    preview_departure_tasks(&rows, &tasks, &mut previews, readable.tasks);
    count_departure_requests(
        transaction,
        &rows,
        &withdrawn,
        &tasks,
        (
            &mut previews,
            readable.requests,
            &write.state().settings().catalogs,
        ),
    )
    .await?;
    let mut previews = previews.into_values().collect::<Vec<_>>();
    previews.sort_by(|a, b| (&a.agent_name, &a.agent_id).cmp(&(&b.agent_name, &b.agent_id)));
    Ok((previews, withdrawn))
}

#[derive(Clone, Copy, Debug, Default, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct ReadableDepartureWork {
    pub(crate) tasks: bool,
    pub(crate) requests: bool,
}

pub(crate) async fn departure_work_readable(
    write: &Write<'_>,
    tenant: &str,
    reader: Option<&Caller>,
    spaces: &[Uuid],
) -> Result<BTreeMap<Uuid, ReadableDepartureWork>, AgentMembershipError> {
    let Some(reader) = reader.filter(|reader| reader.tenant_id == tenant) else {
        return Ok(BTreeMap::new());
    };
    let spaces = spaces
        .iter()
        .copied()
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect::<Vec<_>>();
    let roles =
        super::space_access::readable_space_roles(write.transaction(), reader, &spaces).await?;
    let (tasks, requests, _) = readable_work_spaces(
        write.state(),
        write.transaction(),
        reader,
        &roles.keys().copied().collect::<Vec<_>>(),
    )
    .await?;
    Ok(roles
        .into_keys()
        .map(|space| {
            let id = space.to_string();
            (
                space,
                ReadableDepartureWork {
                    tasks: tasks.contains(&id),
                    requests: requests.contains(&id),
                },
            )
        })
        .collect())
}

fn preview_departure_tasks(
    rows: &DepartureRows,
    tasks: &BTreeMap<Uuid, Uuid>,
    previews: &mut BTreeMap<Uuid, crate::AgentRemovalPreview>,
    readable: bool,
) {
    for pursuit in &rows.pursuits {
        if let Some(preview) = previews.get_mut(&pursuit.agent_id) {
            preview.goals_released += 1;
        }
    }
    for task in &rows.tasks {
        if let Some(preview) = tasks.get(&task.id).and_then(|id| previews.get_mut(id)) {
            let keys = if rows.returns(task) {
                preview.planned_tasks_returned += 1;
                &mut preview.returned_tasks
            } else {
                preview.tasks_canceled += 1;
                &mut preview.canceled_tasks
            };
            if readable {
                keys.push(task_departure_key(task));
            }
        }
    }
    for preview in previews.values_mut() {
        preview.canceled_tasks.sort();
        preview.returned_tasks.sort();
    }
}

#[derive(Default)]
pub(crate) struct SponsoredDeparturePreview {
    pub(crate) agents: Vec<crate::AgentRemovalPreview>,
    pub(crate) private_work: crate::PrivateAgentWorkPreview,
    pub(crate) private_spaces: BTreeSet<Uuid>,
    pub(crate) withdrawn: BTreeSet<Uuid>,
    pub(crate) ended_members: BTreeSet<Uuid>,
}

pub(crate) async fn preview_org_sponsored_agent_departures(
    state: &LibraryState,
    transaction: &DatabaseTransaction,
    caller: &Caller,
    person: &str,
    (approval, now): (Option<Uuid>, DateTime<Utc>),
) -> anyhow::Result<SponsoredDeparturePreview> {
    let tenant = &caller.tenant_id;
    let members = sponsored_members(transaction, tenant, person, None).await?;
    let mut previews = agent_removal_previews(&members);
    let agents: Vec<_> = members
        .iter()
        .filter_map(|row| row.agent_id)
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    if agents.is_empty() {
        return Ok(SponsoredDeparturePreview::default());
    }
    let mut rows = departure_rows_for(
        transaction,
        tenant,
        &agents,
        (None, AgentMembershipEffect::Remove),
        state.settings().core.texts.reason,
    )
    .await?;
    rows.requests.retain(|row| Some(row.id) != approval);
    let tasks = departure_task_agents(&rows, &agents);
    let visible = sponsored_visible_spaces(transaction, &rows, caller.person_id()).await?;
    let mut preview = SponsoredDeparturePreview {
        ended_members: rows.members.iter().map(|row| row.id).collect(),
        ..Default::default()
    };
    count_sponsored_tasks(&rows, &mut preview, &mut previews, &tasks, &visible);
    count_sponsored_releases(&rows, (&mut preview, &mut previews), &visible);
    let approvals = withdrawal_approvals(transaction, &rows).await?;
    preview.withdrawn = sponsored_withdrawals(
        state,
        transaction,
        &rows,
        (&approvals, &preview.ended_members),
        now,
    )
    .await?;
    count_sponsored_withdrawals(
        &rows,
        &mut preview,
        &mut previews,
        (&tasks, &approvals, &state.settings().catalogs),
        &visible,
    );
    let visible: Vec<_> = visible.into_iter().collect();
    let readable = readable_work_spaces(state, transaction, caller, &visible).await?;
    let outside =
        request_access(transaction, caller, state.caller_policy(), &rows.host_joins).await?;
    preview.agents = previews.into_values().collect();
    filter_sponsored_names(&mut preview.agents, &readable, &outside);
    Ok(preview)
}

fn filter_sponsored_names(
    agents: &mut [crate::AgentRemovalPreview],
    (tasks, requests, goals): &(BTreeSet<String>, BTreeSet<String>, BTreeSet<String>),
    outside: &HashSet<Uuid>,
) {
    for agent in agents {
        agent
            .canceled_tasks
            .retain(|item| tasks.contains(&item.space_id));
        agent
            .returned_tasks
            .retain(|item| tasks.contains(&item.space_id));
        agent
            .released_goals
            .retain(|item| goals.contains(&item.space_id));
        agent
            .withdrawn_requests
            .retain(|item| requests.contains(&item.space_id));
        agent
            .outside_withdrawn_requests
            .retain(|item| Uuid::parse_str(&item.id).is_ok_and(|id| outside.contains(&id)));
        agent.canceled_tasks.sort();
        agent.returned_tasks.sort();
        agent.released_goals.sort();
        agent.withdrawn_requests.sort();
        agent.outside_withdrawn_requests.sort();
    }
}

fn count_sponsored_tasks(
    rows: &DepartureRows,
    preview: &mut SponsoredDeparturePreview,
    agents: &mut BTreeMap<Uuid, crate::AgentRemovalPreview>,
    tasks: &BTreeMap<Uuid, Uuid>,
    visible: &BTreeSet<Uuid>,
) {
    for task in &rows.tasks {
        let returned = rows.returns(task);
        if !visible.contains(&task.space_id) {
            preview.private_spaces.insert(task.space_id);
            preview.private_work.tasks_canceled += u64::from(!returned);
            preview.private_work.planned_tasks_returned += u64::from(returned);
        } else if let Some(agent) = tasks.get(&task.id).and_then(|id| agents.get_mut(id)) {
            if returned {
                agent.planned_tasks_returned += 1;
                agent.returned_tasks.push(task_departure_key(task));
            } else {
                agent.tasks_canceled += 1;
                agent.canceled_tasks.push(task_departure_key(task));
            }
        }
    }
}

fn count_sponsored_releases(
    rows: &DepartureRows,
    (preview, agents): (
        &mut SponsoredDeparturePreview,
        &mut BTreeMap<Uuid, crate::AgentRemovalPreview>,
    ),
    visible: &BTreeSet<Uuid>,
) {
    let goals: BTreeMap<_, _> = rows
        .pursued_goals
        .iter()
        .map(|goal| (goal.id, goal))
        .collect();
    for pursuit in &rows.pursuits {
        if !visible.contains(&pursuit.space_id) {
            preview.private_spaces.insert(pursuit.space_id);
            preview.private_work.goals_released += 1;
        } else if let Some(agent) = agents.get_mut(&pursuit.agent_id) {
            agent.goals_released += 1;
            if let Some(goal) = goals.get(&pursuit.goal_id) {
                agent.released_goals.push(goal_departure_key(goal));
            }
        }
    }
}

async fn sponsored_visible_spaces(
    transaction: &DatabaseTransaction,
    rows: &DepartureRows,
    viewer: &str,
) -> anyhow::Result<BTreeSet<Uuid>> {
    let spaces: Vec<_> = rows
        .tasks
        .iter()
        .map(|row| row.space_id)
        .chain(rows.requests.iter().filter_map(|row| row.space_id))
        .chain(rows.pursuits.iter().map(|row| row.space_id))
        .chain(
            rows.members
                .iter()
                .filter(|_| !rows.host_joins.is_empty())
                .map(|row| row.space_id),
        )
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    Ok(MemberRepository::builder()
        .connection(transaction)
        .build()
        .by_spaces_and_account(&spaces, viewer)
        .await?
        .into_iter()
        .map(|row| row.space_id)
        .collect())
}

type WithdrawalApprovals = BTreeMap<Uuid, Vec<space_agent_approval::Model>>;

async fn withdrawal_approvals(
    transaction: &DatabaseTransaction,
    rows: &DepartureRows,
) -> anyhow::Result<WithdrawalApprovals> {
    let ids: Vec<_> = rows
        .requests
        .iter()
        .chain(&rows.host_joins)
        .map(|row| row.id)
        .collect();
    let mut approvals = WithdrawalApprovals::new();
    for row in AgentApprovalRepository::builder()
        .connection(transaction)
        .build()
        .live_for_requests(&ids)
        .await?
    {
        approvals.entry(row.request_id).or_default().push(row);
    }
    Ok(approvals)
}

async fn sponsored_withdrawals(
    state: &LibraryState,
    transaction: &DatabaseTransaction,
    rows: &DepartureRows,
    (approvals, members): (&WithdrawalApprovals, &BTreeSet<Uuid>),
    now: DateTime<Utc>,
) -> anyhow::Result<BTreeSet<Uuid>> {
    let mut requests = rows.requests.clone();
    requests.extend(
        rows.host_joins
            .iter()
            .filter(|row| {
                !pending_attachment_survives(
                    approvals.get(&row.id).map_or(&[], Vec::as_slice),
                    members,
                )
            })
            .cloned(),
    );
    Ok(super::request_decide::effectively_pending_ids(state, transaction, &requests, now).await?)
}

fn count_sponsored_withdrawals(
    rows: &DepartureRows,
    preview: &mut SponsoredDeparturePreview,
    agents: &mut BTreeMap<Uuid, crate::AgentRemovalPreview>,
    (tasks, approvals, catalogs): (
        &BTreeMap<Uuid, Uuid>,
        &WithdrawalApprovals,
        &lorebay_messages::Catalogs,
    ),
    visible: &BTreeSet<Uuid>,
) {
    let members: BTreeMap<_, _> = rows.members.iter().map(|row| (row.id, row)).collect();
    for request in rows
        .requests
        .iter()
        .chain(&rows.host_joins)
        .filter(|row| preview.withdrawn.contains(&row.id))
    {
        let attachments: Vec<_> = approvals
            .get(&request.id)
            .into_iter()
            .flatten()
            .filter(|row| {
                request.space_id.is_some() || (row.state == "pending" && row.origin == "host")
            })
            .filter_map(|row| members.get(&row.member_id).copied())
            .collect();
        let spaces: Vec<_> = if let Some(id) = request.space_id {
            vec![id]
        } else {
            attachments.iter().map(|member| member.space_id).collect()
        };
        if !spaces.is_empty() && spaces.iter().all(|id| !visible.contains(id)) {
            preview.private_spaces.extend(spaces);
            preview.private_work.requests_withdrawn += 1;
            continue;
        }
        let agent = request
            .from_task_id
            .and_then(|id| tasks.get(&id).copied())
            .or(request.requester_agent_id)
            .or_else(|| attachments.iter().find_map(|member| member.agent_id));
        if let Some(agent) = agent.and_then(|id| agents.get_mut(&id)) {
            agent.requests_withdrawn += 1;
            if let Some(key) = request_departure_key(request, catalogs) {
                agent.withdrawn_requests.push(key);
            } else if spaces.iter().all(|id| visible.contains(id)) {
                agent
                    .outside_withdrawn_requests
                    .push(departure_request_name(request, catalogs));
            }
        }
    }
}

pub(super) fn agent_removal_previews(
    members: &[member::Model],
) -> BTreeMap<Uuid, crate::AgentRemovalPreview> {
    members
        .iter()
        .filter_map(|row| {
            Some((
                row.agent_id?,
                crate::AgentRemovalPreview {
                    agent_id: row.agent_id?.to_string(),
                    agent_name: row.agent_name.clone()?,
                    tasks_canceled: 0,
                    planned_tasks_returned: 0,
                    requests_withdrawn: 0,
                    goals_released: 0,
                    canceled_tasks: Vec::new(),
                    returned_tasks: Vec::new(),
                    released_goals: Vec::new(),
                    withdrawn_requests: Vec::new(),
                    outside_withdrawn_requests: Vec::new(),
                },
            ))
        })
        .collect()
}

fn departure_task_agents(rows: &DepartureRows, agents: &[Uuid]) -> BTreeMap<Uuid, Uuid> {
    let mut result = BTreeMap::new();
    for task in &rows.tasks {
        let agent = if task.state == "planned" {
            task.planner_agent_id
        } else {
            task.agent_id
        };
        if let Some(agent) = agent.filter(|id| agents.contains(id)) {
            result.insert(task.id, agent);
        }
    }
    loop {
        let before = result.len();
        for task in &rows.tasks {
            if !result.contains_key(&task.id)
                && let Some(agent) = task.parent_id.and_then(|id| result.get(&id).copied())
            {
                result.insert(task.id, agent);
            }
        }
        if result.len() == before {
            return result;
        }
    }
}

async fn count_departure_requests(
    transaction: &DatabaseTransaction,
    rows: &DepartureRows,
    withdrawn: &BTreeSet<Uuid>,
    tasks: &BTreeMap<Uuid, Uuid>,
    (previews, readable, catalogs): (
        &mut BTreeMap<Uuid, crate::AgentRemovalPreview>,
        bool,
        &lorebay_messages::Catalogs,
    ),
) -> Result<(), AgentMembershipError> {
    let approvals = AgentApprovalRepository::builder()
        .connection(transaction)
        .build()
        .live_for_requests(&withdrawn.iter().copied().collect::<Vec<_>>())
        .await?;
    for request in rows
        .requests
        .iter()
        .filter(|row| withdrawn.contains(&row.id))
    {
        if let Some(preview) = departure_request_agent(request, tasks, &approvals, &rows.members)
            .and_then(|id| previews.get_mut(&id))
        {
            preview.requests_withdrawn += 1;
            if let Some(key) = readable
                .then(|| request_departure_key(request, catalogs))
                .flatten()
            {
                preview.withdrawn_requests.push(key);
            }
        }
    }
    for preview in previews.values_mut() {
        preview.withdrawn_requests.sort();
    }
    Ok(())
}

fn departure_request_agent(
    request: &space_person_request::Model,
    tasks: &BTreeMap<Uuid, Uuid>,
    approvals: &[space_agent_approval::Model],
    members: &[member::Model],
) -> Option<Uuid> {
    request
        .from_task_id
        .and_then(|id| tasks.get(&id).copied())
        .or(request.requester_agent_id)
        .or_else(|| {
            approvals
                .iter()
                .filter(|row| row.request_id == request.id)
                .find_map(|approval| {
                    members
                        .iter()
                        .find(|row| row.id == approval.member_id)
                        .and_then(|row| row.agent_id)
                })
        })
}

/// Locks Core's departure rows before auth's approval locks any request.
pub async fn lock_agent_control_departure(
    write: &Write<'_>,
    tenant: &str,
    (person, agent): (Uuid, Uuid),
    (space, approved): (Option<Uuid>, Uuid),
) -> anyhow::Result<()> {
    let tx = write.transaction();
    PersonRepository::builder()
        .connection(tx)
        .build()
        .lock_by_id(tenant, &person.to_string())
        .await?;
    let members = MemberRepository::builder()
        .connection(tx)
        .build()
        .current_agents(
            DepartureSpaces::Tenant(require_stored_id(tenant)?, None),
            Some(&[agent]),
            None,
        )
        .await?;
    let members = if let Some(space) = space {
        members
            .into_iter()
            .filter(|row| row.space_id == space)
            .collect()
    } else {
        members
    };
    let spaces = member_spaces(&members);
    MemberRepository::builder()
        .connection(tx)
        .build()
        .lock_spaces(&spaces)
        .await?;
    let mut extra = vec![approved];
    if space.is_none() {
        extra.extend(
            open_outside_requests(tx, tenant, OutsideParty::Agent(agent))
                .await?
                .into_iter()
                .map(|row| row.id),
        );
    }
    let member_ids = members.iter().map(|row| row.id).collect::<Vec<_>>();
    lock_sponsor_work(
        write,
        (&spaces, &[agent]),
        &member_ids,
        (person, &extra, &[]),
        |_, _| true,
    )
    .await
}

pub(super) async fn apply_agent_removal(
    write: &mut Write<'_>,
    caller: &Caller,
    member: &member::Model,
    departure: &AgentDepartureInput,
) -> Result<AgentDeparture, AgentMembershipError> {
    let effects = end_agent_work(write, &caller.tenant_id, departure).await?;
    write.record_metadata(
        WriteOperation::RemoveAgent,
        &caller.tenant_id,
        vec![object_refs(
            "agent",
            require_stored_id(&departure.agent_id)?,
            departure
                .space_id
                .as_deref()
                .map(require_stored_id)
                .transpose()?,
        )],
        BTreeMap::from([
            ("cause".into(), serde_json::json!(departure.cause)),
            ("before_state".into(), serde_json::json!(member.state)),
            (
                "effects".into(),
                serde_json::to_value(&effects).map_err(anyhow::Error::from)?,
            ),
        ]),
    );
    write.record_departure(&effects)?;
    Ok(effects)
}

async fn departure_goal_ids(
    transaction: &DatabaseTransaction,
    tasks: &[space_task::Model],
    pursuits: &[space_goal_pursuit::Model],
    requests: &[space_person_request::Model],
    owned: &[Uuid],
) -> Result<Vec<Uuid>, DbErr> {
    let request_tasks = TaskRepository::builder()
        .connection(transaction)
        .build()
        .by_ids(
            &requests
                .iter()
                .filter_map(|r| r.from_task_id)
                .collect::<Vec<_>>(),
        )
        .await?;
    Ok(tasks
        .iter()
        .chain(&request_tasks)
        .filter_map(|t| t.goal_id)
        .chain(pursuits.iter().map(|p| p.goal_id))
        .chain(requests.iter().filter_map(|r| r.goal_id))
        .chain(owned.iter().copied())
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect())
}

async fn finish_departure(
    write: &mut Write<'_>,
    tenant: &str,
    input: &AgentDepartureInput,
    (rows, actor): (&DepartureRows, Option<Uuid>),
) -> Result<(), AgentMembershipError> {
    end_memberships(write, tenant, input, &rows.members).await?;
    if input.membership == AgentMembershipEffect::Remove && !rows.members.is_empty() {
        if input.cause != "agent_removed" {
            record_agent_exits(write, tenant, &input.cause, &rows.members);
        }
        withdraw_departing_host_joins(write, tenant, rows, input, actor).await?;
    }
    let goals = if input.cause == "space_archived" {
        rows.requests
            .iter()
            .filter(|row| row.kind == "blocked_goal")
            .filter_map(|row| row.goal_id)
            .collect()
    } else {
        rows.goal_ids(write.transaction()).await?
    };
    super::goals::refresh_goals(write, &goals).await?;
    Ok(())
}

impl DepartureRows {
    async fn goal_ids(&self, tx: &DatabaseTransaction) -> Result<Vec<Uuid>, DbErr> {
        departure_goal_ids(tx, &self.tasks, &self.pursuits, &self.requests, &[]).await
    }
}
