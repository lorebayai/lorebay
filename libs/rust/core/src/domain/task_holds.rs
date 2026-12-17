use sea_orm::{ActiveModelTrait, IntoActiveModel};
use uuid::Uuid;

use super::request_arrivals::restamp_task_arrivals;
use super::task_access::{TaskAction, check_task, claim_state_error};
use super::task_state::record_state_change;
use super::tasks::{TaskError, TaskRead, TaskTarget, full_task};
use crate::domain::stored::{require_stored_id, stored_time};
use crate::entity::space_task;
use crate::operation::object_refs;
use crate::repository::TaskRepository;
use crate::{Caller, Write, WriteOperation};

pub async fn claim_task(
    write: &mut Write<'_>,
    caller: &Caller,
    target: TaskTarget<'_>,
) -> Result<TaskRead, TaskError> {
    let (agent, task) = begin_claim(write, caller, target).await?;
    let original = task.clone();
    let mut task = task;
    let time = write.now_millis()?;
    prepare_claim(&mut task, caller, agent, time)?;
    let unchanged = task == original;
    let _ = super::task_leases::renew(write, caller, &mut task).await?;
    if original.state == "planned" {
        super::task_leases::flag_event(
            write,
            &caller.tenant_id,
            &task,
            &super::task_leases::flags(&original, write.now_millis()?),
            write.now_millis()?,
        )?;
    }
    let task_id = task.id;
    let session_moved = original
        .holding_sign_in_id
        .zip(original.holding_session_key.as_deref())
        != caller.holding_session();
    if unchanged {
        let result = full_task(
            &caller.tenant_id,
            write.handle(),
            task,
            None,
            (write.now_millis()?, write.task_timers().claim_lease),
        )
        .await?;
        write.finish_without_record();
        return Ok(result);
    }
    let result = save_hold(write, &caller.tenant_id, task, WriteOperation::ClaimTask).await?;
    if session_moved {
        restamp_task_arrivals(
            write.transaction(),
            require_stored_id(&caller.tenant_id)?,
            task_id,
        )
        .await?;
    }
    Ok(result)
}

fn prepare_claim(
    task: &mut space_task::Model,
    caller: &Caller,
    agent: uuid::Uuid,
    time: i64,
) -> Result<(), TaskError> {
    match task.state.as_str() {
        "planned" => {
            record_state_change(task, caller, time)?;
            task.state = "working".to_owned();
            task.state_reason = None;
            task.person_id = require_stored_id(&caller.person_id)?;
            task.started_at = task.started_at.or(Some(stored_time(time)?));
            task.claimed_at = Some(stored_time(time)?);
            task.claim_lapsed_at = None;
            task.lapsed_holder = None;
        }
        "working" | "waiting" => {}
        _ => return Err(claim_state_error(task, caller).into()),
    }
    task.holder = Some(agent);
    task.agent_id = Some(agent);
    set_holding_session(task, caller);
    Ok(())
}

/// Renews the task's claim lease only when the calling session holds it, leaving other tasks and `quiet` untouched.
pub async fn renew_task_claim(
    write: &mut Write<'_>,
    caller: &Caller,
    target: TaskTarget<'_>,
) -> Result<TaskRead, TaskError> {
    let (agent, mut task) = begin_claim(write, caller, target).await?;
    let same_session = task.holder == Some(agent)
        && task
            .holding_sign_in_id
            .zip(task.holding_session_key.as_deref())
            == caller.holding_session();
    if matches!(task.state.as_str(), "working" | "waiting") && same_session {
        super::task_leases::renew_lease_only(write, caller, &mut task).await?;
    }
    let result = full_task(
        &caller.tenant_id,
        write.handle(),
        task,
        None,
        (write.now_millis()?, write.task_timers().claim_lease),
    )
    .await?;
    write.finish_without_record();
    Ok(result)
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
    tenant: &str,
    task: space_task::Model,
    operation: WriteOperation,
) -> Result<TaskRead, TaskError> {
    let mut refs = object_refs("task", task.id, Some(task.space_id));
    refs.version = (task.result_version > 0).then_some(task.result_version);
    let task = TaskRepository::builder()
        .connection(write.transaction())
        .build()
        .update(task.into_active_model().reset_all())
        .await?;
    let result = full_task(
        tenant,
        write.handle(),
        task,
        None,
        (write.now_millis()?, write.task_timers().claim_lease),
    )
    .await?;
    write.record(operation, tenant, vec![refs]);
    Ok(result)
}
