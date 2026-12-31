use std::collections::{BTreeMap, BTreeSet, HashMap};

use chrono::{DateTime, Utc};
use lorebay_messages::{Value as MessageValue, message};
use sea_orm::prelude::DateTimeWithTimeZone;
use sea_orm::{
    ColumnTrait, ConnectionTrait, DatabaseTransaction, DbErr, EntityTrait, QueryFilter, Select,
};
use serde_json::Value;
use uuid::Uuid;

use super::change::{goal_key, text_words};
use super::check_state::{absent_deciders, deciding};
use super::{
    Goal, GoalError, GoalGateApproval, GoalRequest, GoalWaiting, confirmation, health, words,
};
use crate::domain::key::{KeyKind, format_key};
use crate::domain::people::people_with_former;
use crate::domain::person_request_list::{approval_values, effective_requests};
use crate::domain::request_ask::invalid;
use crate::domain::request_decide::{HoldAction, queue_answer_arrival, settle_held_voids};
use crate::domain::request_not_me::closing_voids;
use crate::domain::request_reads::waiting_notice;
use crate::domain::space_access::AuthorizedSpace;
use crate::domain::stored::stored_id;
use crate::domain::task_leases;
use crate::entity::{member, space_goal, space_goal_terms, space_person_request};
use crate::repository::{
    GoalRepository, GoalTermsRepository, MemberRepository, PersonRequestRepository, PickDeadlines,
    RequestHoldRepository, TaskRepository,
};
use crate::{AskApproval, Caller, PersonRequestError, StoredReason, Write, messages};
use crate::{LibraryState, PersonRequestStatus, RequestRead, ServerWordsInput};

pub(super) fn gate_index(gates: &[Value], reference: &str) -> Option<usize> {
    gates.iter().enumerate().find_map(|(index, gate)| {
        (reference.parse::<usize>().ok() == Some(index + 1)
            || gate["id"].as_str() == Some(reference))
        .then_some(index)
    })
}

pub(in crate::domain) async fn approval_goal(
    write: &Write<'_>,
    space: &AuthorizedSpace,
    input: &AskApproval,
) -> Result<Option<space_goal::Model>, PersonRequestError> {
    let Some(reference) = &input.goal else {
        if input.gate.is_some() {
            return Err(invalid(
                "goal",
                message!(messages, "core-validation-failed-gate-needs-goal"),
            ));
        }
        return Ok(None);
    };
    let goal = GoalRepository::builder()
        .connection(write.transaction())
        .build()
        .lock_in_space(space.space.id, reference)
        .await?
        .ok_or(PersonRequestError::NotFound)?;
    if goal.state != "active" {
        return Err(PersonRequestError::GoalStateInvalid(message!(
            messages,
            "goal-state-invalid-gate-approval",
            goal = MessageValue::Text(goal_key(&goal))
        )));
    }
    Ok(Some(goal))
}

pub(in crate::domain) async fn approval_gate(
    tx: &DatabaseTransaction,
    goal: &space_goal::Model,
    reference: Option<&str>,
) -> Result<Option<Value>, PersonRequestError> {
    let Some(reference) = reference else {
        return Ok(None);
    };
    let terms = GoalTermsRepository::builder()
        .connection(tx)
        .build()
        .at_version(goal.id, goal.terms_version)
        .await?
        .ok_or(PersonRequestError::NotFound)?;
    let gates = terms
        .gates
        .as_array()
        .ok_or_else(|| anyhow::anyhow!("Invalid goal gates"))?;
    let index = gate_index(gates, reference).ok_or_else(|| {
        invalid(
            "gate",
            message!(
                messages,
                "core-validation-failed-goal-approval-no-gate",
                goal = MessageValue::Text(goal_key(goal)),
                gates = MessageValue::List(
                    gates
                        .iter()
                        .enumerate()
                        .map(|(index, gate)| {
                            MessageValue::Text(format!(
                                "{}: {}",
                                index + 1,
                                text_words(&gate["wording"]).unwrap_or_default()
                            ))
                        })
                        .collect()
                )
            ),
        )
    })?;
    Ok(Some(gates[index].clone()))
}

fn gate_recipient_in(
    members: &[member::Model],
    goal: &space_goal::Model,
    gate: &Value,
) -> Result<Uuid, serde_json::Error> {
    let person: Uuid = serde_json::from_value(gate["person_id"].clone())?;
    Ok(
        if members.iter().any(|member| {
            member.space_id == goal.space_id
                && member.account_id == person
                && member.agent_id.is_none()
                && member.role != "viewer"
        }) {
            person
        } else {
            goal.owner_person_id
        },
    )
}

