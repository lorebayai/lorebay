use crate::repository::unique_uuids;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::mem::replace;
use std::slice::from_ref;
use std::time::Duration;

use anyhow::Context;
use chrono::{DateTime, Utc};
use lorebay_messages::{Message, Value, message};
use sea_orm::prelude::DateTimeWithTimeZone;
use sea_orm::sea_query::LockType;
use sea_orm::{
    ActiveModelTrait, ConnectionTrait, DatabaseTransaction, DbErr, EntityTrait, IntoActiveModel,
    Set,
};
use serde::Serialize;
use typed_builder::TypedBuilder;
use utoipa::ToSchema;
use uuid::Uuid;

use super::agent_departure::cascade_reason;
use super::key::{KeyKind, format_key};
use super::request_arrivals::{NewArrival, session_cursor_is_open};
use super::request_decide::{live_database_now, withdraw_task_requests, withdraw_tasks_requests};
use super::space_access::SpaceAccessError;
use super::space_hold::{EffectiveClaim, HoldEpisodes, effective_claim};
use super::stored::{require_stored_id, stored_id, stored_time, wire_time};
use super::task_access::{
    TaskAccessError, TaskAction, check_cancel_task, display_error, ended_refusal,
};
use super::task_links::queue_upstream_canceled;
use super::task_state::{change_state, record_goal_states, record_state_change};
use super::tasks::{TaskError, TaskTarget, TaskWrite};
use super::tenants::lock_live_job_tenant;
use crate::StoredReason;
use crate::entity::{space, space_goal, space_person_request as request, space_task as task};
use crate::operation::object_refs;
use crate::repository::{
    AgentActivityRepository, CheckpointRepository, GoalRepository, PersonRequestRepository,
    TaskRepository, TaskSnapshot, app_hold_episodes,
};
use crate::{
    Caller, EventKind, LibraryState, TASK_CANCELED, TASK_UNCLAIMED, TaskSettings, Write,
    WriteOperation, messages,
};

pub const TASK_FLAGS_CHANGED: EventKind = EventKind {
    name: "task.flags_changed",
    version: 1,
};
pub const TASK_FINISHED: EventKind = EventKind {
    name: "task.finished",
    version: 1,
};
/// Position in a sweep of tasks whose claims may have lapsed.
pub type LapseCursor = (Option<DateTime<Utc>>, Uuid);

#[derive(Clone, Debug, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct TaskClaim {
    pub lapses_at: i64,
    pub lapsed: bool,
}
/// Derived warning or status flag kind on a task.
///
/// `not_started`, `agent_silent`, `not_in_plan` and `upstream_canceled` appear only on single-task reads, never in lists.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum TaskFlagKind {
    /// Waiting task whose holding agent has made no recorded call for at least 24 hours, unless the server sets another time.
    AgentSilent,
    /// Open task blocked by a task that hasn't ended Done or Canceled.
    Blocked,
    /// Working task whose claim lease has lapsed.
    ClaimLapsed,
    /// Working or waiting task left out of its goal's current plan.
    NotInForce,
    NotInPlan,
    /// Planned task unstarted for at least 24 hours, unless the server sets another time.
    NotStarted,
    /// Working task with no recent writes beyond its quiet threshold.
    Quiet,
    /// Open task blocked by a canceled task, so its plan no longer holds.
    UpstreamCanceled,
}

impl TaskFlagKind {
    /// Returns whether this flag kind is included in task list summaries.
    pub const fn shown_in_list(self) -> bool {
        match self {
            Self::AgentSilent
            | Self::NotInForce
            | Self::NotInPlan
            | Self::NotStarted
            | Self::UpstreamCanceled => false,
            Self::Blocked | Self::ClaimLapsed | Self::Quiet => true,
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, TypedBuilder, ToSchema)]
#[builder(field_defaults(setter(into)))]
pub struct TaskFlag {
    pub kind: TaskFlagKind,
    pub words: String,
}
#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct CancelTaskInput {
    pub reason: super::TaskCancelReason,
    #[builder(default = None)]
    pub side_effects: Option<super::TaskNote>,
    #[builder(default = false)]
    pub confirm: bool,
}

/// Refuses a removed agent or a deleted org, and opens a new session's arrivals cursor.
/// Then saves the agent's last call, at most once per interval; the save never fails the call.
pub async fn record_agent_call(state: &LibraryState, caller: &Caller) -> anyhow::Result<()> {
    let Some(agent) = caller.agent_id() else {
        return Ok(());
    };
    let (last_call, cursor_open) = state
        .run_server_read(async |handle| {
            handle.check_live_tenant(&caller.tenant_id).await?;
            let live = state
                .read_caller(handle.transaction(), caller)
                .await?
                .ok_or(crate::CallerError::AgentNotFound)?;
            if live.agent_id() != Some(agent) {
                return Err(crate::CallerError::AgentNotFound.into());
            }
            let last_call = AgentActivityRepository::builder()
                .connection(handle.transaction())
                .build()
                .last_call(require_stored_id(&caller.tenant_id)?, agent)
                .await?;
            let cursor_open = session_cursor_is_open(handle.transaction(), caller, agent).await?;
            Ok::<_, anyhow::Error>((last_call, cursor_open))
        })
        .await?;
    if !cursor_open {
        // Opened before the operation, so that nothing arriving while it runs is skipped.
        state
            .run_write(async |write| {
                write.begin_server_operation()?;
                write.handle().check_live_tenant(&caller.tenant_id).await?;
                super::request_arrivals::open_session_cursor(write, caller).await?;
                write.finish_without_record();
                Ok::<_, anyhow::Error>(())
            })
            .await?;
    }
    // Apart from the cursor's write, so that no trouble with the save can fail the call.
    if let Err(cause) = save_agent_call(state, caller, agent, last_call).await {
        tracing::warn!(%cause, "could not save an agent's last call");
    }
    Ok(())
}

pub async fn cancel_task(
    write: &mut Write<'_>,
    caller: &Caller,
    target: TaskTarget<'_>,
    input: CancelTaskInput,
) -> Result<TaskWrite, TaskError> {
    super::task_endings::validate_cancel_input(caller, &input)?;
    let path_space = target.path_space;
    write
        .begin_operation(caller, WriteOperation::CancelTask, target.into())
        .await??;
    let (mut row, descendants) =
        check_cancel_task(write.access(), caller, target.check(TaskAction::Cancel)).await?;
    ensure_locked_children(write, row.id, &descendants).await?;
    let now = write.now_millis()?;
    reconcile_wait(write, &mut row, now).await?;
    require_live_claim(write, caller, &row, now).await?;
    let before_state = row.state.clone();
    let mut cleaner = crate::TextSanitizer::new();
    let reason = super::task_endings::apply_cancel(
        write,
        caller,
        path_space,
        &mut row,
        (input.reason, input.side_effects, &mut cleaner),
    )
    .await?;
    confirm_abandoned(write, caller, &row, input.confirm).await?;
    let (target_agent, target_session) = cancel_target(&row);
    let before = current_flags(write, &row, now).await?;
    change_state(
        &mut row,
        super::TaskState::Canceled,
        Some(reason),
        caller,
        now,
    )?;
    flag_event(write, &caller.tenant_id, &row, &before, now).await?;
    let row = save_canceled_row(write, row).await?;
    record_cancel_arrival(write, caller, &row, (target_agent, target_session), now).await?;
    task_event(
        write,
        &caller.tenant_id,
        &row,
        (TASK_CANCELED, &before_state),
        now,
    )?;
    let mut affected = descendants.clone();
    affected.push(row.clone());
    let at = (now, row.ended_at.unwrap_or(stored_time(now)?));
    finish_canceled_task(
        write,
        &caller.tenant_id,
        Some(caller),
        (from_ref(&row), descendants),
        at,
    )
    .await?;
    super::goals::refresh_task_goals(write, &affected).await?;
    super::tasks::task_write_response(write, caller, row, cleaner.into_removals()).await
}

