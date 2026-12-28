use std::collections::HashMap;
use std::slice::from_ref;

use lorebay_messages::{Message, Value, message};
use sea_orm::prelude::DateTimeWithTimeZone;
use sea_orm::{ActiveModelTrait, IntoActiveModel};
use uuid::Uuid;

use super::key::{KeyKind, format_key};
use super::people::people_names;
use super::request_decide::unnamed_person;
use super::request_not_me::{
    NotMeStep, apply_due_void, apply_offer_void_meta, close_void, finish_preview_not_me,
    not_me_result, prepare_preview_not_me, record_request_void, void_relay, working_agents,
};
use super::request_routing::reopened_result_waiter;
use super::stored::{require_stored_id, stored_time};
use super::task_verdicts::standing_verdicts_for_result;
use super::{DecidedRequest, NotMeRequestInput, PersonRequestError};
use crate::entity::{
    space_person_request as request, space_request_relay as relay, space_task,
    space_task_result as result, space_task_verdict as verdict,
};
use crate::repository::{PersonRequestRepository, TaskRepository, TaskResultRepository};
use crate::{Caller, Write, messages};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum RequestAfter {
    Reopen(Option<Uuid>),
    Stale,
    StayResolved,
    Withdraw,
}

pub(super) struct VerdictRequestChange {
    pub before: request::Model,
    pub holder: Uuid,
    pub after: RequestAfter,
}

pub(super) struct TakeBackPlan {
    pub task: space_task::Model,
    pub result: result::Model,
    pub request: Option<VerdictRequestChange>,
    pub relay: relay::Model,
    remaining_verdict: Option<verdict::Model>,
    leaves_returned: bool,
}

pub(super) async fn not_me_verdict(
    write: &mut Write<'_>,
    caller: &Caller,
    target: super::PersonRequestTarget<'_>,
    (recorded, step, input): (&relay::Model, NotMeStep, NotMeRequestInput),
) -> Result<DecidedRequest, PersonRequestError> {
    let prep = prepare_preview_not_me(
        write,
        caller,
        target,
        (recorded, step, input.quote.as_deref(), "verdict"),
    )
    .await?;
    let (task, result) = request_result(write, &prep.row).await?;
    let parent = (prep.row.clone(), prep.relay.person_id);
    let mut plan = build_plan(write, task, result, prep.relay, Some(parent)).await?;
    let preview = preview_lines(write, caller, &plan).await?;
    let removed = finish_preview_not_me(
        write,
        caller,
        (&prep.row, &plan.relay, prep.sign_in),
        input,
        preview,
    )
    .await?;
    let now = write.now_millis()?;
    let actor = require_stored_id(caller.person_id())?;
    let after = apply_plan(write, &mut plan, actor, now).await?;
    let after = after.as_ref().unwrap_or(&prep.row);
    record_request_void(
        write,
        caller,
        (&prep.row, after),
        (plan.relay.id, plan.relay.agent_id),
        (actor, now),
    )?;
    not_me_result(write, caller, after, removed).await
}

async fn request_result(
    write: &Write<'_>,
    request: &request::Model,
) -> Result<(space_task::Model, result::Model), PersonRequestError> {
    let task_id = request.from_task_id.ok_or(PersonRequestError::NotFound)?;
    let task = TaskRepository::builder()
        .connection(write.transaction())
        .build()
        .by_id(&task_id.to_string())
        .await?
        .ok_or(PersonRequestError::NotFound)?;
    let result = TaskResultRepository::builder()
        .connection(write.transaction())
        .build()
        .by_task_version(task.id, request.target_version)
        .await?
        .ok_or(PersonRequestError::NotFound)?;
    Ok((task, result))
}