pub(in crate::domain) async fn gate_recipient(
    tx: &DatabaseTransaction,
    goal: &space_goal::Model,
    gate: &Value,
) -> Result<Uuid, PersonRequestError> {
    let person: Uuid =
        serde_json::from_value(gate["person_id"].clone()).map_err(anyhow::Error::from)?;
    let absent = absent_deciders(tx, goal.space_id, &[person]).await?;
    Ok(deciding(person, goal.owner_person_id, &absent))
}

pub(in crate::domain) async fn lock_gate_approval_tasks(
    tx: &DatabaseTransaction,
    goal: Uuid,
) -> Result<(), DbErr> {
    let rows = PersonRequestRepository::builder()
        .connection(tx)
        .build()
        .gate_approvals_to_stale(goal)
        .await?;
    let ids: Vec<_> = rows.iter().filter_map(|row| row.from_task_id).collect();
    // Task maintenance can reopen a gate without holding its goal lock.
    TaskRepository::builder()
        .connection(tx)
        .build()
        .lock_ids(&ids)
        .await
}

pub(super) async fn stale_gate_approvals(
    write: &mut Write<'_>,
    caller: &Caller,
    goal: &space_goal::Model,
) -> Result<(), GoalError> {
    let repo = PersonRequestRepository::builder()
        .connection(write.transaction())
        .build();
    let ids = repo
        .gate_approvals_to_stale(goal.id)
        .await?
        .iter()
        .map(|row| row.id)
        .collect::<Vec<_>>();
    let mut rows = repo.locked_ids(&ids).await?;
    let before: HashMap<Uuid, String> = rows
        .iter()
        .map(|row| (row.id, row.status.clone()))
        .collect();
    settle_held_voids(write, &mut rows, |_, _| HoldAction::Keep)
        .await
        .map_err(anyhow::Error::from)?;
    let terms = GoalTermsRepository::builder()
        .connection(write.transaction())
        .build()
        .at_version(goal.id, goal.terms_version)
        .await?
        .ok_or(GoalError::NotFound)?;
    let mut reconciled = Vec::new();
    for row in &rows {
        if before.get(&row.id) != Some(&row.status)
            && let Some(task_id) = row.from_task_id
        {
            reconciled.push(task_id);
        }
    }
    for mut row in rows.into_iter().filter(|row| row.status == "pending") {
        if let Some(reason) = changed_gate_reason(&terms.gates, &row)? {
            row.waits_on = None;
            row.status = "stale".into();
            row.decided_at = Some(health::now(write)?.fixed_offset());
            StoredReason::set_request(&reason, &mut row);
            confirmation::stale(write, caller, row.clone(), reason).await?;
            task_leases::reconcile_request(write, &row).await?;
            if let Some(task_id) = row.from_task_id {
                reconciled.push(task_id);
            }
            queue_answer_arrival(write, &row, (health::now(write)?, None));
        }
    }
    refresh_reconciled_goals(write, goal.id, &reconciled).await
}

async fn refresh_reconciled_goals(
    write: &mut Write<'_>,
    goal_id: Uuid,
    reconciled: &[Uuid],
) -> Result<(), GoalError> {
    if reconciled.is_empty() {
        return Ok(());
    }
    let tasks = TaskRepository::builder()
        .connection(write.transaction())
        .build()
        .by_ids(reconciled)
        .await?;
    let other_goals: Vec<_> = tasks
        .into_iter()
        .filter_map(|task| task.goal_id)
        .filter(|id| *id != goal_id)
        .collect();
    super::pursuit::refresh_goals(write, &other_goals).await?;
    Ok(())
}

fn apply_reopened_gate(
    row: &mut space_person_request::Model,
    goal: &space_goal::Model,
    terms: &space_goal_terms::Model,
    members: &[member::Model],
    at: impl FnOnce() -> Result<DateTimeWithTimeZone, GoalError>,
) -> Result<(), anyhow::Error> {
    if let Some(reason) = changed_gate_reason(&terms.gates, row)? {
        row.status = "stale".into();
        row.waits_on = None;
        row.decided_at = Some(at()?);
        StoredReason::set_request(&reason, row);
    } else if let Some(gate) = &row.gate {
        row.waits_on = Some(gate_recipient_in(members, goal, gate)?);
    }
    Ok(())
}