async fn save_canceled_row(write: &Write<'_>, row: task::Model) -> Result<task::Model, TaskError> {
    let row = row
        .into_active_model()
        .reset_all()
        .update(write.transaction())
        .await?;
    record_goal_states(write.transaction(), from_ref(&row), row.state_changed_at).await?;
    Ok(row)
}

pub(in crate::domain) async fn has_unlocked_open_children(
    tx: &DatabaseTransaction,
    parents: &[Uuid],
    locked: &BTreeSet<Uuid>,
) -> Result<bool, sea_orm::DbErr> {
    if parents.is_empty() {
        return Ok(false);
    }
    // A concurrent plan_task may commit a child before its parent row is locked.
    Ok(TaskRepository::builder()
        .connection(tx)
        .build()
        .open_child_ids(parents)
        .await?
        .into_iter()
        .any(|id| !locked.contains(&id)))
}

async fn ensure_locked_children(
    write: &Write<'_>,
    root_id: Uuid,
    descendants: &[task::Model],
) -> Result<(), TaskError> {
    let locked: BTreeSet<Uuid> = descendants.iter().map(|t| t.id).chain([root_id]).collect();
    let parents: Vec<Uuid> = locked.iter().copied().collect();
    if has_unlocked_open_children(write.transaction(), &parents, &locked).await? {
        write.mark_stale_plan();
        return Err(TaskAccessError::from(SpaceAccessError::StalePlan).into());
    }
    Ok(())
}

/// The agent a cancellation is told to, and the session that held the task.
pub(in crate::domain) fn cancel_target(
    row: &task::Model,
) -> (Option<Uuid>, Option<(Uuid, String)>) {
    let agent = row.holder.or(row.agent_id);
    let session = row
        .holder
        .and(row.holding_sign_in_id.zip(row.holding_session_key.clone()));
    (agent, session)
}

async fn record_cancel_arrival(
    write: &mut Write<'_>,
    caller: &Caller,
    row: &task::Model,
    (target_agent, target_session): (Option<Uuid>, Option<(Uuid, String)>),
    now: i64,
) -> Result<(), TaskError> {
    if caller.is_agent() {
        return Ok(());
    }
    let Some(agent_id) = target_agent else {
        return Ok(());
    };
    let created_at = row.ended_at.unwrap_or(stored_time(now)?);
    write.queue_arrival(
        require_stored_id(&caller.tenant_id)?,
        NewArrival::cancellation(
            (row.space_id, agent_id),
            row.id,
            stored_id(caller.person_id()),
            target_session,
            created_at,
        ),
    );
    Ok(())
}

pub(super) async fn task_episodes<C: ConnectionTrait>(
    conn: &C,
    rows: &[task::Model],
) -> Result<HashMap<Uuid, HoldEpisodes>, sea_orm::DbErr> {
    task_episodes_since(conn, rows, None).await
}

pub(super) async fn task_episodes_since<C: ConnectionTrait>(
    conn: &C,
    rows: &[task::Model],
    earliest_activity: Option<DateTimeWithTimeZone>,
) -> Result<HashMap<Uuid, HoldEpisodes>, sea_orm::DbErr> {
    let Some(since) = rows
        .iter()
        .flat_map(|row| {
            [
                Some(row.state_changed_at),
                Some(row.last_holder_write_at),
                row.claim_lease_started_at,
            ]
        })
        .flatten()
        .chain(earliest_activity)
        .min()
    else {
        return Ok(HashMap::new());
    };
    app_hold_episodes(
        conn,
        rows.iter().map(|row| (row.tenant_id, row.space_id)),
        since.to_utc(),
    )
    .await
}

pub(super) fn task_claim(
    row: &task::Model,
    now: i64,
    episodes: &HoldEpisodes,
    grace: Duration,
) -> anyhow::Result<Option<EffectiveClaim>> {
    task_claim_at(row, stored_time(now)?.to_utc(), episodes, grace)
}

fn task_claim_at(
    row: &task::Model,
    now: DateTime<Utc>,
    episodes: &HoldEpisodes,
    grace: Duration,
) -> anyhow::Result<Option<EffectiveClaim>> {
    let Some((started, lapses)) = row.claim_lease_started_at.zip(row.claim_lapses_at) else {
        return Ok(None);
    };
    Ok(Some(effective_claim(
        episodes,
        (started.to_utc(), lapses.to_utc()),
        chrono::Duration::from_std(grace)?,
        now,
    )))
}

pub(in crate::domain) async fn current_flags(
    write: &Write<'_>,
    row: &task::Model,
    now: i64,
) -> anyhow::Result<Vec<TaskFlag>> {
    current_flags_at(write, row, stored_time(now)?.to_utc()).await
}

async fn current_flags_at(
    write: &Write<'_>,
    row: &task::Model,
    now: DateTime<Utc>,
) -> anyhow::Result<Vec<TaskFlag>> {
    let mut flags = flags_by_task(write, from_ref(row), now).await?;
    Ok(flags.remove(&row.id).unwrap_or_default())
}

/// The current flags of `rows`, from one read of their spaces' holds.
pub(in crate::domain) async fn flags_by_task(
    write: &Write<'_>,
    rows: &[task::Model],
    now: DateTime<Utc>,
) -> anyhow::Result<HashMap<Uuid, Vec<TaskFlag>>> {
    let episodes = task_episodes(write.transaction(), rows).await?;
    let timers = write.task_settings();
    let at = (now.timestamp_millis(), timers.stalled_after);
    let none = HoldEpisodes::default();
    rows.iter()
        .map(|row| {
            let episodes = episodes.get(&row.space_id).unwrap_or(&none);
            let claim = task_claim_at(row, now, episodes, timers.lapse)?;
            let flags = flags(row, at, episodes, claim);
            Ok((row.id, flags))
        })
        .collect()
}

pub(super) fn flags(
    row: &task::Model,
    (now, stalled_after): (i64, Duration),
    episodes: &HoldEpisodes,
    claim: Option<EffectiveClaim>,
) -> Vec<TaskFlag> {
    let working = row.state == "working";
    let quiet_age = episodes.active_elapsed(wire_time(row.last_holder_write_at), now);
    let planned_age = episodes.active_elapsed(wire_time(row.state_changed_at), now);
    [
        (
            working && row.quiet,
            TaskFlagKind::Quiet,
            format!("Quiet for {}", age(quiet_age)),
        ),
        (
            working && claim.is_some_and(|claim| claim.is_lapsed),
            TaskFlagKind::ClaimLapsed,
            "claim lapsed".into(),
        ),
        (
            row.state == "planned" && lasted(planned_age, stalled_after),
            TaskFlagKind::NotStarted,
            format!("planned {} · not started", age(planned_age)),
        ),
    ]
    .into_iter()
    .filter_map(|(on, kind, words)| on.then_some(TaskFlag { kind, words }))
    .collect()
}

pub(super) async fn waiting_silent_flag<C: ConnectionTrait>(
    connection: &C,
    tenant: &str,
    row: &task::Model,
    (now, stalled_after): (i64, Duration),
) -> anyhow::Result<Option<TaskFlag>> {
    if row.state != "waiting" {
        return Ok(None);
    }
    let Some(holder) = row.holder else {
        return Ok(None);
    };
    let last_call = AgentActivityRepository::builder()
        .connection(connection)
        .build()
        .last_call(require_stored_id(tenant)?, holder)
        .await?;
    let episodes = silence_episodes(connection, row, last_call).await?;
    Ok(agent_silent_flag(
        last_call,
        (now, stalled_after),
        &episodes,
    ))
}

pub(super) fn agent_silent_flag(
    last_call: Option<DateTimeWithTimeZone>,
    at: (i64, Duration),
    episodes: &HoldEpisodes,
) -> Option<TaskFlag> {
    silent_elapsed(last_call, at, episodes).map(|elapsed| TaskFlag {
        kind: TaskFlagKind::AgentSilent,
        words: format!("agent silent for {}", age(elapsed)),
    })
}

