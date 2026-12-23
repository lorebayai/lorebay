use super::request_decide::live_database_now;
use std::collections::{BTreeMap, HashMap};
use std::mem::replace;
use std::slice::from_ref;
use std::time::Duration;

use anyhow::Context;
use chrono::{DateTime, Utc};
use sea_orm::prelude::DateTimeWithTimeZone;
use sea_orm::sea_query::LockType;
use sea_orm::{
    ActiveModelTrait, ConnectionTrait, DatabaseTransaction, EntityTrait, IntoActiveModel, Set,
};
use serde::Serialize;
use typed_builder::TypedBuilder;
use utoipa::ToSchema;
use uuid::Uuid;

use super::key::{KeyKind, format_key};
use super::request_arrivals::NewArrival;
use super::space_hold::{EffectiveClaim, HoldEpisodes, effective_claim};
use super::stored::{require_stored_id, stored_id, stored_time, wire_time};
use super::task_access::{TaskAction, check_task, ended_refusal};
use super::task_links::queue_upstream_canceled;
use super::tasks::{TaskError, TaskTarget, TaskWrite};
use super::tenants::lock_live_job_tenant;
use crate::entity::{space, space_goal, space_person_request as request, space_task as task};
use crate::operation::object_refs;
use crate::repository::{
    AgentActivityRepository, CheckpointRepository, GoalRepository, TaskRepository, TaskSnapshot,
    app_hold_episodes,
};
use crate::{
    Caller, EventKind, LibraryState, TASK_CANCELED, TASK_UNCLAIMED, Write, WriteOperation,
};

pub const TASK_FLAGS_CHANGED: EventKind = EventKind {
    name: "task.flags_changed",
    version: 1,
};
pub const TASK_FINISHED: EventKind = EventKind {
    name: "task.finished",
    version: 1,
};
const DAY_MS: i64 = 86_400_000;

/// Position in a sweep of tasks whose claims may have lapsed.
pub type LapseCursor = (Option<DateTime<Utc>>, Uuid);

const LAPSE_PAGE_SIZE: u64 = 32;
const LAPSE_FAILURE: &str = "Ended without a result: nothing recorded for 24 h";

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct TaskTimers {
    #[builder(default = Duration::from_secs(1800))]
    pub claim_lease: Duration,
    #[builder(default = Duration::from_secs(86400))]
    pub lapse: Duration,
    #[builder(default = Duration::from_secs(14400))]
    pub quiet: Duration,
    #[builder(default = Duration::from_secs(1800))]
    pub quiet_early: Duration,
}
impl Default for TaskTimers {
    fn default() -> Self {
        Self::builder().build()
    }
}

#[derive(Clone, Debug, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct TaskClaim {
    pub lapses_at: i64,
    pub lapsed: bool,
}
/// Derived warning or status flag kind on a task.
///
/// `not_started`, `agent_silent` and `upstream_canceled` appear only on single-task reads, never in lists.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum TaskFlagKind {
    /// Waiting task whose holding agent has made no recorded call for at least 24 hours.
    AgentSilent,
    /// Open task blocked by a task that hasn't ended Done or Canceled.
    Blocked,
    /// Working task whose claim lease has lapsed.
    ClaimLapsed,
    /// Planned task unstarted for at least 24 hours.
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
            Self::AgentSilent | Self::NotStarted | Self::UpstreamCanceled => false,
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

