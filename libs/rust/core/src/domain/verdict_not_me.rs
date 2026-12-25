use std::collections::HashMap;

use lorebay_messages::{Message, Value, message};
use sea_orm::{ActiveModelTrait, IntoActiveModel};
use uuid::Uuid;

use super::key::{KeyKind, format_key};
use super::people::people_names;
use super::request_decide::unnamed_person;
use super::request_not_me::{
    NotMeStep, apply_due_void, finish_preview_not_me, not_me_result, prepare_preview_not_me,
    record_void,
};
use super::stored::stored_time;
use super::task_verdicts::standing_verdicts_for_result;
use super::{DecidedRequest, NotMeRequestInput, PersonRequestError};
use crate::entity::{
    space_person_request as request, space_request_relay as relay, space_task,
    space_task_result as result, space_task_verdict as verdict,
};
use crate::repository::{PersonRequestRepository, TaskRepository, TaskResultRepository};
use crate::{Caller, Write, messages};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum RequestAfter {
    Reopen,
    Stale,
    StayResolved,
}

struct TakeBackPlan {
    task: space_task::Model,
    result: result::Model,
    request: request::Model,
    relay: relay::Model,
    remaining_verdict: Option<verdict::Model>,
    request_after: RequestAfter,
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
    let plan = build_plan(write, prep.row, prep.relay).await?;
    let preview = preview_lines(write, caller, &plan).await?;
    let removed = finish_preview_not_me(
        write,
        caller,
        (&plan.request, &plan.relay, prep.sign_in),
        input,
        preview,
    )
    .await?;
    apply_plan(write, caller, plan, removed).await
}

async fn build_plan(
    write: &Write<'_>,
    request: request::Model,
    relay: relay::Model,
) -> Result<TakeBackPlan, PersonRequestError> {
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
    let (standing, _) = standing_verdicts_for_result(write.transaction(), result.id).await?;
    let remaining_verdict = standing.into_iter().rfind(|item| item.id != relay.id);
    let request_after = if remaining_verdict.is_some() {
        RequestAfter::StayResolved
    } else if task.result_version > request.target_version || task.state != "done" {
        RequestAfter::Stale
    } else {
        RequestAfter::Reopen
    };
    Ok(TakeBackPlan {
        task,
        result,
        request,
        relay,
        remaining_verdict,
        request_after,
    })
}

async fn preview_lines(
    write: &Write<'_>,
    caller: &Caller,
    plan: &TakeBackPlan,
) -> Result<Vec<Message>, PersonRequestError> {
    let mut person_ids = vec![plan.relay.person_id.to_string()];
    if let Some(remaining) = &plan.remaining_verdict {
        person_ids.push(remaining.decided_by.to_string());
    }
    let names = people_names(write.transaction(), &caller.tenant_id, &person_ids).await?;
    let mut lines = vec![review_line(plan, &names), request_line(plan, &names)?];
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
            who = name_of(names, remaining.decided_by)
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
    names: &HashMap<String, String>,
) -> Result<Message, PersonRequestError> {
    let number = plan.request.number.ok_or(PersonRequestError::NotFound)?;
    let request = Value::Text(format_key(KeyKind::Request, number));
    Ok(match plan.request_after {
        RequestAfter::Reopen => message!(
            messages,
            "request-take-back-reopens",
            request = request,
            person = name_of(names, plan.relay.person_id)
        ),
        RequestAfter::Stale if plan.task.result_version > plan.request.target_version => message!(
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

async fn apply_plan(
    write: &mut Write<'_>,
    caller: &Caller,
    plan: TakeBackPlan,
    removed: Vec<String>,
) -> Result<DecidedRequest, PersonRequestError> {
    let now = write.now_millis()?;
    let now_db = stored_time(now)?;
    let next_review = plan
        .remaining_verdict
        .as_ref()
        .map_or("unreviewed", |item| item.verdict.as_str());
    let next_review_at = plan.remaining_verdict.as_ref().map(|item| item.created_at);
    TaskResultRepository::builder()
        .connection(write.transaction())
        .build()
        .set_review(plan.result.id, next_review, next_review_at, now_db)
        .await?;
    let after = if plan.request_after == RequestAfter::StayResolved {
        plan.request.clone()
    } else {
        let mut updated = plan.request.clone();
        apply_due_void(&mut updated, plan.relay.person_id);
        if plan.request_after == RequestAfter::Stale {
            updated.status = "stale".into();
            updated.waits_on = None;
            updated.decided_at = Some(now_db);
        }
        PersonRequestRepository::builder()
            .connection(write.transaction())
            .build()
            .update(updated.into_active_model().reset_all())
            .await?
    };
    record_void(write, caller, (&plan.request, &after), (plan.relay, now)).await?;
    not_me_result(write, caller, &after, removed).await
}