pub(super) async fn require_live_claim(
    write: &Write<'_>,
    caller: &Caller,
    row: &task::Model,
    now: i64,
) -> Result<(), super::TaskAccessError> {
    let claim = current_claim(write, row, now).await?;
    if row.state == "working" && claim.is_some_and(|claim| claim.grace_ended(now)) {
        return Err(if row.planner_person_id.is_some() && caller.is_agent() {
            super::TaskAccessError::ClaimLapsed(message!(
                messages,
                "core-task-claim-lapsed-overdue",
                task = Value::Text(format_key(KeyKind::Task, row.number))
            ))
        } else {
            super::TaskAccessError::StateInvalid(
                if row.planner_person_id.is_some() {
                    "planned"
                } else {
                    "failed"
                }
                .into(),
            )
        });
    }
    Ok(())
}

/// Ends the caller's own claim (or a sponsor's lapsed claim by hand) and returns the task to Planned.
pub(super) async fn put_down(
    write: &mut Write<'_>,
    caller: &Caller,
    row: &mut task::Model,
) -> Result<(), TaskError> {
    let now = write.now_millis()?;
    reconcile_wait(write, row, now).await?;
    require_live_claim(write, caller, row, now).await?;
    if row.state != "working" {
        let error = TaskAccessError::Waiting {
            requests: String::new(),
        };
        let context = (write.state(), write.transaction());
        return Err(display_error(context, caller, row, error).await?.into());
    }
    let lapsed = current_claim(write, row, now)
        .await?
        .is_some_and(|claim| claim.is_lapsed);
    let own = row.holder == caller.agent_id() && caller.agent_id().is_some();
    let by_hand =
        !caller.is_agent() && lapsed && Some(row.person_id) == stored_id(caller.person_id());
    if !own && !by_hand {
        let error = TaskAccessError::NotHolder(Message::default());
        let context = (write.state(), write.transaction());
        return Err(display_error(context, caller, row, error).await?.into());
    }
    let before = current_flags(write, row, now).await?;
    record_state_change(row, caller, now)?;
    row.state = "planned".to_owned();
    row.holder = None;
    row.holding_sign_in_id = None;
    row.holding_session_key = None;
    row.claim_lapses_at = None;
    row.claim_lease_started_at = None;
    row.claim_lapsed_at = None;
    row.lapsed_holder = None;
    StoredReason::set_task(None, row);
    row.quiet = false;
    if let Some(planner) = row.planner_person_id {
        row.person_id = planner;
    }
    flag_event(write, &caller.tenant_id, row, &before, now).await?;
    *row = row
        .clone()
        .into_active_model()
        .reset_all()
        .update(write.transaction())
        .await?;
    PersonRequestRepository::builder()
        .connection(write.transaction())
        .build()
        .close_batch(row.id)
        .await?;
    task_event(
        write,
        &caller.tenant_id,
        row,
        (TASK_UNCLAIMED, "working"),
        now,
    )?;
    Ok(())
}

pub(super) async fn check_live_claim(
    write: &mut Write<'_>,
    caller: &Caller,
    row: &mut task::Model,
) -> Result<(), super::TaskAccessError> {
    if row.holder != caller.agent_id() || row.holder.is_none() {
        return Ok(());
    }
    let now = write.now_millis()?;
    reconcile_wait(write, row, now).await?;
    if let Err(error) = require_live_claim(write, caller, row, now).await {
        return Err(lapsed_refusal(write, caller, (row, now), error).await?);
    }
    Ok(())
}

pub(super) async fn renew(
    write: &mut Write<'_>,
    caller: &Caller,
    row: &mut task::Model,
) -> Result<(), super::TaskAccessError> {
    renew_with(write, caller, row, LeaseRenewal::HolderWrite).await
}

pub(super) async fn renew_lease_only(
    write: &mut Write<'_>,
    caller: &Caller,
    row: &mut task::Model,
) -> Result<(), super::TaskAccessError> {
    renew_with(write, caller, row, LeaseRenewal::LeaseOnly).await
}

async fn renew_with(
    write: &mut Write<'_>,
    caller: &Caller,
    row: &mut task::Model,
    mode: LeaseRenewal,
) -> Result<(), super::TaskAccessError> {
    if row.holder != caller.agent_id() || row.holder.is_none() {
        return Ok(());
    }
    let now = write.now_millis()?;
    reconcile_wait(write, row, now).await?;
    if matches!(mode, LeaseRenewal::LeaseOnly) && row.state != "working" {
        return Ok(());
    }
    if let Err(error) = require_live_claim(write, caller, row, now).await {
        return Err(lapsed_refusal(write, caller, (row, now), error).await?);
    }
    let before = current_flags(write, row, now).await?;
    let session_moved = if matches!(mode, LeaseRenewal::HolderWrite) {
        let prev_session = row.holding_sign_in_id.zip(row.holding_session_key.clone());
        super::task_holds::set_holding_session(row, caller);
        row.last_holder_write_at = stored_time(write.now_millis()?)?;
        row.quiet = false;
        prev_session.as_ref().map(|(id, key)| (*id, key.as_str())) != caller.holding_session()
    } else {
        false
    };
    row.claim_lapsed_at = None;
    row.lapsed_holder = None;
    let deadline = stored_time(now + millis(write.task_settings().claim_lease)?)?;
    row.claim_lapses_at = (row.state == "working").then_some(deadline);
    row.claim_lease_started_at = row.claim_lapses_at.map(|_| stored_time(now)).transpose()?;
    flag_event(write, &caller.tenant_id, row, &before, now).await?;
    *row = row
        .clone()
        .into_active_model()
        .reset_all()
        .update(write.transaction())
        .await?;
    if session_moved {
        write.queue_arrival_move(row);
    }
    Ok(())
}

/// Names the failure the lapse job has yet to apply, for the calls a failed task refuses.
async fn lapsed_refusal(
    write: &Write<'_>,
    caller: &Caller,
    (row, now): (&task::Model, i64),
    error: super::TaskAccessError,
) -> Result<super::TaskAccessError, super::TaskAccessError> {
    let failing =
        matches!(&error, super::TaskAccessError::StateInvalid(state) if state == "failed");
    // A task planning a child or asking a person keeps the state refusal.
    if !failing
        || matches!(
            write.task_operation()?,
            WriteOperation::AskApproval
                | WriteOperation::AskQuestion
                | WriteOperation::CreateTask
                | WriteOperation::SubmitPersonRequest
        )
    {
        return Ok(error);
    }
    let mut ended = row.clone();
    ended.state = "failed".into();
    ended.ended_at = current_claim(write, row, now)
        .await?
        .and_then(|claim| claim.grace_ends_at)
        .map(Into::into);
    StoredReason::set_task(
        Some(&lapse_failure(write.task_settings().lapse)),
        &mut ended,
    );
    ended_refusal((write.state(), write.handle(), caller), &ended, error).await
}

/// Whether a task's other due Not me settle before its wait reconciles.
#[derive(Clone, Copy)]
pub(super) enum DueVoids {
    /// For the Not me now settling, which still reads as a due hold.
    Leave {
        wait_started_at: Option<i64>,
    },
    Settle,
}

/// Settles a task's due Not me holds and reloads the row when any hold moved.
pub(super) async fn settle_task_voids(
    write: &mut Write<'_>,
    row: &mut task::Model,
) -> anyhow::Result<()> {
    // Boxed: inlined, it overflows a debug build's stack under a task write.
    if Box::pin(super::request_decide::settle_due_voids(write, row.id)).await?
        && let Some(settled) = TaskRepository::builder()
            .connection(write.transaction())
            .build()
            .by_id(&row.id.to_string())
            .await?
    {
        *row = settled;
    }
    Ok(())
}

pub(super) async fn reconcile_wait(
    write: &mut Write<'_>,
    row: &mut task::Model,
    at: i64,
) -> anyhow::Result<()> {
    if !matches!(row.state.as_str(), "working" | "waiting") {
        return Ok(());
    }
    // A due Not me moves the task as it settles: as its holder, at its deadline.
    settle_task_voids(write, row).await?;
    Box::pin(apply_wait(write, row, at, None)).await
}