/// Commits verified named-agent activity independently of the following operation.
pub async fn record_agent_call(state: &LibraryState, caller: &Caller) -> anyhow::Result<()> {
    let Some(agent) = caller.agent_id() else {
        return Ok(());
    };
    state
        .run_write(async |write| {
            write.begin_server_operation()?;
            write.handle().check_live_tenant(&caller.tenant_id).await?;
            let live = state
                .read_caller(write.transaction(), caller)
                .await?
                .ok_or(crate::CallerError::AgentNotFound)?;
            if live.agent_id() != Some(agent) {
                return Err(crate::CallerError::AgentNotFound.into());
            }
            let now = stored_time(state.now_millis()?)?;
            let tenant = require_stored_id(&caller.tenant_id)?;
            AgentActivityRepository::builder()
                .connection(write.transaction())
                .build()
                .record(tenant, agent, now)
                .await?;
            super::request_arrivals::open_session_cursor(write, caller).await?;
            write.finish_without_record();
            Ok::<_, anyhow::Error>(())
        })
        .await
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
    let mut row = check_task(write.access(), caller, target.check(TaskAction::Cancel)).await?;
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
    let holder = holding_target(&row);
    let before = current_flags(write, &row, now).await?;
    super::task_state::change_state(
        &mut row,
        super::TaskState::Canceled,
        Some(reason),
        caller,
        now,
    )?;
    flag_event(write, &caller.tenant_id, &row, &before, now).await?;
    let row = row
        .into_active_model()
        .reset_all()
        .update(write.transaction())
        .await?;
    finish_cancel_side_effects(write, caller, &row, (&before_state, holder), now).await?;
    super::tasks::task_write_response(write, caller, row, cleaner.into_removals()).await
}

struct HoldingTarget {
    agent_id: Uuid,
    session: Option<(Uuid, String)>,
}

fn holding_target(row: &task::Model) -> Option<HoldingTarget> {
    let agent_id = row.holder.or(row.agent_id)?;
    let session = row
        .holder
        .filter(|holder| *holder == agent_id)
        .and(row.holding_sign_in_id.zip(row.holding_session_key.clone()));
    Some(HoldingTarget { agent_id, session })
}