pub(in crate::domain) async fn stale_reopened_gate(
    write: &Write<'_>,
    row: &mut space_person_request::Model,
) -> Result<(), PersonRequestError> {
    if row.kind != "approval" || row.gate.is_none() || row.status != "pending" {
        return Ok(());
    }
    let goal = GoalRepository::builder()
        .connection(write.transaction())
        .build()
        .by_id(&row.goal_id.ok_or(PersonRequestError::NotFound)?.to_string())
        .await?
        .ok_or(PersonRequestError::NotFound)?;
    let terms = GoalTermsRepository::builder()
        .connection(write.transaction())
        .build()
        .at_version(goal.id, goal.terms_version)
        .await?
        .ok_or(PersonRequestError::NotFound)?;
    let members = MemberRepository::builder()
        .connection(write.transaction())
        .build()
        .active_in_space(&goal.tenant_id.to_string(), &goal.space_id.to_string())
        .await?;
    apply_reopened_gate(row, &goal, &terms, &members, || {
        Ok(health::now(write)?.fixed_offset())
    })?;
    Ok(())
}

struct ReopenedGateContext {
    goals: HashMap<Uuid, space_goal::Model>,
    terms: HashMap<Uuid, space_goal_terms::Model>,
    members: HashMap<Uuid, Vec<member::Model>>,
}

async fn load_reopened_gate_context<C: ConnectionTrait>(
    connection: &C,
    goal_ids: &[Uuid],
) -> Result<ReopenedGateContext, DbErr> {
    let goals: HashMap<Uuid, space_goal::Model> = GoalRepository::builder()
        .connection(connection)
        .build()
        .by_ids(goal_ids)
        .await?
        .into_iter()
        .map(|goal| (goal.id, goal))
        .collect();
    let pairs: Vec<_> = goals
        .values()
        .map(|goal| (goal.id, goal.terms_version))
        .collect();
    let terms: HashMap<Uuid, space_goal_terms::Model> = if pairs.is_empty() {
        HashMap::new()
    } else {
        GoalTermsRepository::builder()
            .connection(connection)
            .build()
            .current_for(&pairs)
            .await?
            .into_iter()
            .map(|row| (row.goal_id, row))
            .collect()
    };
    let mut spaces_by_tenant: BTreeMap<Uuid, BTreeSet<Uuid>> = BTreeMap::new();
    for goal in goals.values() {
        spaces_by_tenant
            .entry(goal.tenant_id)
            .or_default()
            .insert(goal.space_id);
    }
    let mut members: HashMap<Uuid, Vec<member::Model>> = HashMap::new();
    for (tenant_id, space_ids) in spaces_by_tenant {
        let spaces: Vec<_> = space_ids.into_iter().collect();
        for member in MemberRepository::builder()
            .connection(connection)
            .build()
            .active_in_spaces(&tenant_id.to_string(), &spaces)
            .await?
        {
            members.entry(member.space_id).or_default().push(member);
        }
    }
    Ok(ReopenedGateContext {
        goals,
        terms,
        members,
    })
}

pub(in crate::domain) async fn project_reopened_gates<C: ConnectionTrait>(
    connection: &C,
    rows: &mut [(&mut space_person_request::Model, DateTime<Utc>)],
) -> Result<(), DbErr> {
    let mut goal_ids = BTreeSet::new();
    for (row, _) in rows.iter() {
        if row.kind == "approval" && row.gate.is_some() && row.status == "pending" {
            let goal_id = row
                .goal_id
                .ok_or_else(|| DbErr::Custom("Gate approval is missing goal_id".into()))?;
            goal_ids.insert(goal_id);
        }
    }
    if goal_ids.is_empty() {
        return Ok(());
    }
    let goal_ids: Vec<_> = goal_ids.into_iter().collect();
    let context = load_reopened_gate_context(connection, &goal_ids).await?;
    for (row, deadline) in rows.iter_mut() {
        if row.kind != "approval" || row.gate.is_none() || row.status != "pending" {
            continue;
        }
        let goal_id = row
            .goal_id
            .ok_or_else(|| DbErr::Custom("Gate approval is missing goal_id".into()))?;
        let goal = context
            .goals
            .get(&goal_id)
            .ok_or_else(|| DbErr::RecordNotFound(format!("Goal {goal_id} not found")))?;
        let term = context
            .terms
            .get(&goal_id)
            .ok_or_else(|| DbErr::RecordNotFound(format!("Goal terms {goal_id} not found")))?;
        let space_members = context
            .members
            .get(&goal.space_id)
            .map_or(&[][..], Vec::as_slice);
        apply_reopened_gate(row, goal, term, space_members, || {
            Ok(deadline.fixed_offset())
        })
        .map_err(|err| DbErr::Custom(err.to_string()))?;
    }
    Ok(())
}