async fn apply_wait(
    write: &mut Write<'_>,
    row: &mut task::Model,
    at: i64,
    wait_started_at: Option<i64>,
) -> anyhow::Result<()> {
    if !matches!(row.state.as_str(), "working" | "waiting") {
        return Ok(());
    }
    let next = Box::pin(wait_snapshot(write, row.id, |snapshot| snapshot)).await?;
    if !matches!(next.state.as_str(), "working" | "waiting") {
        return Ok(());
    }
    let before = replace(row, next);
    if row.state == "waiting" {
        suspend_claim(row);
        if before.state != row.state || wait_started_at.is_some() {
            let caller = write
                .task_fact_caller(at)
                .context("Waiting entry has no actor")?;
            super::task_state::record_state_change(row, caller, wait_started_at.unwrap_or(at))?;
            row.last_activity_at = Ord::max(row.last_activity_at, row.state_changed_at);
        }
    }
    if *row != before {
        Box::pin(
            row.clone()
                .into_active_model()
                .reset_all()
                .update(write.transaction()),
        )
        .await?;
        let tenant = task_tenant(write, row).await?;
        if before.state != row.state {
            let changed_at = if row.state == "waiting" {
                at
            } else {
                wire_time(row.state_changed_at)
            };
            task_event(
                write,
                &tenant,
                row,
                (crate::TASK_CHANGED, &before.state),
                changed_at,
            )?;
        }
        let before_flags = Box::pin(current_flags(write, &before, write.now_millis()?)).await?;
        let flag_at = if before.state == "waiting" && row.state == "working" {
            row.claim_lease_started_at.map_or(at, wire_time)
        } else {
            at
        };
        Box::pin(flag_event(write, &tenant, row, &before_flags, flag_at)).await?;
    }
    Ok(())
}

async fn wait_snapshot(
    write: &Write<'_>,
    id: Uuid,
    project: impl FnOnce(TaskSnapshot) -> TaskSnapshot,
) -> anyhow::Result<task::Model> {
    let connection = write.transaction();
    let db_now = write.pick_now().await?;
    let snapshot = super::task_snapshot::for_tasks(
        connection,
        &[id],
        db_now,
        write.task_settings().claim_lease,
    )
    .await?;
    TaskRepository::builder()
        .connection(connection)
        .snapshot(Some(project(snapshot)))
        .build()
        .by_id(&id.to_string())
        .await?
        .context("Task missing")
}

pub(super) async fn reopened_wait_start(
    write: &Write<'_>,
    request: &request::Model,
) -> anyhow::Result<Option<i64>> {
    let Some(id) = request.from_task_id.filter(|_| request.blocking) else {
        return Ok(None);
    };
    let repo = TaskRepository::builder()
        .connection(write.transaction())
        .build();
    let Some(task) = repo.by_id(&id.to_string()).await? else {
        return Ok(None);
    };
    if task.holder.is_none() || task.holder != request.requester_agent_id {
        return Ok(None);
    }
    let projected = wait_snapshot(write, id, TaskSnapshot::with_wait_start).await?;
    Ok(
        (projected.state == "waiting" && projected.state_changed_at != task.state_changed_at)
            .then(|| wire_time(projected.state_changed_at)),
    )
}

pub(super) async fn reconcile_request(
    write: &mut Write<'_>,
    row: &request::Model,
) -> anyhow::Result<Option<crate::Refs>> {
    let at = row
        .decided_at
        .map(wire_time)
        .unwrap_or(wire_time(row.created_at));
    Box::pin(reconcile_request_at(write, row, at, DueVoids::Settle)).await
}

/// Takes the time from the caller: a reopened request keeps no decision time to read it from.
pub(super) async fn reconcile_request_at(
    write: &mut Write<'_>,
    row: &request::Model,
    at: i64,
    due: DueVoids,
) -> anyhow::Result<Option<crate::Refs>> {
    let Some(task_id) = row.from_task_id else {
        return Ok(None);
    };
    // A wait changes no key column, so inserts that reference the task need not wait.
    let Some(mut task) = TaskRepository::builder()
        .connection(write.transaction())
        .build()
        .lock_by_id_with(&task_id.to_string(), LockType::NoKeyUpdate)
        .await?
    else {
        return Ok(None);
    };
    let before = task.state.clone();
    match due {
        DueVoids::Leave { wait_started_at } => {
            Box::pin(apply_wait(write, &mut task, at, wait_started_at)).await?;
        }
        DueVoids::Settle => Box::pin(reconcile_wait(write, &mut task, at)).await?,
    }
    if row.blocking && task.state == "waiting" && row.created_at > task.last_activity_at {
        task.last_activity_at = row.created_at;
        Box::pin(
            task.clone()
                .into_active_model()
                .reset_all()
                .update(write.transaction()),
        )
        .await?;
    }
    Ok((before != task.state).then(|| object_refs("task", task.id, Some(task.space_id))))
}

/// Advances through claim candidates, applying at most one lapse per write.
pub async fn change_lapsed_claims(
    write: &mut Write<'_>,
    after: Option<LapseCursor>,
) -> anyhow::Result<Option<LapseCursor>> {
    write.begin_task_time(WriteOperation::ChangeLapsedClaims)?;
    let (observed, cursor) = next_lapse_candidate(write, after).await?;
    if let Some(observed) = observed
        && let Some((mut row, goal, parent, locked_goals)) =
            lock_worker_task(write, &observed, WorkerTaskLock::WithParents).await?
    {
        let now = write.now_millis()?;
        let episodes = task_episodes(write.transaction(), from_ref(&row))
            .await?
            .remove(&row.space_id)
            .unwrap_or_default();
        if !episodes.is_held() {
            let observed = stored_time(now)?.to_utc();
            let dropped_by = if row.planner_person_id.is_some() {
                super::goals::left_out_drop_agent(write.transaction(), &row).await?
            } else {
                None
            };
            let may_lapse_cancel = row.planner_person_id.is_some()
                && (parent.as_ref().is_some_and(|p| p.state == "canceled")
                    || goal.as_ref().is_some_and(|g| g.state != "active")
                    || dropped_by.is_some());
            let descendants = if may_lapse_cancel {
                lock_open_descendants(write.transaction(), row.id).await?
            } else {
                Vec::new()
            };
            if descendants
                .iter()
                .any(|t| t.goal_id.is_some_and(|id| !locked_goals.contains(&id)))
            {
                write.finish_without_record();
                return Ok(cursor);
            }
            reconcile_wait(write, &mut row, now).await?;
            if let Some(claim) = current_claim(write, &row, now).await?
                && lapse_due(&row, claim, observed)
            {
                let around = (goal, parent, descendants, dropped_by);
                apply_lapse(write, row, claim, now, around).await?;
            }
        }
    }
    write.finish_without_record();
    Ok(cursor)
}

async fn next_lapse_candidate(
    write: &Write<'_>,
    after: Option<LapseCursor>,
) -> anyhow::Result<(Option<task::Model>, Option<LapseCursor>)> {
    let tx = write.transaction();
    let now = write.clock_millis()?;
    let db_now = live_database_now(tx).await?;
    let timers = write.task_settings();
    let candidates = TaskRepository::builder()
        .connection(tx)
        .build()
        .lapsed_candidates(
            (stored_time(now)?, db_now),
            timers.lapse,
            after,
            write.state().settings().core.lapse_batch,
        )
        .await?;
    if candidates.is_empty() {
        return Ok((None, None));
    }
    let ids: Vec<_> = candidates.iter().map(|row| row.id).collect();
    let snapshot = super::task_snapshot::for_tasks(tx, &ids, db_now, timers.claim_lease).await?;
    let snapshots: HashMap<_, _> = TaskRepository::builder()
        .connection(tx)
        .snapshot(Some(snapshot))
        .build()
        .by_ids(&ids)
        .await?
        .into_iter()
        .map(|row| (row.id, row))
        .collect();
    let projected: Vec<_> = snapshots.values().cloned().collect();
    let episodes = task_episodes(tx, &projected).await?;
    let empty = HoldEpisodes::default();
    let mut cursor = None;
    for row in candidates {
        cursor = Some((row.claim_lapses_at.map(|at| at.to_utc()), row.id));
        let Some(snapshot) = snapshots.get(&row.id) else {
            continue;
        };
        let pause = episodes.get(&row.space_id).unwrap_or(&empty);
        if !pause.is_held()
            && let Some(claim) = task_claim(snapshot, now, pause, timers.lapse)?
            && lapse_due(snapshot, claim, stored_time(now)?.to_utc())
        {
            return Ok((Some(row), cursor));
        }
    }
    Ok((None, cursor))
}