pub(super) async fn build_plan(
    write: &Write<'_>,
    task: space_task::Model,
    result: result::Model,
    relay: relay::Model,
    parent: Option<(request::Model, Uuid)>,
) -> Result<TakeBackPlan, PersonRequestError> {
    let (standing, _) = standing_verdicts_for_result(write.transaction(), result.id).await?;
    let removes_latest = standing.last().is_some_and(|item| item.id == relay.id);
    let remaining_verdict = standing.into_iter().rfind(|item| item.id != relay.id);
    let leaves_returned = relay.request_id.is_none()
        && removes_latest
        && result.review_state == "changes_requested"
        && task.result_version == result.version
        && task.state == "done"
        && remaining_verdict
            .as_ref()
            .is_none_or(|item| item.verdict != "changes_requested");
    let request = match parent {
        Some((before, holder)) if relay.request_id.is_some() || remaining_verdict.is_none() => {
            let after = if remaining_verdict.is_some() {
                RequestAfter::StayResolved
            } else {
                request_after(write, &task, &result, (&before, holder)).await?
            };
            Some(VerdictRequestChange {
                before,
                holder,
                after,
            })
        }
        _ => None,
    };
    Ok(TakeBackPlan {
        task,
        result,
        request,
        relay,
        remaining_verdict,
        leaves_returned,
    })
}

async fn request_after(
    write: &Write<'_>,
    task: &space_task::Model,
    result: &result::Model,
    (request, holder): (&request::Model, Uuid),
) -> Result<RequestAfter, PersonRequestError> {
    let agents = working_agents(write.transaction(), &[task.space_id]).await?;
    if !agents.contains(&(task.space_id, result.agent_id)) {
        Ok(RequestAfter::Withdraw)
    } else if task.result_version > result.version || task.state != "done" {
        Ok(RequestAfter::Stale)
    } else {
        Ok(RequestAfter::Reopen(
            reopened_result_waiter(write, request, holder).await?,
        ))
    }
}

pub(super) async fn preview_lines(
    write: &Write<'_>,
    caller: &Caller,
    plan: &TakeBackPlan,
) -> Result<Vec<Message>, PersonRequestError> {
    let person_ids: Vec<_> = plan
        .request
        .iter()
        .filter_map(|change| match change.after {
            RequestAfter::Reopen(waiter) => waiter,
            _ => None,
        })
        .chain(
            plan.remaining_verdict
                .iter()
                .map(|remaining| remaining.decided_by),
        )
        .map(|id| id.to_string())
        .collect();
    let names = people_names(write.transaction(), &caller.tenant_id, &person_ids).await?;
    let mut lines = vec![review_line(plan, &names)];
    if let Some(change) = &plan.request {
        lines.push(request_line(plan, change, &names)?);
    }
    if plan.leaves_returned {
        lines.push(message!(
            messages,
            "task-take-back-leaves-returned",
            task = task_key(plan)
        ));
    }
    if plan.task.result_version == plan.result.version && plan.task.state != "done" {
        lines.push(message!(
            messages,
            "request-take-back-keeps-attempt",
            task = task_key(plan),
            state = task_state(plan)
        ));
    }
    Ok(lines)
}

/// What the result's review reads once this verdict is gone.
fn review_line(plan: &TakeBackPlan, names: &HashMap<String, String>) -> Message {
    let version = Value::Count(plan.result.version);
    match &plan.remaining_verdict {
        Some(remaining) => message!(
            messages,
            "request-take-back-leaves",
            task = task_key(plan),
            version = version,
            verdict = Value::Text(remaining.verdict.clone()),
            who = name_of(names, remaining.decided_by),
            revision = Value::Text(remaining.sequence.to_string())
        ),
        None => message!(
            messages,
            "request-take-back-unreviews",
            task = task_key(plan),
            version = version
        ),
    }
}