pub(in crate::domain) enum GateScope<'a> {
    Agent(Uuid, Uuid),
    Goals(&'a [Uuid]),
    Ids(&'a [Uuid]),
    Space(Uuid),
    Tasks(&'a [Uuid]),
    Tenant(&'a str, Option<Uuid>),
}

async fn reopened_gate_projections<C: ConnectionTrait>(
    connection: &C,
    gate_rows: &mut Vec<space_person_request::Model>,
    now: DateTime<Utc>,
) -> Result<BTreeMap<Uuid, Option<Uuid>>, DbErr> {
    if gate_rows.is_empty() {
        return Ok(BTreeMap::new());
    }
    let refs: Vec<_> = gate_rows.iter().collect();
    let closing = closing_voids(connection, &refs).await?;
    gate_rows.retain(|row| !closing.contains(&row.id));
    if gate_rows.is_empty() {
        return Ok(BTreeMap::new());
    }
    for row in gate_rows.iter_mut() {
        row.status = "pending".into();
        row.waits_on = None;
    }
    let mut paired: Vec<_> = gate_rows.iter_mut().map(|row| (row, now)).collect();
    project_reopened_gates(connection, &mut paired).await?;
    Ok(gate_rows
        .iter()
        .map(|row| {
            let recipient = (row.status == "pending").then_some(row.waits_on).flatten();
            (row.id, recipient)
        })
        .collect())
}

pub(in crate::domain) async fn request_picks<C: ConnectionTrait>(
    connection: &C,
    scope: Select<space_person_request::Entity>,
    now: DateTime<Utc>,
) -> Result<PickDeadlines, DbErr> {
    let holds = RequestHoldRepository::builder()
        .connection(connection)
        .build();
    let picks = holds.deadlines(scope.clone(), now).await?;
    let mut gate_rows = holds
        .expired_not_me_gate_approvals(scope, &picks, now)
        .await?;
    let reopened = reopened_gate_projections(connection, &mut gate_rows, now).await?;
    Ok(picks.with_reopened_gates(reopened))
}

pub(in crate::domain) async fn reopened_gates<C: ConnectionTrait>(
    connection: &C,
    scope: GateScope<'_>,
    now: DateTime<Utc>,
) -> Result<BTreeMap<Uuid, Option<Uuid>>, DbErr> {
    let query = match scope {
        GateScope::Tenant(tenant, space) => {
            let Some(tenant_id) = stored_id(tenant) else {
                return Ok(BTreeMap::new());
            };
            let mut q = space_person_request::Entity::find()
                .filter(space_person_request::Column::TenantId.eq(tenant_id));
            if let Some(space_id) = space {
                q = q.filter(space_person_request::Column::SpaceId.eq(space_id));
            }
            q
        }
        GateScope::Space(space) => space_person_request::Entity::find()
            .filter(space_person_request::Column::SpaceId.eq(space)),
        GateScope::Goals([]) | GateScope::Tasks([]) | GateScope::Ids([]) => {
            return Ok(BTreeMap::new());
        }
        GateScope::Goals(goals) => space_person_request::Entity::find()
            .filter(space_person_request::Column::GoalId.is_in(goals.iter().copied())),
        GateScope::Tasks(tasks) => space_person_request::Entity::find()
            .filter(space_person_request::Column::FromTaskId.is_in(tasks.iter().copied())),
        GateScope::Ids(ids) => space_person_request::Entity::find()
            .filter(space_person_request::Column::Id.is_in(ids.iter().copied())),
        GateScope::Agent(tenant, agent) => space_person_request::Entity::find()
            .filter(space_person_request::Column::TenantId.eq(tenant))
            .filter(space_person_request::Column::RequesterAgentId.eq(agent)),
    };
    let holds = RequestHoldRepository::builder()
        .connection(connection)
        .build();
    let candidates = holds.held_gate_approval_rows(query).await?;
    if candidates.is_empty() {
        return Ok(BTreeMap::new());
    }
    let ids: Vec<_> = candidates.iter().map(|row| row.id).collect();
    let narrow =
        space_person_request::Entity::find().filter(space_person_request::Column::Id.is_in(ids));
    let picks = holds.deadlines(narrow.clone(), now).await?;
    let mut gate_rows = holds
        .expired_not_me_gate_approvals(narrow, &picks, now)
        .await?;
    reopened_gate_projections(connection, &mut gate_rows, now).await
}

pub(in crate::domain) async fn reopened_gates_for_rows<C: ConnectionTrait>(
    connection: &C,
    rows: &[space_person_request::Model],
    now: DateTime<Utc>,
) -> Result<BTreeMap<Uuid, Option<Uuid>>, DbErr> {
    let ids: Vec<Uuid> = rows
        .iter()
        .filter(|row| row.kind == "approval" && row.gate.is_some() && row.status == "resolved")
        .map(|row| row.id)
        .collect();
    reopened_gates(connection, GateScope::Ids(&ids), now).await
}

pub(super) async fn waiting(
    (tx, state): (&DatabaseTransaction, &LibraryState),
    goal: &space_goal::Model,
) -> Result<Vec<RequestRead<GoalWaiting>>, GoalError> {
    let rows = PersonRequestRepository::builder()
        .connection(tx)
        .build()
        .gate_approvals_to_stale(goal.id)
        .await?;
    let rows = effective_requests(tx, &rows, state.read_time()).await?;
    let ids = rows
        .iter()
        .filter_map(|row| row.waits_on.map(|id| id.to_string()))
        .collect::<Vec<_>>();
    let names = people_with_former(tx, &goal.tenant_id.to_string(), &ids).await?;
    waiting_from_rows(rows, &names)
}

pub(super) fn waiting_from_rows(
    rows: Vec<space_person_request::Model>,
    names: &words::Names,
) -> Result<Vec<RequestRead<GoalWaiting>>, GoalError> {
    rows.into_iter()
        .filter(|row| row.status == "pending")
        .map(|row| super::requests::waiting_row(row, names).map(RequestRead::Full))
        .collect()
}

pub(super) async fn read_approvals(
    (tx, state): (&DatabaseTransaction, &LibraryState),
    row: &space_goal::Model,
    (goal, server_words): (&mut Goal, Option<&ServerWordsInput>),
) -> Result<(), GoalError> {
    let rows = PersonRequestRepository::builder()
        .connection(tx)
        .build()
        .approved_gate_approvals(row.id)
        .await?;
    let ids = rows
        .iter()
        .filter_map(|row| row.decided_by.map(|id| id.to_string()))
        .collect::<Vec<_>>();
    let names = people_with_former(tx, &row.tenant_id.to_string(), &ids).await?;
    apply_read_approvals(state, rows, &names, (goal, server_words))
}

pub(super) fn apply_read_approvals(
    state: &LibraryState,
    rows: Vec<space_person_request::Model>,
    names: &words::Names,
    (goal, server_words): (&mut Goal, Option<&ServerWordsInput>),
) -> Result<(), GoalError> {
    let limit =
        usize::try_from(state.settings().core.requests.gate_approvals_shown).unwrap_or(usize::MAX);
    for row in rows {
        let id = row.gate.as_ref().and_then(|gate| gate["id"].as_str());
        let Some(gate) = goal
            .terms
            .gates
            .iter_mut()
            .find(|gate| Some(gate.id.to_string()).as_deref() == id)
        else {
            continue;
        };
        if gate.approvals.len() >= limit {
            gate.approvals_more += 1;
            continue;
        }
        let approval = if let Some(words) = server_words {
            waiting_notice(
                (&row.id.to_string(), Some(goal.space.slug.as_str())),
                words,
                PersonRequestStatus::Resolved,
            )
        } else {
            RequestRead::Full(GoalGateApproval {
                request: request_identity(&row),
                action: row.prompt.clone().unwrap_or_default(),
                values: approval_values(row.values.as_ref()).map_err(anyhow::Error::from)?,
                approver: words::person(names, row.decided_by.ok_or(GoalError::NotFound)?)?,
                when: words::api_time(row.decided_at.ok_or(GoalError::NotFound)?),
                channel: row.decided_channel.clone().unwrap_or_default(),
            })
        };
        gate.approvals.push(approval);
    }
    Ok(())
}

fn request_identity(row: &space_person_request::Model) -> GoalRequest {
    GoalRequest {
        id: row.id,
        key: format_key(KeyKind::Request, row.number.unwrap_or_default()),
    }
}
fn changed_gate_reason(
    gates: &Value,
    row: &space_person_request::Model,
) -> Result<Option<StoredReason>, GoalError> {
    let Some(snapshot) = row.gate.as_ref() else {
        return Ok(None);
    };
    let current = gates
        .as_array()
        .and_then(|gates| gates.iter().find(|gate| gate["id"] == snapshot["id"]));
    let (code, message) = match current {
        None => (
            "request_stale.goal_gate_removed",
            message!(messages, "request-stale-goal-gate-removed"),
        ),
        Some(gate)
            if text_words(&gate["wording"])? != text_words(&snapshot["wording"])?
                || gate["person_id"] != snapshot["person_id"] =>
        {
            (
                "request_stale.goal_gate_changed",
                message!(messages, "request-stale-goal-gate-changed"),
            )
        }
        Some(_) => return Ok(None),
    };
    Ok(Some(StoredReason::coded(code, message)))
}
