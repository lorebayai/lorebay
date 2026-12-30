use std::collections::BTreeMap;

use lorebay_messages::message;
use lorebay_types::Secret;
use sea_orm::sea_query::LockType;
use serde::{Deserialize, Serialize};
use serde_json::json;
use typed_builder::TypedBuilder;
use utoipa::ToSchema;
use uuid::Uuid;

use super::PersonRequestError;
use super::id::encode_task_id;
use super::key::{KeyKind, format_key};
use super::person_requests::unknown_request;
use super::request_arrivals::queue_verdict_taken_back;
use super::request_ask::invalid;
use super::request_not_me::{confirm_void_preview, decision_noun, own_decision, parse_decision_id};
use super::request_relays::{RelayAct, RelayTarget, relay_gate, relay_words};
use super::request_routing::lock_request_space;
use super::short_links::{LinkKind, short_link};
use super::space_access::{SpaceAccessError, WRITE_ROLES};
use super::stored::{require_stored_id, stored_time};
use super::task_access::TaskAccessError;
use super::task_results::build_result_versions;
use super::task_review::TaskReviewState;
use super::task_verdicts::{TaskVerdict, reachability_precheck, verdict_task_ref};
use super::tasks::{TaskError, TaskTarget, readable_task};
use super::verdict_not_me::{RequestAfter, TakeBackPlan, apply_plan, build_plan, preview_lines};
use crate::entity::{
    space_person_request, space_request_relay, space_task, space_task_result, space_task_verdict,
};
use crate::repository::{
    PersonRequestRepository, RequestRelayRepository, TaskRepository, TaskResultRepository,
    TaskVerdictRepository,
};
use crate::{
    CallTarget, Caller, LibraryState, OperationHandle, SpaceEntry, TASK_VERDICT_VOIDED, TargetKind,
    Write, WriteOperation, messages, open_space,
};

#[derive(Clone, Debug, Deserialize, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
#[serde(deny_unknown_fields)]
pub struct NotMeTaskInput {
    pub decision: String,
    #[builder(default = None)]
    pub quote: Option<String>,
    #[builder(default = None)]
    pub confirm: Option<bool>,
    #[builder(default = None)]
    pub preview: Option<Vec<String>>,
}

#[derive(Clone, Debug, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct NotMeTaskOutcome {
    pub outcome: String,
    pub task_id: Secret<String>,
    pub key: String,
    pub short_link: Option<String>,
    pub title: String,
    pub decision: String,
    pub version: i64,
    pub review: TaskReviewState,
    pub review_words: String,
    pub review_revision: i64,
    pub verdicts: Vec<TaskVerdict>,
}

/// Previews taking back a relayed verdict that resolved no request, then voids it only on a matching confirmation.
pub async fn not_me_task(
    write: &mut Write<'_>,
    caller: &Caller,
    target: TaskTarget<'_>,
    input: NotMeTaskInput,
) -> Result<NotMeTaskOutcome, PersonRequestError> {
    write
        .begin_operation(caller, WriteOperation::NotMeTask, target.into())
        .await??;
    let decision = parse_decision_id(&input.decision)?;
    let task = lock_task(write, caller, target).await?;
    let (verdict, result) = verdict_result(write.handle(), &task, decision).await?;
    let parent = earlier_void(write, &result).await?;
    let actor = require_stored_id(caller.person_id())?;
    let relay = lock_own_relay(write, &verdict, actor).await?;
    let mut plan = build_plan(write, task, result, relay, parent).await?;
    confirm_take_back(write, caller, &plan, input).await?;
    let now = write.now_millis()?;
    let after = apply_plan(write, &mut plan, actor, now).await?;
    record_take_back(write, caller, &plan, after.as_ref());
    queue_verdict_taken_back(
        write,
        (&plan.task, &plan.result),
        (decision, actor),
        stored_time(now)?,
    );
    take_back_outcome(
        write.handle(),
        (write.state(), caller),
        (&plan.task, plan.result),
        decision,
    )
    .await
}

