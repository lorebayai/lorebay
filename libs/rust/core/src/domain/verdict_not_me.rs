use sea_orm::{ActiveModelTrait, IntoActiveModel};

use super::key::{KeyKind, format_key};
use super::people::people_names;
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
use crate::{Caller, Write};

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
) -> Result<Vec<String>, PersonRequestError> {
    let mut person_ids = vec![plan.relay.person_id.to_string()];
    if let Some(remaining) = &plan.remaining_verdict {
        person_ids.push(remaining.decided_by.to_string());
    }
    let names = people_names(write.transaction(), &caller.tenant_id, &person_ids).await?;
    let person = names
        .get(&plan.relay.person_id.to_string())
        .map(String::as_str)
        .unwrap_or("the decider");
    let task_key = format_key(KeyKind::Task, plan.task.number);
    let version = plan.result.version;
    let first = match &plan.remaining_verdict {
        Some(remaining) => {
            let who = names
                .get(&remaining.decided_by.to_string())
                .map(String::as_str)
                .unwrap_or("Someone");
            let verb = match remaining.verdict.as_str() {
                "accepted" => "accepted",
                "changes_requested" => "returned",
                _ => "declined",
            };
            format!("Leaves {task_key}'s v{version} {verb} by {who}")
        }
        None => format!("Makes {task_key}'s v{version} unreviewed again"),
    };
    let req_key = format_key(
        KeyKind::Request,
        plan.request.number.ok_or(PersonRequestError::NotFound)?,
    );
    let second = match plan.request_after {
        RequestAfter::Reopen => format!("Reopens {req_key} waiting on {person}"),
        RequestAfter::Stale if plan.task.result_version > plan.request.target_version => {
            format!(
                "Marks {req_key} stale, since {task_key} is at v{}",
                plan.task.result_version
            )
        }
        RequestAfter::Stale => {
            format!(
                "Marks {req_key} stale, since {task_key} is {}",
                plan.task.state
            )
        }
        RequestAfter::StayResolved => format!("Keeps {req_key} resolved"),
    };
    let mut lines = vec![first, second];
    if plan.task.result_version == plan.result.version && plan.task.state != "done" {
        lines.push(format!(
            "Keeps the next attempt on {task_key} ({})",
            plan.task.state
        ));
    }
    Ok(lines)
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