fn lapse_due(row: &task::Model, claim: EffectiveClaim, now: DateTime<Utc>) -> bool {
    row.state == "working"
        && claim.is_lapsed
        && (row.claim_lapsed_at.is_none() || claim.grace_ends_at.is_some_and(|end| now >= end))
}

pub(super) async fn current_claim(
    write: &Write<'_>,
    row: &task::Model,
    now: i64,
) -> anyhow::Result<Option<EffectiveClaim>> {
    let episodes = task_episodes(write.transaction(), from_ref(row))
        .await?
        .remove(&row.space_id)
        .unwrap_or_default();
    let timers = write.task_settings();
    task_claim(row, now, &episodes, timers.lapse)
}

async fn apply_lapse(
    write: &mut Write<'_>,
    mut row: task::Model,
    claim: EffectiveClaim,
    now: i64,
    (goal, parent, descendants, dropped_by): (
        Option<space_goal::Model>,
        Option<task::Model>,
        Vec<task::Model>,
        Option<String>,
    ),
) -> anyhow::Result<()> {
    let mut affected = descendants.clone();
    affected.push(row.clone());
    let tenant = task_tenant(write, &row).await?;
    if row.claim_lapsed_at.is_none() {
        let before = current_flags_at(
            write,
            &row,
            claim.lapses_at - chrono::Duration::microseconds(1),
        )
        .await?;
        row.claim_lapses_at = Some(claim.lapses_at.fixed_offset());
        row.claim_lapsed_at = row.claim_lapses_at;
        row.claim_lease_started_at = Some(claim.started_at.fixed_offset());
        let after = current_flags_at(write, &row, claim.lapses_at).await?;
        record_flag_change(write, &tenant, &row, (&before, &after), claim.lapses_at)?;
    }
    let observed = stored_time(now)?.to_utc();
    if let Some(end) = claim.grace_ends_at.filter(|end| *end <= observed) {
        let before = current_flags(write, &row, now).await?;
        let before_state = row.state.clone();
        let (end_ms, end_tz) = (end.timestamp_millis(), end.fixed_offset());
        let refs = (goal.as_ref(), parent.as_ref(), dropped_by);
        let kind = lapse_outcome(write, &tenant, &mut row, end_tz, refs).await?;
        row.clone()
            .into_active_model()
            .reset_all()
            .update(write.transaction())
            .await?;
        if kind != TASK_UNCLAIMED {
            record_goal_states(write.transaction(), from_ref(&row), row.state_changed_at).await?;
        }
        if kind == TASK_CANCELED {
            let roots = from_ref(&row);
            finish_canceled_task(write, &tenant, None, (roots, descendants), (end_ms, end_tz))
                .await?;
        } else if kind == TASK_FINISHED {
            withdraw_task_requests(write, (&tenant, None), &row).await?;
        }
        let after = current_flags_at(write, &row, end).await?;
        record_flag_change(write, &tenant, &row, (&before, &after), end)?;
        record_task_transition(
            write,
            &tenant,
            &row,
            (kind, &before_state, TaskFinishDelivery::WithoutReview, None),
            end,
        )?;
    } else {
        row.into_active_model()
            .reset_all()
            .update(write.transaction())
            .await?;
    }
    super::goals::refresh_task_goals(write, &affected).await?;
    Ok(())
}

pub async fn change_quiet_flags(
    write: &mut Write<'_>,
    after: Option<Uuid>,
) -> anyhow::Result<Option<Uuid>> {
    write.begin_task_time(WriteOperation::ChangeQuietFlags)?;
    let Some(observed) = TaskRepository::builder()
        .connection(write.transaction())
        .build()
        .next_quiet(after)
        .await?
    else {
        write.finish_without_record();
        return Ok(None);
    };
    let Some((mut row, _, _, _)) = lock_worker_task(write, &observed, WorkerTaskLock::TaskOnly)
        .await?
        .filter(|(row, _, _, _)| matches!(row.state.as_str(), "working" | "waiting"))
    else {
        write.finish_without_record();
        return Ok(Some(observed.id));
    };
    let now = write.now_millis()?;
    let tenant = task_tenant(write, &row).await?;
    reconcile_wait(write, &mut row, now).await?;
    let gaps = CheckpointRepository::builder()
        .connection(write.transaction())
        .build()
        .median_gaps(
            require_stored_id(&tenant)?,
            row.holder.into_iter().collect(),
            write.task_settings().quiet_samples,
        )
        .await?;
    let episodes = task_episodes(write.transaction(), from_ref(&row))
        .await?
        .remove(&row.space_id)
        .unwrap_or_default();
    let quiet = if episodes.is_held() {
        row.quiet
    } else {
        quiet(
            &row,
            episodes.active_elapsed(wire_time(row.last_holder_write_at), now),
            &gaps,
            write.task_settings(),
        )?
    };
    if quiet != row.quiet {
        let before = current_flags(write, &row, now).await?;
        row.quiet = quiet;
        row.clone()
            .into_active_model()
            .reset_all()
            .update(write.transaction())
            .await?;
        flag_event(write, &tenant, &row, &before, now).await?;
    }
    write.finish_without_record();
    Ok(Some(row.id))
}

#[derive(Clone, Copy, Eq, PartialEq)]
enum WorkerTaskLock {
    TaskOnly,
    WithParents,
}

async fn lock_worker_task(
    write: &Write<'_>,
    observed: &task::Model,
    scope: WorkerTaskLock,
) -> anyhow::Result<
    Option<(
        task::Model,
        Option<space_goal::Model>,
        Option<task::Model>,
        Vec<Uuid>,
    )>,
