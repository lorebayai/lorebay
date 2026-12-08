use sea_orm::{ActiveModelTrait, IntoActiveModel};

use crate::domain::stored::{require_stored_id, stored_time};
use crate::entity::space_task;
use crate::operation::object_refs;
use crate::repository::TaskRepository;
use crate::{Caller, Write, WriteOperation};

use super::task_access::{TaskAction, check_task, claim_state_error};
use super::task_state::record_state_change;
use super::tasks::{TaskError, TaskRead, TaskTarget, full_task};
use super::time::now_millis;

pub async fn claim_task(
    write: &mut Write<'_>,
    caller: &Caller,
    target: TaskTarget<'_>,
) -> Result<TaskRead, TaskError> {
    write
        .begin_operation(caller, WriteOperation::ClaimTask, target.path_space)
        .await??;
    let agent = caller.agent()?.to_owned();
    let task = check_task(write.access(), caller, target.check(TaskAction::Claim)).await?;
    let original = task.clone();
    let mut task = task;
    match task.state.as_str() {
        "planned" => {
            let time = now_millis()?;
            record_state_change(&mut task, caller, time)?;
            task.state = "working".to_owned();
            task.person_id = require_stored_id(&caller.person_id)?;
            task.started_at = task.started_at.or(Some(stored_time(time)?));
        }
        "working" | "waiting" => {}
        _ => return Err(claim_state_error(&task, caller).into()),
    }
    task.holder = Some(agent.clone());
    task.agent_name = Some(agent);
    if task == original {
        let result = full_task(&caller.tenant_id, write.handle(), task, None).await?;
        write.finish_without_record();
        return Ok(result);
    }
    save_hold(write, &caller.tenant_id, task, WriteOperation::ClaimTask).await
}

pub async fn release_task(
    write: &mut Write<'_>,
    caller: &Caller,
    target: TaskTarget<'_>,
) -> Result<TaskRead, TaskError> {
    write
        .begin_operation(caller, WriteOperation::ReleaseTask, target.path_space)
        .await??;
    caller.agent()?;
    let mut task = check_task(write.access(), caller, target.check(TaskAction::Release)).await?;
    if task.work_recorded != 0 {
        return Err(TaskError::HasWork);
    }
    if task.planner_person_id.is_none() {
        task.planner_person_id = Some(task.person_id);
        task.planner_agent_name = caller.agent_name.clone();
    }
    task.state = "planned".to_owned();
    record_state_change(&mut task, caller, now_millis()?)?;
    task.holder = None;
    task.agent_name = None;
    task.state_reason = None;
    task.waiting_request_id = None;
    if let Some(planner) = &task.planner_person_id {
        task.person_id = *planner;
    }
    save_hold(write, &caller.tenant_id, task, WriteOperation::ReleaseTask).await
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
    let result = full_task(tenant, write.handle(), task, None).await?;
    write.record(operation, tenant, vec![refs]);
    Ok(result)
}
