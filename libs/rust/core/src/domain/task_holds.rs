use std::collections::BTreeMap;
use std::slice::from_ref;

use lorebay_messages::{Value, message};
use sea_orm::{ActiveModelTrait, DatabaseTransaction, DbErr, IntoActiveModel};
use serde_json::{Map, Value as JsonValue, json};
use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::agent_names::{agent_name, stored_agent_names};
use super::key::{KeyKind, format_key};
use super::live::can_read_live_task;
use super::people::people_names;
use super::request_decide::{end_offer_rows, pending_offers};
use super::space_access::WRITE_ROLES;
use super::space_state::{SpaceEntry, open_space};
use super::task_access::{TaskAction, check_task_party, claim_state_error};
use super::task_leases::{
    current_claim, current_flags, flag_event, reconcile_wait, renew, renew_lease_only,
    require_live_claim, settle_task_voids,
};
use super::task_offers::{latest_offer, taker};
use super::task_state::{record_goal_states, record_state_change};
use super::tasks::{TaskError, TaskRead, TaskTarget, ToolMarks, full_task};
use crate::StoredReason;
use crate::domain::stored::{require_stored_id, stored_time};
use crate::entity::space_task;
use crate::events::REQUEST_STALE;
use crate::operation::object_refs;
use crate::repository::{
    MemberRepository, PersonRequestRepository, TaskRepository, TaskResultRepository,
};
use crate::{Caller, SpaceRole, Write, WriteOperation, messages};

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
    claim_locked(write, caller, agent, task).await
}

/// Claims a task, or takes over another agent's Working task once its claim has lapsed.
pub async fn take_over_task(
    write: &mut Write<'_>,
    caller: &Caller,
    target: TaskTarget<'_>,
) -> Result<TaskRead, TaskError> {
    write
        .begin_operation(caller, WriteOperation::ClaimTask, target.into())
        .await??;
    let agent = require_stored_id(caller.agent()?)?;
    let (mut task, role) =
        check_task_party(write.access(), caller, target.check(TaskAction::Claim)).await?;
    open_space(write, task.space_id, SpaceEntry::Target(role)).await?;
    let held_by_other =
        matches!(task.state.as_str(), "working" | "waiting") && task.holder != Some(agent);
    if held_by_other {
        let now = write.now_millis()?;
        reconcile_wait(write, &mut task, now).await?;
        require_live_claim(write, caller, &task, now).await?;
        let lapsed = current_claim(write, &task, now)
            .await?
            .is_some_and(|claim| claim.is_lapsed);
        if task.state == "working" && lapsed {
            return finish_take_over(write, caller, task, (agent, now)).await;
        }
    }
    let (task, _) = super::task_access::check_task_with_goal(
        write.access(),
        caller,
        target.check(TaskAction::Claim),
        &[],
    )
    .await?;
    claim_locked(write, caller, agent, task).await
}

async fn finish_take_over(
    write: &mut Write<'_>,
    caller: &Caller,
    mut task: space_task::Model,
    (agent, now): (Uuid, i64),
) -> Result<TaskRead, TaskError> {
    let previous_person = task.person_id;
    let before_state = task.state.clone();
    task.person_id = require_stored_id(caller.person_id())?;
    task.holder = Some(agent);
    task.agent_id = Some(agent);
    set_holding_session(&mut task, caller);
    task.claimed_at = Some(stored_time(now)?);
    // Save before renew, because reconcile_wait reloads the row and would restore the old holder.
    let mut task = update_task(write, task).await?;
    renew(write, caller, &mut task).await?;
    PersonRequestRepository::builder()
        .connection(write.transaction())
        .build()
        .close_batch(task.id)
        .await?;
    write.queue_arrival_move(&task);
    let recipients: Vec<_> = (previous_person != task.person_id)
        .then_some(previous_person)
        .into_iter()
        .collect();
    let mut extra = Map::new();
    extra.insert("agent".into(), json!(agent));
    extra.insert("taken_from".into(), json!(previous_person));
    extra.insert("recipients".into(), json!(recipients));
    save_hold(write, caller, task, &before_state, extra).await
}

async fn claim_planned_task(
    write: &mut Write<'_>,
    caller: &Caller,
    agent: Uuid,
    task: &mut space_task::Model,
) -> Result<(), TaskError> {
    check_taken_offer(write, caller, task).await?;
    let time = write.now_millis()?;
    let offers = pending_offers(write.transaction(), task.id)
        .await
        .map_err(anyhow::Error::from)?;
    if !offers.is_empty() {
        let names =
            stored_agent_names(write.transaction(), &caller.tenant_id, &[task.space_id]).await?;
        let agent_label = agent_name(&names, agent)?;
        let reason = crate::StoredReason::coded(
            "request_withdrawn.task_claimed",
            message!(
                messages,
                "request-withdrawn-task-claimed",
                task = Value::Text(format_key(KeyKind::Task, task.number)),
                agent = Value::Text(agent_label)
            ),
        );
        end_offer_rows(write, caller, task, offers, ("task_claimed", &reason))
            .await
            .map_err(anyhow::Error::from)?;
    }
    record_state_change(task, caller, time)?;
    task.state = "working".to_owned();
    StoredReason::set_task(None, task);
    task.person_id = require_stored_id(&caller.person_id)?;
    task.started_at = task.started_at.or(Some(stored_time(time)?));
    task.claimed_at = Some(stored_time(time)?);
    Ok(())
}