/// Rebuilds a confirmed take-back receipt for the recorded person and the verdict's actual result version.
pub async fn read_task_take_back(
    state: &LibraryState,
    caller: &Caller,
    task_id: &str,
    decision: Uuid,
) -> Result<NotMeTaskOutcome, PersonRequestError> {
    state
        .run_read(
            caller,
            "get_task",
            CallTarget::Object(TargetKind::Task, task_id),
            async |handle| {
                let task = readable_task(handle, caller, task_id)
                    .await
                    .map_err(task_error)?;
                let (_, result) = verdict_result(handle, &task, decision).await?;
                let actor = require_stored_id(caller.person_id())?;
                let owns_void = RequestRelayRepository::builder()
                    .connection(handle.transaction())
                    .build()
                    .by_ids(task.tenant_id, &[decision])
                    .await?
                    .into_iter()
                    .any(|row| {
                        row.person_id == actor
                            && row.voided_by == Some(actor)
                            && row.request_id.is_none()
                    });
                if !owns_void {
                    return Err(PersonRequestError::NotFound);
                }
                take_back_outcome(handle, (state, caller), (&task, result), decision).await
            },
        )
        .await
}

async fn lock_task(
    write: &Write<'_>,
    caller: &Caller,
    target: TaskTarget<'_>,
) -> Result<space_task::Model, PersonRequestError> {
    let (task, space) = reachability_precheck(write, caller, target)
        .await
        .map_err(task_access)?;
    let authorized = lock_request_space(write, caller, &space.to_string(), WRITE_ROLES)
        .await
        .map_err(unknown_request)?;
    open_space(write, space, SpaceEntry::Target(authorized.role)).await?;
    TaskRepository::builder()
        .connection(write.transaction())
        .build()
        .lock_by_id_with(&task.to_string(), LockType::NoKeyUpdate)
        .await?
        .ok_or(PersonRequestError::NotFound)
}

async fn verdict_result(
    handle: OperationHandle<'_>,
    task: &space_task::Model,
    decision: Uuid,
) -> Result<(space_task_verdict::Model, space_task_result::Model), PersonRequestError> {
    let verdict = TaskVerdictRepository::builder()
        .connection(handle.transaction())
        .build()
        .by_id(decision)
        .await?
        .ok_or(PersonRequestError::NotFound)?;
    let result = TaskResultRepository::builder()
        .connection(handle.transaction())
        .build()
        .by_id(verdict.task_result_id)
        .await?
        .filter(|row| row.task_id == task.id)
        .ok_or(PersonRequestError::NotFound)?;
    Ok((verdict, result))
}

async fn earlier_void(
    write: &Write<'_>,
    result: &space_task_result::Model,
) -> Result<Option<(space_person_request::Model, Uuid)>, PersonRequestError> {
    let Some(row) = PersonRequestRepository::builder()
        .connection(write.transaction())
        .build()
        .lock_latest_result_for_task_version(result.task_id, result.version)
        .await?
        .filter(|row| row.status == "resolved")
    else {
        return Ok(None);
    };
    let Some(decision) = row.decision_id else {
        return Ok(None);
    };
    let earlier = RequestRelayRepository::builder()
        .connection(write.transaction())
        .build()
        .peek(row.id, decision)
        .await?
        .filter(|relay| relay.voided_at.is_some());
    Ok(earlier.map(|relay| (row, relay.person_id)))
}

async fn lock_own_relay(
    write: &Write<'_>,
    verdict: &space_task_verdict::Model,
    actor: Uuid,
) -> Result<space_request_relay::Model, PersonRequestError> {
    let relay = RequestRelayRepository::builder()
        .connection(write.transaction())
        .build()
        .locked_by_id(verdict.tenant_id, verdict.id)
        .await?;
    if relay.is_none() && verdict.decided_by == actor {
        let operation = match verdict.verdict.as_str() {
            "accepted" => "accept_task",
            "changes_requested" => "return_task",
            _ => "decline_task",
        };
        return Err(own_decision(decision_noun(
            ("result", None),
            Some(operation),
        )));
    }
    let relay = relay
        .filter(|row| row.person_id == actor)
        .ok_or(PersonRequestError::NotFound)?;
    if relay.voided_at.is_some() {
        return Err(PersonRequestError::AlreadyVoided);
    }
    if relay.request_id.is_some() {
        return Err(invalid(
            "decision",
            message!(messages, "task-take-back-use-request"),
        ));
    }
    Ok(relay)
}

