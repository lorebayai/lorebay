use std::collections::HashMap;

use sea_orm::{ActiveModelTrait, IntoActiveModel};
use uuid::Uuid;

use super::key::{KeyKind, format_key};
use super::people::people_names;
use super::request_decide::lock_decision_target;
use super::request_not_me::{
    NotMeStep, apply_due_void, decision_noun, locked_relay, not_me_result, record_void,
};
use super::request_relays::{RelayAct, RelayTarget, relay_gate, relay_words};
use super::stored::{require_stored_id, stored_time};
use super::{DecidedRequest, NotMeRequestInput, PersonRequestError};
use crate::entity::{
    space_person_request as request, space_request_relay as relay, space_task,
    space_task_result as result, space_task_verdict as verdict,
};
use crate::repository::{
    PersonRequestRepository, RequestRelayRepository, TaskRepository, TaskResultRepository,
    TaskVerdictRepository,
};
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
    let (row, _) = lock_decision_target(write, caller, target).await?;
    let relay = locked_relay(write, caller, row.id, recorded).await?;
    if row.kind != "result" || row.from_task_id.is_none() {
        return Err(PersonRequestError::NotFound);
    }
    if step != NotMeStep::Void {
        let field = if step == NotMeStep::Hold {
            "hold"
        } else {
            "undo"
        };
        return Err(super::request_ask::invalid(
            field,
            "A verdict cannot be held or undone; confirm its preview to take it back.",
        ));
    }
    let sign_in = relay_gate(
        write,
        caller,
        RelayTarget::Request(&row),
        (input.quote.is_some(), RelayAct::TakeBack),
    )
    .await?;
    let plan = build_plan(write, row, relay).await?;
    let preview = preview_lines(write, caller, &plan).await?;
    let noun = decision_noun(Some(&plan.relay.operation));
    if input.confirm != Some(true) || input.preview.is_none() {
        return Err(PersonRequestError::ConfirmRequired { noun, preview });
    }
    if input.preview.as_deref() != Some(preview.as_slice()) {
        return Err(PersonRequestError::PreviewChanged { noun, preview });
    }
    let words = relay_words(
        write,
        caller,
        RelayTarget::Request(&plan.request),
        (sign_in, input.quote, RelayAct::TakeBack),
    )
    .await?;
    let removed = words.map_or_else(Vec::new, |words| words.removed);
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
    let all = TaskVerdictRepository::builder()
        .connection(write.transaction())
        .build()
        .for_results(&[result.id])
        .await?;
    if !all.iter().any(|item| item.id == relay.id) {
        return Err(PersonRequestError::NotFound);
    }
    let ids: Vec<Uuid> = all.iter().map(|item| item.id).collect();
    let relays: HashMap<Uuid, relay::Model> = RequestRelayRepository::builder()
        .connection(write.transaction())
        .build()
        .by_ids(&ids)
        .await?
        .into_iter()
        .map(|row| (row.id, row))
        .collect();
    let remaining_verdict = all.into_iter().rfind(|item| {
        item.id != relay.id
            && relays
                .get(&item.id)
                .is_none_or(|row| row.voided_at.is_none())
    });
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
    let _ = require_stored_id(caller.person_id())?;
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
    let after = match plan.request_after {
        RequestAfter::Reopen => {
            let mut updated = plan.request.clone();
            apply_due_void(&mut updated, plan.relay.person_id);
            PersonRequestRepository::builder()
                .connection(write.transaction())
                .build()
                .update(updated.into_active_model().reset_all())
                .await?
        }
        RequestAfter::Stale => {
            let mut updated = plan.request.clone();
            apply_due_void(&mut updated, plan.relay.person_id);
            updated.status = "stale".into();
            updated.waits_on = None;
            updated.decided_at = Some(now_db);
            PersonRequestRepository::builder()
                .connection(write.transaction())
                .build()
                .update(updated.into_active_model().reset_all())
                .await?
        }
        RequestAfter::StayResolved => plan.request.clone(),
    };
    record_void(write, caller, (&plan.request, &after), (plan.relay, now)).await?;
    not_me_result(write, caller, &after, removed).await
}