async fn check_taken_offer(
    write: &Write<'_>,
    caller: &Caller,
    task: &space_task::Model,
) -> Result<(), TaskError> {
    // Use the same clock that settles a held answer during offer withdrawal.
    let now = write.pick_now().await?;
    let tx = write.transaction();
    let taken = latest_offer(tx, task, now)
        .await?
        .and_then(|offer| taker(&offer).map(|person| (offer.id, person)));
    let Some((offer, person)) = taken else {
        return Ok(());
    };
    if person == require_stored_id(caller.person_id())? {
        // The offer and a later return to Planned can share a timestamp.
        PersonRequestRepository::builder()
            .connection(tx)
            .build()
            .end_taken_offer(offer, stored_time(write.now_millis()?)?)
            .await?;
        return Ok(());
    }
    if !can_read_live_task(write.state(), write.handle(), caller, task).await? {
        return Err(TaskError::NotFound);
    }
    let id = person.to_string();
    let mut names = people_names(tx, &caller.tenant_id, from_ref(&id)).await?;
    let name = names
        .remove(&id)
        .ok_or_else(|| anyhow::anyhow!("Missing offer recipient name"))?;
    Err(TaskError::Taken(message!(
        messages,
        "task-taken",
        person = Value::Text(name),
        task = Value::Text(format_key(KeyKind::Task, task.number))
    )))
}

async fn claim_locked(
    write: &mut Write<'_>,
    caller: &Caller,
    agent: Uuid,
    mut task: space_task::Model,
) -> Result<TaskRead, TaskError> {
    if task.state == "planned" {
        // Settle due Not me holds while the task is still Planned with no holder.
        settle_task_voids(write, &mut task).await?;
    }
    let original = task.clone();
    match task.state.as_str() {
        "planned" => claim_planned_task(write, caller, agent, &mut task).await?,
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
        // Save before renew, because reconcile_wait reloads the row and would restore the old holder.
        task = update_task(write, task).await?;
        if original.state == "done" {
            record_goal_states(write.transaction(), from_ref(&task), task.state_changed_at).await?;
        }
    }

    renew(write, caller, &mut task).await?;
    if matches!(original.state.as_str(), "planned" | "done") {
        let now = write.now_millis()?;
        let before = current_flags(write, &original, now).await?;
        flag_event(write, &caller.tenant_id, &task, &before, now).await?;
    }
    if unchanged {
        super::goals::refresh_task_goals(write, from_ref(&task)).await?;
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
    let session_moved = original.holder != Some(agent)
        || original
            .holding_sign_in_id
            .zip(original.holding_session_key.as_deref())
            != caller.holding_session();
    if session_moved {
        write.queue_arrival_move(&task);
    }
    save_hold(write, caller, task, &original.state, Map::new()).await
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
        renew_lease_only(write, caller, &mut task).await?;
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
    let (task, _) = super::task_access::check_task_with_goal(
        write.access(),
        caller,
        target.check(TaskAction::Claim),
        &[],
    )
    .await?;
    Ok((agent, task))
}

async fn update_task(
    write: &mut Write<'_>,
    task: space_task::Model,
) -> Result<space_task::Model, TaskError> {
    Ok(TaskRepository::builder()
        .connection(write.transaction())
        .build()
        .update(task.into_active_model().reset_all())
        .await?)
}

async fn save_hold(
    write: &mut Write<'_>,
    caller: &Caller,
    task: space_task::Model,
    before: &str,
    extra: Map<String, JsonValue>,
) -> Result<TaskRead, TaskError> {
    let mut refs = object_refs("task", task.id, Some(task.space_id));
    refs.version = (task.result_version > 0).then_some(task.result_version);
    if extra.contains_key("taken_from")
        && let Some(record) = refs.record.as_mut()
    {
        record.key = Some(format_key(KeyKind::Task, task.number));
    }
    let task = update_task(write, task).await?;
    super::goals::refresh_task_goals(write, from_ref(&task)).await?;
    let mut metadata = BTreeMap::from([
        ("before".into(), json!(before)),
        ("after".into(), json!(task.state)),
    ]);
    metadata.extend(extra);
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
    if task.person_id != caller_person
        && sponsor_can_write(
            write.transaction(),
            &task.space_id.to_string(),
            &task.person_id.to_string(),
        )
        .await?
    {
        let person = task.person_id.to_string();
        let sponsor = people_names(write.transaction(), &caller.tenant_id, from_ref(&person))
            .await?
            .remove(&person)
            .ok_or_else(|| anyhow::anyhow!("Missing task sponsor name"))?;
        return Err(TaskError::OtherSponsor(message!(
            messages,
            "task-other-sponsor",
            sponsor = Value::Text(sponsor),
            task = Value::Text(format_key(KeyKind::Task, task.number))
        )));
    }
    task.person_id = caller_person;
    let time = write.now_millis()?;
    stale_open_result_request(write, caller, task, time).await?;
    record_state_change(task, caller, time)?;
    task.state = "working".to_owned();
    StoredReason::set_task(None, task);
    task.ended_at = None;
    task.result_headline = None;
    task.result_changed_at = None;
    task.claimed_at = Some(stored_time(time)?);
    Ok(())
}

pub(super) async fn sponsor_can_write(
    tx: &DatabaseTransaction,
    space: &str,
    person: &str,
) -> Result<bool, DbErr> {
    Ok(MemberRepository::builder()
        .connection(tx)
        .build()
        .by_space_and_account(space, person)
        .await?
        .is_some_and(|row| {
            SpaceRole::try_from(row.role.as_str()).is_ok_and(|role| WRITE_ROLES.contains(&role))
        }))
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