async fn confirm_take_back(
    write: &Write<'_>,
    caller: &Caller,
    plan: &TakeBackPlan,
    input: NotMeTaskInput,
) -> Result<(), PersonRequestError> {
    let target = RelayTarget::Result {
        task: &plan.task,
        version: plan.result.version,
        request: None,
    };
    let sign_in = relay_gate(
        write,
        caller,
        target,
        (input.quote.is_some(), RelayAct::TakeBack),
    )
    .await?;
    let preview = preview_lines(write, caller, plan).await?;
    let noun = decision_noun(("result", None), Some(&plan.relay.operation));
    confirm_void_preview(write, (input.confirm, input.preview), noun, preview, None)?;
    relay_words(
        write,
        caller,
        target,
        (sign_in, input.quote, RelayAct::TakeBack),
    )
    .await?;
    Ok(())
}

fn record_take_back(
    write: &mut Write<'_>,
    caller: &Caller,
    plan: &TakeBackPlan,
    after: Option<&space_person_request::Model>,
) {
    let mut metadata = BTreeMap::from([
        ("decision".into(), json!(plan.relay.id)),
        ("version_id".into(), json!(plan.result.id)),
        ("agent".into(), json!(plan.relay.agent_id)),
    ]);
    if let Some((after, change)) = after.zip(plan.request.as_ref()) {
        if matches!(change.after, RequestAfter::Reopen | RequestAfter::Stale) {
            metadata.insert("request".into(), json!(after.id));
        }
        metadata.insert(
            "request_people".into(),
            json!(
                [
                    Some(after.requested_by),
                    change.before.waits_on,
                    Some(change.holder),
                ]
                .into_iter()
                .flatten()
                .collect::<Vec<_>>()
            ),
        );
    }
    let refs = verdict_task_ref(&plan.task, plan.result.version);
    write.record_kind_metadata(
        WriteOperation::NotMeTask,
        TASK_VERDICT_VOIDED,
        &caller.tenant_id,
        (vec![refs], metadata),
    );
}

async fn take_back_outcome(
    handle: OperationHandle<'_>,
    (state, caller): (&LibraryState, &Caller),
    (task, result): (&space_task::Model, space_task_result::Model),
    decision: Uuid,
) -> Result<NotMeTaskOutcome, PersonRequestError> {
    let mut versions = build_result_versions(handle, (state, caller), task, vec![result])
        .await
        .map_err(task_error)?;
    let mut version = versions.pop().ok_or(PersonRequestError::NotFound)?;
    version
        .verdicts
        .sort_unstable_by_key(|verdict| verdict.sequence);
    Ok(NotMeTaskOutcome::builder()
        .outcome("done")
        .task_id(Secret::from(encode_task_id(task.random_id)))
        .key(format_key(KeyKind::Task, task.number))
        .short_link(short_link(
            state.settings(),
            LinkKind::Task,
            &task.link_token,
        ))
        .title(task.title.clone())
        .decision(decision.to_string())
        .version(version.version)
        .review(version.review)
        .review_words(version.review_words)
        .review_revision(version.review_revision)
        .verdicts(version.verdicts)
        .build())
}

fn task_access(error: TaskAccessError) -> PersonRequestError {
    match error {
        TaskAccessError::NotFound | TaskAccessError::Space(SpaceAccessError::NotFound) => {
            PersonRequestError::NotFound
        }
        TaskAccessError::Space(error) => error.into(),
        error => error.into(),
    }
}

fn task_error(error: TaskError) -> PersonRequestError {
    match error {
        TaskError::NotFound => PersonRequestError::NotFound,
        TaskError::Access(error) => task_access(error),
        TaskError::Caller(error) => error.into(),
        TaskError::Database(error) => error.into(),
        error => PersonRequestError::Internal(error.into()),
    }
}