async fn finish_cancel_side_effects(
    write: &mut Write<'_>,
    caller: &Caller,
    row: &task::Model,
    (before_state, holder): (&str, Option<HoldingTarget>),
    now: i64,
) -> Result<(), TaskError> {
    super::request_decide::withdraw_task_requests(
        write,
        (&caller.tenant_id, Some(caller.person_id())),
        row,
    )
    .await
    .map_err(anyhow::Error::from)?;
    if let Some(holder) = holder {
        record_cancel_arrival(
            write,
            caller,
            row,
            (Some(holder.agent_id), holder.session),
            now,
        )
        .await?;
    }
    let ended_at = row.ended_at.unwrap_or(stored_time(now)?);
    cascade_canceled_children(write, &caller.tenant_id, Some(caller), row, (now, ended_at)).await?;
    queue_upstream_canceled(write, &caller.tenant_id, &[row.id]).await?;
    task_event(
        write,
        &caller.tenant_id,
        row,
        (TASK_CANCELED, before_state),
        now,
    )?;
    Ok(())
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

pub(super) async fn current_flags(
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
    let episodes = task_episodes(write.transaction(), from_ref(row))
        .await?
        .remove(&row.space_id)
        .unwrap_or_default();
    let timers = write.task_timers();
    let claim = task_claim_at(row, now, &episodes, timers.lapse)?;
    Ok(flags(row, now.timestamp_millis(), &episodes, claim))
}

pub(super) fn flags(
    row: &task::Model,
    now: i64,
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
            row.state == "planned" && planned_age >= DAY_MS,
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
    now: i64,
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
    Ok(agent_silent_flag(last_call, now, &episodes))
}

pub(super) fn agent_silent_flag(
    last_call: Option<DateTimeWithTimeZone>,
    now: i64,
    episodes: &HoldEpisodes,
) -> Option<TaskFlag> {
    silent_elapsed(last_call, now, episodes).map(|elapsed| TaskFlag {
        kind: TaskFlagKind::AgentSilent,
        words: format!("agent silent for {}", age(elapsed)),
    })
}

async fn require_live_claim(
    write: &Write<'_>,
    caller: &Caller,
    row: &task::Model,
    now: i64,
) -> Result<(), super::TaskAccessError> {
    let claim = current_claim(write, row, now).await?;
    if row.state == "working"
        && claim.is_some_and(|claim| {
            claim
                .grace_ends_at
                .is_some_and(|end| now >= end.timestamp_millis())
        })
    {
        return Err(if row.planner_person_id.is_some() && caller.is_agent() {
            super::TaskAccessError::ClaimLapsed(format!(
                "T-{}'s claim lapsed; its overdue return must be applied.",
                row.number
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
    let deadline = stored_time(now + millis(write.task_timers().claim_lease)?)?;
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
    ended.state_reason = Some(LAPSE_FAILURE.into());
    ended_refusal((write.state(), write.handle(), caller), &ended, error).await
}

/// Whether a task's other due Not me settle before its wait reconciles.
#[derive(Clone, Copy)]
pub(super) enum DueVoids {
    /// For the Not me now settling, which still reads as a due hold.
    Leave,
    Settle,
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
    Box::pin(apply_wait(write, row, at)).await
}

async fn apply_wait(write: &mut Write<'_>, row: &mut task::Model, at: i64) -> anyhow::Result<()> {
    if !matches!(row.state.as_str(), "working" | "waiting") {
        return Ok(());
    }
    let next = Box::pin(wait_snapshot(write, row.id)).await?;
    if !matches!(next.state.as_str(), "working" | "waiting") {
        return Ok(());
    }
    let before = replace(row, next);
    if row.state == "waiting" {
        suspend_claim(row);
        if before.state != row.state {
            let caller = write
                .task_fact_caller(at)
                .context("Waiting entry has no actor")?;
            super::task_state::record_state_change(row, caller, at)?;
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
            task_event(
                write,
                &tenant,
                row,
                (crate::TASK_CHANGED, &before.state),
                wire_time(row.state_changed_at),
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

async fn wait_snapshot(write: &Write<'_>, id: Uuid) -> anyhow::Result<task::Model> {
    let connection = write.transaction();
    let db_now = write.pick_now().await?;
    let snapshot =
        TaskSnapshot::for_tasks(connection, &[id], db_now, write.task_timers().claim_lease).await?;
    TaskRepository::builder()
        .connection(connection)
        .snapshot(Some(snapshot))
        .build()
        .by_id(&id.to_string())
        .await?
        .context("Task missing")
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
        DueVoids::Leave => Box::pin(apply_wait(write, &mut task, at)).await?,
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
        && let Some((mut row, goal, parent)) = lock_worker_task(write, &observed).await?
    {
        let now = write.now_millis()?;
        let episodes = task_episodes(write.transaction(), from_ref(&row))
            .await?
            .remove(&row.space_id)
            .unwrap_or_default();
        if !episodes.is_held() {
            reconcile_wait(write, &mut row, now).await?;
            if let Some(claim) = current_claim(write, &row, now).await?
                && lapse_due(&row, claim, stored_time(now)?.to_utc())
            {
                apply_lapse(write, row, claim, now, (goal, parent)).await?;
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
    let timers = write.task_timers();
    let candidates = TaskRepository::builder()
        .connection(tx)
        .build()
        .lapsed_candidates(
            (stored_time(now)?, db_now),
            timers.lapse,
            after,
            LAPSE_PAGE_SIZE,
        )
        .await?;
    if candidates.is_empty() {
        return Ok((None, None));
    }
    let ids: Vec<_> = candidates.iter().map(|row| row.id).collect();
    let snapshot = TaskSnapshot::for_tasks(tx, &ids, db_now, timers.claim_lease).await?;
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

async fn current_claim(
    write: &Write<'_>,
    row: &task::Model,
    now: i64,
) -> anyhow::Result<Option<EffectiveClaim>> {
    let episodes = task_episodes(write.transaction(), from_ref(row))
        .await?
        .remove(&row.space_id)
        .unwrap_or_default();
    let timers = write.task_timers();
    task_claim(row, now, &episodes, timers.lapse)
}

async fn apply_lapse(
    write: &mut Write<'_>,
    mut row: task::Model,
    claim: EffectiveClaim,
    now: i64,
    (goal, parent): (Option<space_goal::Model>, Option<task::Model>),
) -> anyhow::Result<()> {
    let tenant = task_tenant(write, &row).await?;
    if row.claim_lapsed_at.is_none() {
        record_first_lapse(write, &tenant, &mut row, claim).await?;
    }
    let observed = stored_time(now)?.to_utc();
    if let Some(end) = claim.grace_ends_at.filter(|end| *end <= observed) {
        let before = current_flags(write, &row, now).await?;
        let before_state = row.state.clone();
        let kind = lapse_outcome(
            write,
            &tenant,
            &mut row,
            end.fixed_offset(),
            (goal.as_ref(), parent.as_ref()),
        )
        .await?;
        row.clone()
            .into_active_model()
            .reset_all()
            .update(write.transaction())
            .await?;
        if matches!(kind, TASK_FINISHED | TASK_CANCELED) {
            super::request_decide::withdraw_task_requests(write, (&tenant, None), &row).await?;
        }
        if kind == TASK_CANCELED {
            cascade_canceled_children(
                write,
                &tenant,
                None,
                &row,
                (end.timestamp_millis(), end.fixed_offset()),
            )
            .await?;
            queue_upstream_canceled(write, &tenant, &[row.id]).await?;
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
    let Some((mut row, _, _)) = lock_worker_task(write, &observed)
        .await?
        .filter(|(row, _, _)| matches!(row.state.as_str(), "working" | "waiting"))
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
            write.task_timers(),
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

async fn lock_worker_task(
    write: &Write<'_>,
    observed: &task::Model,
) -> anyhow::Result<Option<(task::Model, Option<space_goal::Model>, Option<task::Model>)>> {
    if !lock_live_job_tenant(write.transaction(), observed.tenant_id).await? {
        return Ok(None);
    }
    let goal = if observed.planner_person_id.is_some()
        && let Some(goal_id) = observed.goal_id
    {
        GoalRepository::builder()
            .connection(write.transaction())
            .build()
            .share_by_id(goal_id)
            .await?
    } else {
        None
    };
    let parent = if observed.planner_person_id.is_some()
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
    if !super::space_state::open_job_space(write, row.space_id).await? {
        return Ok(None);
    }
    Ok(Some((row, goal, parent)))
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum TaskFinishDelivery {
    NoReviewerYet,
    OpenedResult,
    WithoutReview,
}

pub(super) fn task_event(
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
                TaskFinishDelivery::OpenedResult => true,
                TaskFinishDelivery::NoReviewerYet => false,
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

pub(super) fn record_flag_change(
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
fn millis(duration: Duration) -> anyhow::Result<i64> {
    Ok(i64::try_from(duration.as_millis())?)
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
    now: i64,
    episodes: &HoldEpisodes,
) -> Option<i64> {
    let elapsed = episodes.active_elapsed(wire_time(last_call?), now);
    (elapsed >= DAY_MS).then_some(elapsed)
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
                        )
                        .await?,
                    write.task_timers(),
                )?
        }
        "planned" => app.active_elapsed(wire_time(row.state_changed_at), now) >= DAY_MS,
        "waiting" => {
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
            silent_elapsed(last_call, now, &episodes).is_some()
        }
        _ => false,
    };
    if !abandoned {
        return Err(TaskError::NotAbandoned(format!(
            "T-{} isn’t abandoned, so only its agent ends it. Stopping happens in its agent’s own chat.",
            row.number
        )));
    }
    if !confirm {
        return Err(TaskError::CancelPreview(format!(
            "Cancel T-{}? This closes its record but cannot stop its agent. The person it acts for is told why.",
            row.number
        )));
    }
    Ok(())
}

fn quiet(
    row: &task::Model,
    elapsed: i64,
    gaps: &HashMap<Uuid, f64>,
    timers: &TaskTimers,
) -> anyhow::Result<bool> {
    let gap = gaps
        .get(&row.holder.unwrap_or_default())
        .copied()
        .unwrap_or(millis(timers.quiet_early)? as f64);
    Ok(row.state == "working" && elapsed as f64 > (2.0 * gap).max(millis(timers.quiet)? as f64))
}

async fn lapse_outcome(
    write: &Write<'_>,
    tenant: &str,
    row: &mut task::Model,
    ended: DateTimeWithTimeZone,
    (goal, parent): (Option<&space_goal::Model>, Option<&task::Model>),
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
            } else {
                inactive_goal_cancel_reason(write.transaction(), tenant, goal).await?
            };
            if let Some(reason) = reason {
                row.state = "canceled".into();
                row.ended_at = Some(ended);
                row.state_reason = Some(reason);
                suspend_claim(row);
                TASK_CANCELED
            } else {
                row.lapsed_holder = row.agent_id;
                row.person_id = planner;
                row.state = "planned".into();
                row.ended_at = None;
                row.state_reason = Some(format!(
                    "{} recorded nothing for 24 h",
                    super::agent_names::agent_name(
                        &super::agent_names::agent_names(write.transaction(), &[row.space_id])
                            .await?,
                        row.agent_id.context("Missing previous agent")?
                    )?
                ));
                TASK_UNCLAIMED
            }
        } else {
            row.state = "failed".into();
            row.ended_at = Some(row.state_changed_at);
            row.state_reason = Some(LAPSE_FAILURE.into());
            TASK_FINISHED
        }
    })
}

pub(super) fn inactive_goal_reason(
    goal: &space_goal::Model,
    names: &HashMap<String, String>,
) -> Option<String> {
    if goal.state == "active" {
        return None;
    }
    let goal_key = format_key(KeyKind::Goal, goal.number);
    let dropper = goal
        .finished_by_person_id
        .and_then(|id| names.get(&id.to_string()))
        .map_or("Someone", String::as_str);
    Some(super::goals::goal_dropped_reason(&goal_key, dropper))
}

pub(super) async fn inactive_goal_cancel_reason(
    tx: &DatabaseTransaction,
    tenant: &str,
    goal: Option<&space_goal::Model>,
) -> Result<Option<String>, sea_orm::DbErr> {
    let Some(goal) = goal.filter(|goal| goal.state != "active") else {
        return Ok(None);
    };
    let names = if let Some(person_id) = goal.finished_by_person_id {
        super::people::people_names(tx, tenant, &[person_id.to_string()]).await?
    } else {
        HashMap::new()
    };
    Ok(inactive_goal_reason(goal, &names))
}

pub(super) async fn cancel_planned_tasks(
    write: &mut Write<'_>,
    tenant: &str,
    actor_person: Option<&str>,
    planned: &[task::Model],
    now_ms: i64,
) -> anyhow::Result<()> {
    let Some(sample) = planned.first() else {
        return Ok(());
    };
    let ids: Vec<_> = planned.iter().map(|task| task.id).collect();
    let update = task::ActiveModel {
        state: Set(sample.state.clone()),
        state_reason: Set(sample.state_reason.clone()),
        state_changed_by: Set(sample.state_changed_by),
        state_changed_agent_id: Set(sample.state_changed_agent_id),
        state_changed_at: Set(sample.state_changed_at),
        ended_at: Set(sample.ended_at),
        claim_lapses_at: Set(sample.claim_lapses_at),
        claim_lease_started_at: Set(sample.claim_lease_started_at),
        claim_lapsed_at: Set(sample.claim_lapsed_at),
        quiet: Set(sample.quiet),
        holder: Set(sample.holder),
        holding_sign_in_id: Set(sample.holding_sign_in_id),
        holding_session_key: Set(sample.holding_session_key.clone()),
        ..Default::default()
    };
    TaskRepository::builder()
        .connection(write.transaction())
        .build()
        .cancel_tasks(&ids, update)
        .await?;
    super::request_decide::withdraw_tasks_requests(write, (tenant, actor_person), planned)
        .await
        .map_err(anyhow::Error::from)?;
    queue_upstream_canceled(write, tenant, &ids).await?;
    for task in planned {
        task_event(write, tenant, task, (TASK_CANCELED, "planned"), now_ms)?;
    }
    Ok(())
}

async fn cascade_canceled_children(
    write: &mut Write<'_>,
    tenant: &str,
    caller: Option<&Caller>,
    root: &task::Model,
    (now_ms, ended_at): (i64, DateTimeWithTimeZone),
) -> anyhow::Result<()> {
    let mut frontier = vec![(root.id, root.number)];
    while !frontier.is_empty() {
        let parent_numbers: HashMap<Uuid, i64> = frontier.iter().copied().collect();
        let parent_ids: Vec<Uuid> = frontier.iter().map(|(id, _)| *id).collect();
        let children = TaskRepository::builder()
            .connection(write.transaction())
            .build()
            .lock_open_children(&parent_ids)
            .await?;
        if children.is_empty() {
            break;
        }
        let (planned, held): (Vec<_>, Vec<_>) = children
            .into_iter()
            .partition(|task| task.state == "planned");
        let mut by_parent: BTreeMap<Uuid, Vec<task::Model>> = BTreeMap::new();
        let mut next_frontier = Vec::new();
        for mut child in planned {
            let Some(parent_id) = child.parent_id else {
                continue;
            };
            let reason = super::agent_departure::cascade_reason(parent_numbers[&parent_id]);
            if let Some(caller) = caller {
                super::task_state::change_state(
                    &mut child,
                    super::TaskState::Canceled,
                    Some(reason),
                    caller,
                    now_ms,
                )?;
            } else {
                child.state = "canceled".into();
                child.state_reason = Some(reason);
                child.state_changed_by = None;
                child.state_changed_agent_id = None;
                child.state_changed_at = ended_at;
                child.ended_at = Some(ended_at);
                suspend_claim(&mut child);
            }
            next_frontier.push((child.id, child.number));
            by_parent.entry(parent_id).or_default().push(child);
        }
        let actor_person = caller.map(Caller::person_id);
        for group in by_parent.into_values() {
            cancel_planned_tasks(write, tenant, actor_person, &group, now_ms).await?;
        }
        notify_held_children(write, tenant, held, ended_at)?;
        frontier = next_frontier;
    }
    Ok(())
}

async fn record_first_lapse(
    write: &mut Write<'_>,
    tenant: &str,
    row: &mut task::Model,
    claim: EffectiveClaim,
) -> anyhow::Result<()> {
    let before = current_flags_at(
        write,
        row,
        claim.lapses_at - chrono::Duration::microseconds(1),
    )
    .await?;
    row.claim_lapses_at = Some(claim.lapses_at.fixed_offset());
    row.claim_lapsed_at = row.claim_lapses_at;
    row.claim_lease_started_at = Some(claim.started_at.fixed_offset());
    let after = current_flags_at(write, row, claim.lapses_at).await?;
    record_flag_change(write, tenant, row, (&before, &after), claim.lapses_at)
}

fn notify_held_children(
    write: &mut Write<'_>,
    tenant: &str,
    held: Vec<task::Model>,
    ended_at: DateTimeWithTimeZone,
) -> anyhow::Result<()> {
    let stored_tenant = require_stored_id(tenant)?;
    for child in held {
        let Some((parent_id, holder)) = child.parent_id.zip(holding_target(&child)) else {
            continue;
        };
        write.queue_arrival(
            stored_tenant,
            NewArrival::upstream_canceled(
                (child.space_id, holder.agent_id),
                child.id,
                parent_id,
                holder.session,
                ended_at,
            ),
        );
    }
    Ok(())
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
