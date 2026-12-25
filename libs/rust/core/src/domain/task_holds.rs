use lorebay_messages::{Value, message};
use sea_orm::{ActiveModelTrait, IntoActiveModel};
use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::key::{KeyKind, format_key};
use super::people::people_names;
use super::task_access::{TaskAction, check_task, claim_state_error};
use super::task_state::record_state_change;
use super::tasks::{TaskError, TaskRead, TaskTarget, ToolMarks, full_task};
use crate::domain::stored::{require_stored_id, stored_time};
use crate::entity::space_task;
use crate::events::REQUEST_STALE;
use crate::operation::object_refs;
use crate::repository::{PersonRequestRepository, TaskRepository, TaskResultRepository};
use crate::{Caller, Write, WriteOperation, messages};

/// The task snapshot returned by [`renew_task_claim`] and whether the caller holds its claim.
#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct TaskClaimRenewal {
    /// The current task snapshot with tool marks skipped.
    pub task: TaskRead,
    /// Whether the calling session holds this task's claim.
    pub renewed: bool,
}

pub async fn claim_task(
    write: &mut Write<'_>,
    caller: &Caller,
    target: TaskTarget<'_>,
) -> Result<TaskRead, TaskError> {
    let (agent, task) = begin_claim(write, caller, target).await?;
    let original = task.clone();
    let mut task = task;
    match task.state.as_str() {
        "planned" => {
            let time = write.now_millis()?;
            record_state_change(&mut task, caller, time)?;
            task.state = "working".to_owned();
            task.state_reason = None;
            task.person_id = require_stored_id(&caller.person_id)?;
            task.started_at = task.started_at.or(Some(stored_time(time)?));
            task.claimed_at = Some(stored_time(time)?);
        }
        "done" => claim_returned_task(write, caller, &mut task).await?,
        "working" | "waiting" => {}
        _ => return Err(claim_state_error(&task, caller).into()),
    }
    task.holder = Some(agent);
    task.agent_id = Some(agent);
    set_holding_session(&mut task, caller);
    let unchanged = task == original;
    if matches!(original.state.as_str(), "planned" | "done") {
        task.claim_lapsed_at = None;
        task.lapsed_holder = None;
    }

    super::task_leases::renew(write, caller, &mut task).await?;
    if matches!(original.state.as_str(), "planned" | "done") {
        let now = write.now_millis()?;
        let before = super::task_leases::current_flags(write, &original, now).await?;
        super::task_leases::flag_event(write, &caller.tenant_id, &task, &before, now).await?;
    }
    let session_moved = original.holder != Some(agent)
        || original
            .holding_sign_in_id
            .zip(original.holding_session_key.as_deref())
            != caller.holding_session();
    if unchanged {
        let result = full_task(
            (write.state(), caller, ToolMarks::Fill),
            write.handle(),
            task,
            None,
            (
                write.now_millis()?,
                write.pick_now().await?,
                write.task_settings(),
            ),
        )
        .await?;
        write.finish_without_record();
        return Ok(result);
    }
    if session_moved {
        write.queue_arrival_move(&task);
    }
    save_hold(write, caller, task, &original.state).await
}

/// Renews the task's claim lease only when the calling session holds it, leaving other tasks and `quiet` untouched.
/// The answer carries no tool marks.
pub async fn renew_task_claim(
    write: &mut Write<'_>,
    caller: &Caller,
    target: TaskTarget<'_>,
) -> Result<TaskClaimRenewal, TaskError> {
    let (agent, mut task) = begin_claim(write, caller, target).await?;
    if task.state == "done" {
        return Err(claim_state_error(&task, caller).into());
    }
    let same_session = task.holder == Some(agent)
        && task
            .holding_sign_in_id
            .zip(task.holding_session_key.as_deref())
            == caller.holding_session();
    let renewed = matches!(task.state.as_str(), "working" | "waiting") && same_session;
    if renewed {
        super::task_leases::renew_lease_only(write, caller, &mut task).await?;
    }
    let result = full_task(
        (write.state(), caller, ToolMarks::Skip),
        write.handle(),
        task,
        None,
        (
            write.now_millis()?,
            write.pick_now().await?,
            write.task_settings(),
        ),
    )
    .await?;
    write.finish_without_record();
    Ok(TaskClaimRenewal::builder()
        .task(result)
        .renewed(renewed)
        .build())
}

