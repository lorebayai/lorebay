use std::collections::HashMap;

use lorebay_messages::{Value as MessageValue, message};
use sea_orm::{DatabaseTransaction, DbErr};
use serde_json::Value;
use uuid::Uuid;

use super::change::{goal_key, text_words};
use super::{
    Goal, GoalError, GoalGateApproval, GoalRequest, GoalWaiting, confirmation, health, words,
};
use crate::domain::key::{KeyKind, format_key};
use crate::domain::people::people_with_former;
use crate::domain::person_request_list::{approval_values, effective_requests};
use crate::domain::request_ask::invalid;
use crate::domain::request_decide::{HoldAction, queue_answer_arrival, settle_held_voids};
use crate::domain::request_reads::waiting_notice;
use crate::domain::space_access::AuthorizedSpace;
use crate::domain::task_leases;
use crate::entity::{space_goal, space_person_request};
use crate::repository::{
    GoalRepository, GoalTermsRepository, MemberRepository, PersonRequestRepository, TaskRepository,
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

pub(in crate::domain) async fn gate_recipient(
    tx: &DatabaseTransaction,
    goal: &space_goal::Model,
    gate: &Value,
) -> Result<Uuid, PersonRequestError> {
    let person: Uuid =
        serde_json::from_value(gate["person_id"].clone()).map_err(anyhow::Error::from)?;
    let members = MemberRepository::builder()
        .connection(tx)
        .build()
        .active_in_space(&goal.tenant_id.to_string(), &goal.space_id.to_string())
        .await?;
    Ok(
        if members.iter().any(|member| {
            member.account_id == person && member.agent_id.is_none() && member.role != "viewer"
        }) {
            person
        } else {
            goal.owner_person_id
        },
    )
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
    if let Some(reason) = changed_gate_reason(&terms.gates, row).map_err(anyhow::Error::from)? {
        row.status = "stale".into();
        row.waits_on = None;
        row.decided_at = Some(
            health::now(write)
                .map_err(anyhow::Error::from)?
                .fixed_offset(),
        );
        StoredReason::set_request(&reason, row);
    } else if let Some(gate) = &row.gate {
        row.waits_on = Some(gate_recipient(write.transaction(), &goal, gate).await?);
    }
    Ok(())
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
    rows.into_iter()
        .filter(|row| row.status == "pending")
        .map(|row| super::requests::waiting_row(row, &names).map(RequestRead::Full))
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
                approver: words::person(&names, row.decided_by.ok_or(GoalError::NotFound)?)?,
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