fn request_line(
    plan: &TakeBackPlan,
    change: &VerdictRequestChange,
    names: &HashMap<String, String>,
) -> Result<Message, PersonRequestError> {
    let number = change.before.number.ok_or(PersonRequestError::NotFound)?;
    let request = Value::Text(format_key(KeyKind::Request, number));
    Ok(match change.after {
        RequestAfter::Reopen(Some(waiter)) => message!(
            messages,
            "request-take-back-reopens",
            request = request,
            person = name_of(names, waiter)
        ),
        RequestAfter::Reopen(None) => message!(
            messages,
            "request-take-back-reopens-unassigned",
            request = request
        ),
        RequestAfter::Stale if plan.task.result_version > change.before.target_version => message!(
            messages,
            "request-take-back-stale-version",
            request = request,
            task = task_key(plan),
            version = Value::Count(plan.task.result_version)
        ),
        RequestAfter::Stale => message!(
            messages,
            "request-take-back-stale-state",
            request = request,
            task = task_key(plan),
            state = task_state(plan)
        ),
        RequestAfter::Withdraw => message!(
            messages,
            "request-take-back-withdraws-result",
            request = request
        ),
        RequestAfter::StayResolved => message!(
            messages,
            "request-take-back-keeps-resolved",
            request = request
        ),
    })
}

fn name_of(names: &HashMap<String, String>, person: Uuid) -> Value {
    names.get(&person.to_string()).map_or_else(
        || unnamed_person("former"),
        |name| Value::Text(name.clone()),
    )
}

fn task_key(plan: &TakeBackPlan) -> Value {
    Value::Text(format_key(KeyKind::Task, plan.task.number))
}

fn task_state(plan: &TakeBackPlan) -> Value {
    let state = Value::Text(plan.task.state.clone());
    Value::Message(message!(messages, "request-task-state", state = state))
}

pub(super) async fn apply_plan(
    write: &Write<'_>,
    plan: &mut TakeBackPlan,
    actor: Uuid,
    now: i64,
) -> Result<Option<request::Model>, PersonRequestError> {
    let at = stored_time(now)?;
    let next_review = plan
        .remaining_verdict
        .as_ref()
        .map_or("unreviewed", |item| item.verdict.as_str());
    let next_review_at = plan.remaining_verdict.as_ref().map(|item| item.created_at);
    let results = TaskResultRepository::builder()
        .connection(write.transaction())
        .build();
    results
        .set_review(plan.result.id, next_review, next_review_at, at)
        .await?;
    plan.result.review_state = next_review.into();
    plan.result.review_changed_at = next_review_at;
    plan.result.updated_at = at;
    if plan.result.no_reviewer_yet
        && plan.relay.request_id.is_none()
        && plan.remaining_verdict.is_none()
        && plan.request.is_none()
    {
        results
            .set_no_reviewer_yet(plan.task.id, plan.result.version, false, at)
            .await?;
        plan.result.no_reviewer_yet = false;
    }
    let after = match &plan.request {
        Some(change) if change.after != RequestAfter::StayResolved => {
            Some(apply_request_change(write, change, actor, at).await?)
        }
        _ => None,
    };
    void_relay(write, plan.relay.clone(), actor, now).await?;
    Ok(after)
}

async fn apply_request_change(
    write: &Write<'_>,
    change: &VerdictRequestChange,
    actor: Uuid,
    at: DateTimeWithTimeZone,
) -> Result<request::Model, PersonRequestError> {
    let mut row = change.before.clone();
    apply_due_void(&mut row, change.holder);
    match change.after {
        RequestAfter::Stale => {
            row.status = "stale".into();
            row.waits_on = None;
            row.decided_at = Some(at);
        }
        RequestAfter::Withdraw => {
            row.waits_on = None;
            close_void(&mut row, actor);
            let id = actor.to_string();
            let name = people_names(
                write.transaction(),
                &row.tenant_id.to_string(),
                from_ref(&id),
            )
            .await?
            .remove(&id)
            .ok_or_else(|| anyhow::anyhow!("Not me actor name is missing"))?;
            apply_offer_void_meta(&mut row, at.to_utc(), Some(&name));
        }
        RequestAfter::Reopen(waiter) => row.waits_on = waiter,
        RequestAfter::StayResolved => {}
    }
    Ok(PersonRequestRepository::builder()
        .connection(write.transaction())
        .build()
        .update(row.into_active_model().reset_all())
        .await?)
}