pub(super) fn set_holding_session(task: &mut space_task::Model, caller: &Caller) {
    let held = caller.holding_session();
    task.holding_sign_in_id = held.map(|(id, _)| id);
    task.holding_session_key = held.map(|(_, key)| key.to_owned());
}

async fn begin_claim(
    write: &mut Write<'_>,
    caller: &Caller,
    target: TaskTarget<'_>,
) -> Result<(Uuid, space_task::Model), TaskError> {
    write
        .begin_operation(caller, WriteOperation::ClaimTask, target.into())
        .await??;
    let agent = require_stored_id(caller.agent()?)?;
    let task = check_task(write.access(), caller, target.check(TaskAction::Claim)).await?;
    Ok((agent, task))
}

async fn save_hold(
    write: &mut Write<'_>,
    caller: &Caller,
    task: space_task::Model,
    before: &str,
) -> Result<TaskRead, TaskError> {
    let mut refs = object_refs("task", task.id, Some(task.space_id));
    refs.version = (task.result_version > 0).then_some(task.result_version);
    let task = TaskRepository::builder()
        .connection(write.transaction())
        .build()
        .update(task.into_active_model().reset_all())
        .await?;
    let metadata = [
        ("before".into(), serde_json::json!(before)),
        ("after".into(), serde_json::json!(task.state)),
    ]
    .into();
    let result = full_task(
        (write.state(), caller, ToolMarks::Fill),
        write.handle(),
        task,
        None,
        (
            write.now_millis()?,
            write.pick_now().await?,
            write.task_settings(),
        ),
    )
    .await?;
    write.record_metadata(
        WriteOperation::ClaimTask,
        &caller.tenant_id,
        vec![refs],
        metadata,
    );
    Ok(result)
}

async fn claim_returned_task(
    write: &mut Write<'_>,
    caller: &Caller,
    task: &mut space_task::Model,
) -> Result<(), TaskError> {
    let latest = TaskResultRepository::builder()
        .connection(write.transaction())
        .build()
        .by_task_version(task.id, task.result_version)
        .await?;
    if !latest
        .as_ref()
        .is_some_and(|row| row.review_state == "changes_requested")
    {
        return Err(claim_state_error(task, caller).into());
    }
    let caller_person = require_stored_id(&caller.person_id)?;
    if task.person_id != caller_person {
        let mut names = people_names(
            write.transaction(),
            &caller.tenant_id,
            &[task.person_id.to_string()],
        )
        .await?;
        let sponsor = names
            .remove(&task.person_id.to_string())
            .ok_or_else(|| anyhow::anyhow!("Missing task sponsor name"))?;
        let key = format_key(KeyKind::Task, task.number);
        return Err(TaskError::OtherSponsor(message!(
            messages,
            "task-other-sponsor",
            sponsor = Value::Text(sponsor),
            task = Value::Text(key)
        )));
    }
    let time = write.now_millis()?;
    stale_open_result_request(write, caller, task, time).await?;
    record_state_change(task, caller, time)?;
    task.state = "working".to_owned();
    task.state_reason = None;
    task.ended_at = None;
    task.result_headline = None;
    task.result_changed_at = None;
    task.claimed_at = Some(stored_time(time)?);
    Ok(())
}

async fn stale_open_result_request(
    write: &mut Write<'_>,
    caller: &Caller,
    task: &space_task::Model,
    time: i64,
) -> Result<(), TaskError> {
    let Some(mut req) = PersonRequestRepository::builder()
        .connection(write.transaction())
        .build()
        .lock_open_result_for_task(task.id)
        .await?
    else {
        return Ok(());
    };
    req.status = "stale".into();
    req.decided_at = Some(stored_time(time)?);
    req.open_task_id = None;
    let saved = PersonRequestRepository::builder()
        .connection(write.transaction())
        .build()
        .update(req.into_active_model().reset_all())
        .await?;
    let (refs, mut metadata) = super::request_decide::event_parts(&saved, "pending");
    metadata.insert("version".into(), serde_json::json!(task.result_version));
    write.record_kind_metadata(
        WriteOperation::ClaimTask,
        REQUEST_STALE,
        &caller.tenant_id,
        (refs, metadata),
    );
    Ok(())
}