> {
    if !lock_live_job_tenant(write.transaction(), observed.tenant_id).await? {
        return Ok(None);
    }
    let with_parents = scope == WorkerTaskLock::WithParents;
    let locked_goals = if with_parents {
        let Some(goals) = lock_worker_goals(write, observed).await? else {
            return Ok(None);
        };
        goals
    } else {
        Vec::new()
    };
    let goal = locked_goals
        .iter()
        .find(|g| Some(g.id) == observed.goal_id)
        .cloned();
    let parent = if with_parents
        && observed.planner_person_id.is_some()
        && let Some(parent_id) = observed.parent_id
    {
        TaskRepository::builder()
            .connection(write.transaction())
            .build()
            .share_ids(&[parent_id])
            .await?
            .into_iter()
            .next()
    } else {
        None
    };
    let row = TaskRepository::builder()
        .connection(write.transaction())
        .build()
        .try_lock_worker_task(observed.id)
        .await?;
    let Some(row) = row.filter(|row| row.space_id == observed.space_id) else {
        return Ok(None);
    };
    if with_parents && (row.goal_id != observed.goal_id || row.parent_id != observed.parent_id) {
        return Ok(None);
    }
    if !super::space_state::open_job_space(write, row.space_id).await? {
        return Ok(None);
    }
    Ok(Some((
        row,
        goal,
        parent,
        locked_goals.into_iter().map(|g| g.id).collect(),
    )))
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum TaskFinishDelivery {
    NoReviewerYet,
    OpenedResult,
    WithoutReview,
}

pub(in crate::domain) fn task_event(
    write: &mut Write<'_>,
    tenant: &str,
    row: &task::Model,
    (kind, before): (EventKind, &str),
    at: i64,
) -> anyhow::Result<()> {
    task_event_with_delivery(
        write,
        tenant,
        row,
        (kind, before, TaskFinishDelivery::WithoutReview, None),
        at,
    )
}

pub(super) fn task_event_with_delivery(
    write: &mut Write<'_>,
    tenant: &str,
    row: &task::Model,
    transition: (EventKind, &str, TaskFinishDelivery, Option<Uuid>),
    at: i64,
) -> anyhow::Result<()> {
    record_task_transition(write, tenant, row, transition, stored_time(at)?.to_utc())
}

fn record_task_transition(
    write: &mut Write<'_>,
    tenant: &str,
    row: &task::Model,
    (kind, before, delivery, version): (EventKind, &str, TaskFinishDelivery, Option<Uuid>),
    at: DateTime<Utc>,
) -> anyhow::Result<()> {
    let mut reference = object_refs("task", row.id, Some(row.space_id));
    reference.version = (row.result_version > 0
        && !(kind == TASK_FINISHED && row.state == "failed"))
        .then_some(row.result_version);
    if let Some(record) = reference.record.as_mut() {
        record.key = Some(format!("T-{}", row.number));
    }
    let direct = row.planner_person_id.is_none() && row.planner_agent_id.is_none();
    let recipients = if (kind == TASK_FINISHED
        && (row.state != "done"
            || match delivery {
                TaskFinishDelivery::WithoutReview => direct,
                TaskFinishDelivery::NoReviewerYet | TaskFinishDelivery::OpenedResult => true,
            }))
        || (kind == TASK_CANCELED
            && write.current_operation() == Some(WriteOperation::CancelTask)
            && write
                .task_fact_caller(at.timestamp_millis())
                .is_some_and(|c| !c.is_agent() && c.person_id() != row.person_id.to_string()))
    {
        vec![row.person_id]
    } else {
        Vec::new()
    };
    let mut metadata = BTreeMap::from([
        ("before".into(), serde_json::json!(before)),
        ("after".into(), serde_json::json!(row.state)),
        ("agent".into(), serde_json::json!(row.agent_id)),
        ("recipients".into(), serde_json::json!(recipients)),
    ]);
    if let Some(version) = version {
        metadata.insert("version_id".into(), serde_json::json!(version));
    }
    write.record_task_fact(kind, tenant, (vec![reference], metadata), at)
}

pub(super) async fn flag_event(
    write: &mut Write<'_>,
    tenant: &str,
    row: &task::Model,
    before: &[TaskFlag],
    at: i64,
) -> anyhow::Result<()> {
    let after = current_flags(write, row, at).await?;
    record_flag_change(
        write,
        tenant,
        row,
        (before, &after),
        stored_time(at)?.to_utc(),
    )
}

pub(in crate::domain) fn record_flag_change(
    write: &mut Write<'_>,
    tenant: &str,
    row: &task::Model,
    (before, after): (&[TaskFlag], &[TaskFlag]),
    at: DateTime<Utc>,
) -> anyhow::Result<()> {
    let kinds = |flags: &[TaskFlag]| flags.iter().map(|f| f.kind).collect::<Vec<_>>();
    if kinds(before) != kinds(after) {
        write.record_task_fact(
            TASK_FLAGS_CHANGED,
            tenant,
            (
                vec![object_refs("task", row.id, Some(row.space_id))],
                BTreeMap::from([
                    ("before".into(), serde_json::json!({"flags":kinds(before)})),
                    ("after".into(), serde_json::json!({"flags":kinds(after),"claim_lapses_at":row.claim_lapses_at.map(wire_time),"last_holder_write_at":wire_time(row.last_holder_write_at)})),
                ]),
            ),
            at,
        )?;
    }
    Ok(())
}
async fn task_tenant(write: &Write<'_>, row: &task::Model) -> anyhow::Result<String> {
    Ok(space::Entity::find_by_id(row.space_id)
        .one(write.transaction())
        .await?
        .context("Task space missing")?
        .tenant_id
        .to_string())
}

/// Saves the call's time once the saved one is an interval old, leaving a held row for a later call.
async fn save_agent_call(
    state: &LibraryState,
    caller: &Caller,
    agent: Uuid,
    last_call: Option<DateTimeWithTimeZone>,
) -> anyhow::Result<()> {
    let now = state.now_millis()?;
    let core = &state.settings().core;
    // At most half the silence limit, so an agent that keeps calling never reads as silent.
    let every = core
        .agent_activity_saved_every
        .min(core.tasks.stalled_after / 2);
    let due_at = now - millis(every)?;
    let due = |last: DateTimeWithTimeZone| wire_time(last) <= due_at;
    if !last_call.is_none_or(due) {
        return Ok(());
    }
    let tenant = require_stored_id(&caller.tenant_id)?;
    let at = stored_time(now)?;
    state
        .run_write(async |write| {
            write.begin_server_operation()?;
            let activity = AgentActivityRepository::builder()
                .connection(write.transaction())
                .build();
            // A missing row and a held one look the same once skipped, so the read decides.
            if last_call.is_none() {
                write.handle().check_live_tenant(&caller.tenant_id).await?;
                activity.insert_if_absent(tenant, agent, at).await?;
            } else if let Some(row) = activity.lock_unless_held(tenant, agent).await?
                && due(row.last_called_at)
            {
                activity.set_last_call(row, at).await?;
            }
            write.finish_without_record();
            Ok::<_, anyhow::Error>(())
        })
        .await
}

fn millis(duration: Duration) -> anyhow::Result<i64> {
    Ok(i64::try_from(duration.as_millis())?)
}

fn lapse_failure(lapse: Duration) -> StoredReason {
    let (count, unit) = lapse_values(lapse);
    StoredReason::coded(
        "work_end.nothing_recorded",
        message!(
            messages,
            "work-end-nothing-recorded",
            count = Value::Count(count),
            unit = Value::Text(unit.into())
        ),
    )
}

fn lapse_values(lapse: Duration) -> (i64, &'static str) {
    let seconds = lapse.as_secs();
    if seconds.is_multiple_of(3600) {
        ((seconds / 3600) as i64, "h")
    } else if seconds.is_multiple_of(60) {
        ((seconds / 60) as i64, "min")
    } else {
        (seconds as i64, "s")
    }
}

fn age(millis: i64) -> String {
    let minutes = Ord::max(Ord::max(millis, 0) / 60_000, 1);
    if minutes >= 1440 {
        format!("{} d", minutes / 1440)
    } else if minutes >= 60 {
        format!("{} h", minutes / 60)
    } else {
        format!("{minutes} min")
    }
}

async fn silence_episodes<C: ConnectionTrait>(
    conn: &C,
    row: &task::Model,
    last_call: Option<DateTimeWithTimeZone>,
) -> Result<HoldEpisodes, sea_orm::DbErr> {
    let Some(last_call) = last_call else {
        return Ok(HoldEpisodes::default());
    };
    Ok(
        app_hold_episodes(conn, [(row.tenant_id, row.space_id)], last_call.to_utc())
            .await?
            .remove(&row.space_id)
            .unwrap_or_default(),
    )
}

fn silent_elapsed(
    last_call: Option<DateTimeWithTimeZone>,
    (now, stalled_after): (i64, Duration),
    episodes: &HoldEpisodes,
) -> Option<i64> {
    let elapsed = episodes.active_elapsed(wire_time(last_call?), now);
    lasted(elapsed, stalled_after).then_some(elapsed)
}

fn lasted(elapsed_millis: i64, period: Duration) -> bool {
    u64::try_from(elapsed_millis).is_ok_and(|millis| Duration::from_millis(millis) >= period)
}

async fn confirm_abandoned(
    write: &Write<'_>,
    caller: &Caller,
    row: &task::Model,
    confirm: bool,
) -> Result<(), TaskError> {
    if caller.is_agent() {
        return Ok(());
    }
    let now = write.now_millis()?;
    let app = task_episodes(write.transaction(), from_ref(row))
        .await?
        .remove(&row.space_id)
        .unwrap_or_default();
    let abandoned = match row.state.as_str() {
        "working" => {
            current_claim(write, row, now)
                .await?
                .is_some_and(|claim| claim.is_lapsed)
                || quiet(
                    row,
                    app.active_elapsed(wire_time(row.last_holder_write_at), now),
                    &CheckpointRepository::builder()
                        .connection(write.transaction())
                        .build()
                        .median_gaps(
                            require_stored_id(&caller.tenant_id)?,
                            row.holder.into_iter().collect(),
                            write.task_settings().quiet_samples,
                        )
                        .await?,
                    write.task_settings(),
                )?
        }
        "planned" => lasted(
            app.active_elapsed(wire_time(row.state_changed_at), now),
            write.task_settings().stalled_after,
        ),
        "waiting" => holder_silent(write, caller, row, now).await?,
        _ => false,
    };
    if !abandoned || !confirm {
        let task = Value::Text(format_key(KeyKind::Task, row.number));
        return Err(if !abandoned {
            TaskError::NotAbandoned(message!(messages, "task-not-abandoned", task = task))
        } else if stored_id(caller.person_id()) == Some(row.person_id) {
            TaskError::CancelPreview(message!(
                messages,
                "core-validation-failed-cancel-preview",
                task = task
            ))
        } else {
            TaskError::CancelPreview(message!(
                messages,
                "core-validation-failed-cancel-preview-notify",
                task = task
            ))
        });
    }
    Ok(())
}

async fn holder_silent(
    write: &Write<'_>,
    caller: &Caller,
    row: &task::Model,
    now: i64,
) -> Result<bool, TaskError> {
    let tx = write.transaction();
    let last_call = AgentActivityRepository::builder()
        .connection(tx)
        .build()
        .lock_last_call(
            require_stored_id(&caller.tenant_id)?,
            row.holder.context("Waiting task has no holder")?,
        )
        .await?;
    let episodes = silence_episodes(tx, row, last_call).await?;
    let stalled_after = write.task_settings().stalled_after;
    Ok(silent_elapsed(last_call, (now, stalled_after), &episodes).is_some())
}

fn quiet(
    row: &task::Model,
    elapsed: i64,
    gaps: &HashMap<Uuid, f64>,
    timers: &TaskSettings,
) -> anyhow::Result<bool> {
    let gap = gaps
        .get(&row.holder.unwrap_or_default())
        .copied()
        .unwrap_or(millis(timers.quiet_early)? as f64);
    let usual = f64::from(timers.quiet_factor) * gap;
    Ok(row.state == "working" && elapsed as f64 > usual.max(millis(timers.quiet)? as f64))
}

async fn lapse_outcome(
    write: &Write<'_>,
    tenant: &str,
    row: &mut task::Model,
    ended: DateTimeWithTimeZone,
    (goal, parent, dropped_by): (
        Option<&space_goal::Model>,
        Option<&task::Model>,
        Option<String>,
    ),
) -> anyhow::Result<EventKind> {
    Ok({
        row.holder = None;
        row.holding_sign_in_id = None;
        row.holding_session_key = None;
        row.quiet = false;
        row.claim_lapses_at = None;
        row.claim_lease_started_at = None;
        row.state_changed_at = ended;
        row.state_changed_by = None;
        row.state_changed_agent_id = None;
        if let Some(planner) = row.planner_person_id {
            let reason = if let Some(parent) = parent.filter(|parent| parent.state == "canceled") {
                Some(super::agent_departure::cascade_reason(parent.number))
            } else if let Some(reason) = inactive_goal_cancel_reason(
                write.transaction(),
                tenant,
                goal,
                write.state().settings().core.texts.reason,
            )
            .await?
            {
                Some(reason)
            } else {
                dropped_by.map(super::goals::plan_dropped_reason)
            };
            if let Some(reason) = reason {
                row.state = "canceled".into();
                row.ended_at = Some(ended);
                StoredReason::set_task(Some(&reason), row);
                suspend_claim(row);
                TASK_CANCELED
            } else {
                row.lapsed_holder = row.agent_id;
                row.person_id = planner;
                row.state = "planned".into();
                row.ended_at = None;
                let reason = lapsed_claim_reason(write, tenant, row).await?;
                StoredReason::set_task(Some(&reason), row);
                TASK_UNCLAIMED
            }
        } else {
            row.state = "failed".into();
            row.ended_at = Some(row.state_changed_at);
            StoredReason::set_task(Some(&lapse_failure(write.task_settings().lapse)), row);
            TASK_FINISHED
        }
    })
}

async fn lapsed_claim_reason(
    write: &Write<'_>,
    tenant: &str,
    row: &task::Model,
) -> anyhow::Result<StoredReason> {
    let lapse = write.task_settings().lapse;
    let agent = super::agent_names::agent_name(
        &super::agent_names::stored_agent_names(write.transaction(), tenant, &[row.space_id])
            .await?,
        row.agent_id.context("Missing previous agent")?,
    )?;
    let (count, unit) = lapse_values(lapse);
    let reason = StoredReason::coded(
        "work_end.claim_lapsed",
        message!(
            messages,
            "work-end-claim-lapsed",
            agent = Value::Text(agent),
            count = Value::Count(count),
            unit = Value::Text(unit.into())
        ),
    );
    Ok(reason)
}

pub(super) fn inactive_goal_reason(
    goal: &space_goal::Model,
    names: &HashMap<String, String>,
    reason_limit: usize,
) -> Option<StoredReason> {
    if goal.state == "active" {
        return None;
    }
    let goal_key = format_key(KeyKind::Goal, goal.number);
    if goal.state == "achieved" {
        return Some(super::goals::goal_achieved_reason(&goal_key));
    }
    if goal.state == "proposed" {
        return Some(super::goals::goal_returned_reason(&goal_key));
    }
    if goal.state == "declined" {
        return Some(StoredReason::coded(
            "work_end.not_needed",
            message!(messages, "work-end-not-needed"),
        ));
    }
    let dropper = goal
        .finished_by_person_id
        .and_then(|id| names.get(&id.to_string()))
        .map(String::as_str);
    Some(super::goals::goal_dropped_reason(
        &goal_key,
        dropper,
        reason_limit,
    ))
}

pub(super) async fn inactive_goal_cancel_reason(
    tx: &DatabaseTransaction,
    tenant: &str,
    goal: Option<&space_goal::Model>,
    reason_limit: usize,
) -> Result<Option<StoredReason>, sea_orm::DbErr> {
    let Some(goal) = goal.filter(|goal| goal.state != "active") else {
        return Ok(None);
    };
    let names = if let Some(person_id) = goal.finished_by_person_id {
        super::people::people_names(tx, tenant, &[person_id.to_string()]).await?
    } else {
        HashMap::new()
    };
    Ok(inactive_goal_reason(goal, &names, reason_limit))
}

pub(in crate::domain) async fn finish_canceled_task(
    write: &mut Write<'_>,
    tenant: &str,
    caller: Option<&Caller>,
    (roots, rows): (&[task::Model], Vec<task::Model>),
    (now_ms, ended_at): (i64, DateTimeWithTimeZone),
) -> anyhow::Result<()> {
    let (planned_ids, held_ids) = cascade_walk(roots, &rows);
    let (mut planned, mut held) = (Vec::new(), Vec::new());
    for row in rows {
        if planned_ids.contains(&row.id) {
            planned.push(row);
        } else if held_ids.contains(&row.id) {
            held.push(row);
        }
    }
    cancel_cascaded_planned(write, caller, roots, &mut planned, ended_at).await?;
    let mut ended = roots.to_vec();
    ended.extend(planned.iter().cloned());
    let ended_ids: Vec<Uuid> = ended.iter().map(|t| t.id).collect();
    withdraw_tasks_requests(write, (tenant, caller.map(Caller::person_id)), &ended).await?;
    queue_upstream_canceled(write, tenant, &ended_ids, &held_child_recipients(&held)).await?;
    let stored_tenant = require_stored_id(tenant)?;
    queue_pursuer_cancellations(write, stored_tenant, caller, (roots, &ended), ended_at).await?;
    queue_held_parent_cancellations(write, stored_tenant, &held, ended_at);
    for task in &planned {
        task_event(write, tenant, task, (TASK_CANCELED, "planned"), now_ms)?;
    }
    Ok(())
}

pub(super) fn held_child_recipients(held: &[task::Model]) -> Vec<(Uuid, Uuid)> {
    held.iter()
        .filter_map(|child| child.holder.map(|holder| (child.id, holder)))
        .collect()
}

pub(super) fn queue_held_parent_cancellations(
    write: &mut Write<'_>,
    tenant: Uuid,
    held: &[task::Model],
    ended_at: DateTimeWithTimeZone,
) {
    for child in held {
        if let (Some(parent_id), (Some(agent_id), session)) =
            (child.parent_id, cancel_target(child))
        {
            let target = (child.space_id, agent_id);
            write.queue_arrival(
                tenant,
                NewArrival::upstream_canceled(target, child.id, parent_id, session, ended_at),
            );
        }
    }
}

async fn queue_pursuer_cancellations(
    write: &mut Write<'_>,
    tenant: Uuid,
    caller: Option<&Caller>,
    (roots, ended): (&[task::Model], &[task::Model]),
    ended_at: DateTimeWithTimeZone,
) -> anyhow::Result<()> {
    let pursuers = super::goals::current_plan_pursuers(write.transaction(), ended).await?;
    let caller_agent = caller.and_then(Caller::agent_id);
    let by_person = caller.is_some_and(|caller| !caller.is_agent());
    let actor = caller.and_then(|caller| stored_id(caller.person_id()));
    for task in ended {
        let Some(pursuit) = pursuers.get(&task.id) else {
            continue;
        };
        // A person's cancellation already told the agent of the task it named.
        let told = by_person
            && roots.iter().any(|root| root.id == task.id)
            && cancel_target(task).0 == Some(pursuit.agent_id);
        if told || caller_agent == Some(pursuit.agent_id) {
            continue;
        }
        let target = (task.space_id, pursuit.agent_id);
        write.queue_arrival(
            tenant,
            NewArrival::cancellation(target, task.id, actor, None, ended_at),
        );
    }
    Ok(())
}

async fn cancel_cascaded_planned(
    write: &Write<'_>,
    caller: Option<&Caller>,
    roots: &[task::Model],
    planned: &mut [task::Model],
    ended_at: DateTimeWithTimeZone,
) -> anyhow::Result<()> {
    let numbers: HashMap<_, _> = roots
        .iter()
        .chain(planned.iter())
        .map(|task| (task.id, task.number))
        .collect();
    let actor = caller
        .map(|c| require_stored_id(c.person_id()))
        .transpose()?;
    let actor_agent = caller.and_then(Caller::agent_id);
    let mut reasons = BTreeMap::<StoredReason, Vec<Uuid>>::new();
    let mut canceled = Vec::new();
    for task in planned.iter_mut() {
        let Some(parent_number) = task.parent_id.and_then(|id| numbers.get(&id).copied()) else {
            continue;
        };
        let reason = cascade_reason(parent_number);
        reasons.entry(reason).or_default().push(task.id);
        task.state = "canceled".into();
        task.ended_at = Some(ended_at);
        canceled.push(task.clone());
    }
    if reasons.is_empty() {
        return Ok(());
    }
    let grouped: BTreeMap<&StoredReason, Vec<Uuid>> =
        reasons.iter().map(|(k, v)| (k, v.clone())).collect();
    let model = task::ActiveModel {
        state: Set("canceled".into()),
        state_changed_by: Set(actor),
        state_changed_agent_id: Set(actor_agent),
        state_changed_at: Set(ended_at),
        ended_at: Set(Some(ended_at)),
        claim_lapses_at: Set(None),
        claim_lease_started_at: Set(None),
        claim_lapsed_at: Set(None),
        quiet: Set(false),
        holder: Set(None),
        holding_sign_in_id: Set(None),
        holding_session_key: Set(None),
        ..Default::default()
    };
    TaskRepository::builder()
        .connection(write.transaction())
        .build()
        .end_departed_tasks(&grouped, model, false)
        .await?;
    record_goal_states(write.transaction(), &canceled, ended_at).await?;
    Ok(())
}

pub(in crate::domain) async fn open_descendant_ids(
    tx: &DatabaseTransaction,
    root_ids: &[Uuid],
) -> Result<Vec<Uuid>, sea_orm::DbErr> {
    let repo = TaskRepository::builder().connection(tx).build();
    let (mut frontier, mut seen) = (root_ids.to_vec(), BTreeSet::new());
    while !frontier.is_empty() {
        let children = repo.open_child_ids(&frontier).await?;
        frontier.clear();
        for id in children {
            if seen.insert(id) {
                frontier.push(id);
            }
        }
    }
    Ok(seen.into_iter().collect())
}

async fn lock_open_descendants(
    tx: &DatabaseTransaction,
    root_id: Uuid,
) -> Result<Vec<task::Model>, sea_orm::DbErr> {
    let ids = open_descendant_ids(tx, &[root_id]).await?;
    TaskRepository::builder()
        .connection(tx)
        .build()
        .lock_no_key_update(&ids)
        .await
}

pub(in crate::domain) fn cascade_walk(
    roots: &[task::Model],
    rows: &[task::Model],
) -> (BTreeSet<Uuid>, BTreeSet<Uuid>) {
    let mut by_parent: HashMap<Uuid, Vec<&task::Model>> = HashMap::new();
    for row in rows {
        if let Some(parent_id) = row.parent_id {
            by_parent.entry(parent_id).or_default().push(row);
        }
    }
    let (mut planned, mut held) = (BTreeSet::new(), BTreeSet::new());
    let mut frontier: Vec<_> = roots.iter().map(|root| root.id).collect();
    while let Some(parent_id) = frontier.pop() {
        let Some(children) = by_parent.remove(&parent_id) else {
            continue;
        };
        for child in children {
            match child.state.as_str() {
                "planned" if planned.insert(child.id) => frontier.push(child.id),
                "working" | "waiting" => {
                    held.insert(child.id);
                }
                _ => {}
            }
        }
    }
    (planned, held)
}

pub(super) fn suspend_claim(row: &mut task::Model) {
    row.claim_lapses_at = None;
    row.claim_lease_started_at = None;
    row.claim_lapsed_at = None;
    row.quiet = false;
}

enum LeaseRenewal {
    HolderWrite,
    LeaseOnly,
}

async fn lock_worker_goals(
    write: &Write<'_>,
    observed: &task::Model,
) -> Result<Option<Vec<space_goal::Model>>, DbErr> {
    let tx = write.transaction();
    let descendants = if observed.planner_person_id.is_some() {
        open_descendant_ids(tx, &[observed.id]).await?
    } else {
        Vec::new()
    };
    let tasks = TaskRepository::builder()
        .connection(tx)
        .build()
        .by_ids(&descendants)
        .await?;
    let ids = unique_uuids(
        &observed
            .goal_id
            .into_iter()
            .chain(tasks.iter().filter_map(|t| t.goal_id))
            .collect::<Vec<_>>(),
    );
    let goals = GoalRepository::builder()
        .connection(tx)
        .build()
        .try_lock_by_ids(&ids)
        .await?;
    Ok((goals.len() == ids.len()).then_some(goals))
}

#[cfg(test)]
mod tests {
    use super::{Duration, lapse_values};

    #[test]
    fn lapse_values_name_largest_whole_unit_up_to_hours() {
        for (seconds, words) in [
            (86_400, (24, "h")),
            (172_800, (48, "h")),
            (5_400, (90, "min")),
            (90, (90, "s")),
        ] {
            assert_eq!(lapse_values(Duration::from_secs(seconds)), words);
        }
    }
}
