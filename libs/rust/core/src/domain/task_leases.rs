use std::collections::{BTreeMap, HashMap};
use std::mem::replace;
use std::time::Duration;

use anyhow::Context;
use sea_orm::prelude::DateTimeWithTimeZone;
use sea_orm::{ActiveModelTrait, ConnectionTrait, EntityTrait, IntoActiveModel};
use serde::Serialize;
use typed_builder::TypedBuilder;
use utoipa::ToSchema;
use uuid::Uuid;

use super::request_arrivals::NewArrival;
use super::stored::{require_stored_id, stored_id, stored_time, wire_time};
use super::task_access::{TaskAction, check_task};
use super::tasks::{TaskError, TaskTarget, TaskWrite};
use super::tenants::lock_live_job_tenant;
use crate::entity::{space, space_person_request as request, space_task as task};
use crate::operation::object_refs;
use crate::repository::{
    AgentActivityRepository, CheckpointRepository, TaskRepository, TaskSnapshot,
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
/// `not_started` and `agent_silent` appear only on single-task reads, never in lists.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum TaskFlagKind {
    /// Waiting task whose holding agent has made no recorded call for at least 24 hours.
    AgentSilent,
    /// Working task whose claim lease has lapsed.
    ClaimLapsed,
    /// Planned task unstarted for at least 24 hours.
    NotStarted,
    /// Working task with no recent writes beyond its quiet threshold.
    Quiet,
}

impl TaskFlagKind {
    /// Returns whether this flag kind is included in task list summaries.
    pub const fn shown_in_list(self) -> bool {
        match self {
            Self::AgentSilent | Self::NotStarted => false,
            Self::ClaimLapsed | Self::Quiet => true,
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
    require_live_claim(write, caller, &row, now)?;
    let before_state = row.state.clone();
    let mut cleaner = crate::TextSanitizer::new();
    let reason = super::task_endings::apply_cancel(
        write.transaction(),
        caller,
        path_space,
        &mut row,
        (input.reason, input.side_effects, &mut cleaner),
    )
    .await?;
    confirm_abandoned(write, caller, &row, input.confirm).await?;
    let target_agent = row.holder.or(row.agent_id);
    let target_session = row
        .holder
        .filter(|holder| Some(*holder) == target_agent)
        .and(row.holding_sign_in_id.zip(row.holding_session_key.clone()));
    let before = flags(&row, now);
    super::task_state::change_state(
        &mut row,
        super::TaskState::Canceled,
        Some(reason),
        caller,
        now,
    )?;
    flag_event(write, &caller.tenant_id, &row, &before, now)?;
    let row = row
        .into_active_model()
        .reset_all()
        .update(write.transaction())
        .await?;
    super::request_decide::withdraw_task_requests(
        write,
        (&caller.tenant_id, Some(caller.person_id())),
        &row,
    )
    .await
    .map_err(anyhow::Error::from)?;
    record_cancel_arrival(write, caller, &row, (target_agent, target_session), now).await?;
    task_event(
        write,
        &caller.tenant_id,
        &row,
        (TASK_CANCELED, &before_state),
        now,
    )?;
    super::tasks::task_write_response(write, caller, row, cleaner.into_removals()).await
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

pub(super) fn flags(row: &task::Model, now: i64) -> Vec<TaskFlag> {
    let working = row.state == "working";
    [
        (
            working && row.quiet,
            TaskFlagKind::Quiet,
            format!(
                "Quiet for {}",
                age(now - wire_time(row.last_holder_write_at))
            ),
        ),
        (
            working && row.claim_lapses_at.is_some_and(|at| wire_time(at) <= now),
            TaskFlagKind::ClaimLapsed,
            "claim lapsed".into(),
        ),
        (
            row.state == "planned" && now - wire_time(row.state_changed_at) >= DAY_MS,
            TaskFlagKind::NotStarted,
            format!(
                "planned {} · not started",
                age(now - wire_time(row.state_changed_at))
            ),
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
    Ok(agent_silent_flag(last_call, now))
}

pub(super) fn agent_silent_flag(
    last_call: Option<DateTimeWithTimeZone>,
    now: i64,
) -> Option<TaskFlag> {
    last_call
        .and_then(|at| silent_elapsed(at, now))
        .map(|elapsed| TaskFlag {
            kind: TaskFlagKind::AgentSilent,
            words: format!("agent silent for {}", age(elapsed)),
        })
}

fn require_live_claim(
    write: &Write<'_>,
    caller: &Caller,
    row: &task::Model,
    now: i64,
) -> Result<(), super::TaskAccessError> {
    let grace = millis(write.task_timers().lapse)?;
    if row.state == "working"
        && row
            .claim_lapses_at
            .is_some_and(|at| now >= wire_time(at) + grace)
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
    require_live_claim(write, caller, row, now)?;
    let before = flags(row, now);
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
    flag_event(write, &caller.tenant_id, row, &before, now)?;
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

pub(super) async fn reconcile_wait(
    write: &mut Write<'_>,
    row: &mut task::Model,
    at: i64,
) -> anyhow::Result<()> {
    if !matches!(row.state.as_str(), "working" | "waiting") {
        return Ok(());
    }
    let next = wait_snapshot(write, row.id).await?;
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
        row.clone()
            .into_active_model()
            .reset_all()
            .update(write.transaction())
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
        let before_flags = flags(&before, write.now_millis()?);
        let flag_at = if before.state == "waiting" && row.state == "working" {
            row.claim_lease_started_at.map_or(at, wire_time)
        } else {
            at
        };
        flag_event(write, &tenant, row, &before_flags, flag_at)?;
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
    let Some(task_id) = row.from_task_id else {
        return Ok(None);
    };
    let Some(mut task) = TaskRepository::builder()
        .connection(write.transaction())
        .build()
        .lock_by_id(&task_id.to_string())
        .await?
    else {
        return Ok(None);
    };
    let before = task.clone();
    let at = row
        .decided_at
        .map(wire_time)
        .unwrap_or(wire_time(row.created_at));
    reconcile_wait(write, &mut task, at).await?;
    if row.blocking && task.state == "waiting" && row.created_at > task.last_activity_at {
        task.last_activity_at = row.created_at;
        task.clone()
            .into_active_model()
            .reset_all()
            .update(write.transaction())
            .await?;
    }
    Ok((before.state != task.state).then(|| object_refs("task", task.id, Some(task.space_id))))
}

pub async fn change_lapsed_claims(write: &mut Write<'_>) -> anyhow::Result<bool> {
    write.begin_task_time(WriteOperation::ChangeLapsedClaims)?;
    let Some(mut row) = lock_next_lapsed_claim(write).await? else {
        write.finish_without_record();
        return Ok(false);
    };
    let now = write.now_millis()?;
    reconcile_wait(write, &mut row, now).await?;
    if row.state == "waiting" {
        return Ok(true);
    }
    let tenant = task_tenant(write, &row).await?;
    let deadline = wire_time(row.claim_lapses_at.context("Missing claim deadline")?);
    if row.claim_lapsed_at.is_none() {
        let before = flags(&row, deadline - 1);
        row.claim_lapsed_at = row.claim_lapses_at;
        flag_event(write, &tenant, &row, &before, deadline)?;
    }
    let ended = deadline + millis(write.task_timers().lapse)?;
    if now >= ended {
        let before = flags(&row, now);
        let before_state = row.state.clone();
        let kind = lapse_outcome(write, &mut row).await?;
        row.clone()
            .into_active_model()
            .reset_all()
            .update(write.transaction())
            .await?;
        if kind == TASK_FINISHED {
            super::request_decide::withdraw_task_requests(write, (&tenant, None), &row).await?;
        }
        flag_event(write, &tenant, &row, &before, ended)?;
        task_event(write, &tenant, &row, (kind, &before_state), ended)?;
    } else {
        row.into_active_model()
            .reset_all()
            .update(write.transaction())
            .await?;
    }
    Ok(true)
}

async fn lock_next_lapsed_claim(write: &Write<'_>) -> anyhow::Result<Option<task::Model>> {
    let repository = TaskRepository::builder()
        .connection(write.transaction())
        .build();
    let cutoff = stored_time(write.clock_millis()?)?;
    let mut after = None;
    while let Some(observed) = repository
        .next_lapsed(cutoff, write.task_timers().lapse, after)
        .await?
    {
        if let Some(row) = lock_worker_task(write, &observed).await?
            && row.state == "working"
            && row.claim_lapses_at == observed.claim_lapses_at
            && row.claim_lapsed_at == observed.claim_lapsed_at
        {
            return Ok(Some(row));
        }
        after = Some((
            observed.claim_lapses_at.context("Missing claim deadline")?,
            observed.id,
        ));
    }
    Ok(None)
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
    let Some(mut row) = lock_worker_task(write, &observed)
        .await?
        .filter(|row| matches!(row.state.as_str(), "working" | "waiting"))
    else {
        write.finish_without_record();
        return Ok(Some(observed.id));
    };
    let now = write.now_millis()?;
    let tenant = task_tenant(write, &row).await?;
    let before = flags(&row, now);
    reconcile_wait(write, &mut row, now).await?;
    let gaps = CheckpointRepository::builder()
        .connection(write.transaction())
        .build()
        .median_gaps(
            require_stored_id(&tenant)?,
            row.holder.into_iter().collect(),
        )
        .await?;
    let quiet = quiet(&row, now, &gaps, write.task_timers())?;
    if quiet != row.quiet {
        row.quiet = quiet;
        row.clone()
            .into_active_model()
            .reset_all()
            .update(write.transaction())
            .await?;
        flag_event(write, &tenant, &row, &before, now)?;
    }
    write.finish_without_record();
    Ok(Some(row.id))
}

async fn lock_worker_task(
    write: &Write<'_>,
    observed: &task::Model,
) -> anyhow::Result<Option<task::Model>> {
    if !lock_live_job_tenant(write.transaction(), observed.tenant_id).await? {
        return Ok(None);
    }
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
    Ok(Some(row))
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
        (kind, before, TaskFinishDelivery::WithoutReview),
        at,
    )
}

pub(super) fn task_event_with_delivery(
    write: &mut Write<'_>,
    tenant: &str,
    row: &task::Model,
    (kind, before, delivery): (EventKind, &str, TaskFinishDelivery),
    at: i64,
) -> anyhow::Result<()> {
    let mut reference = object_refs("task", row.id, Some(row.space_id));
    reference.version = (row.result_version > 0).then_some(row.result_version);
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
            && write
                .task_fact_caller(at)
                .is_some_and(|c| !c.is_agent() && c.person_id() != row.person_id.to_string()))
    {
        vec![row.person_id]
    } else {
        Vec::new()
    };
    write.record_task_fact(
        kind,
        tenant,
        (
            vec![reference],
            BTreeMap::from([
                ("before".into(), serde_json::json!(before)),
                ("after".into(), serde_json::json!(row.state)),
                ("agent".into(), serde_json::json!(row.agent_id)),
                ("recipients".into(), serde_json::json!(recipients)),
            ]),
        ),
        at,
    )
}

pub(super) fn flag_event(
    write: &mut Write<'_>,
    tenant: &str,
    row: &task::Model,
    before: &[TaskFlag],
    at: i64,
) -> anyhow::Result<()> {
    let after = flags(row, at);
    let kinds = |flags: &[TaskFlag]| flags.iter().map(|f| f.kind).collect::<Vec<_>>();
    if kinds(before) != kinds(&after) {
        write.record_task_fact(
            TASK_FLAGS_CHANGED,
            tenant,
            (
                vec![object_refs("task", row.id, Some(row.space_id))],
                BTreeMap::from([
                    ("before".into(), serde_json::json!({"flags":kinds(before)})),
                    ("after".into(), serde_json::json!({"flags":kinds(&after),"claim_lapses_at":row.claim_lapses_at.map(wire_time),"last_holder_write_at":wire_time(row.last_holder_write_at)})),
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

fn silent_elapsed(last_call: DateTimeWithTimeZone, now: i64) -> Option<i64> {
    let elapsed = now - wire_time(last_call);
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
    let abandoned = match row.state.as_str() {
        "working" => {
            row.claim_lapses_at.is_some_and(|at| wire_time(at) <= now)
                || quiet(
                    row,
                    now,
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
        "planned" => now - wire_time(row.state_changed_at) >= DAY_MS,
        "waiting" => AgentActivityRepository::builder()
            .connection(write.transaction())
            .build()
            .lock_last_call(
                require_stored_id(&caller.tenant_id)?,
                row.holder.context("Waiting task has no holder")?,
            )
            .await?
            .and_then(|at| silent_elapsed(at, now))
            .is_some(),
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
    now: i64,
    gaps: &HashMap<Uuid, f64>,
    timers: &TaskTimers,
) -> anyhow::Result<bool> {
    let gap = gaps
        .get(&row.holder.unwrap_or_default())
        .copied()
        .unwrap_or(millis(timers.quiet_early)? as f64);
    Ok(row.state == "working"
        && (now - wire_time(row.last_holder_write_at)) as f64
            > (2.0 * gap).max(millis(timers.quiet)? as f64))
}

async fn lapse_outcome(write: &Write<'_>, row: &mut task::Model) -> anyhow::Result<EventKind> {
    Ok({
        row.holder = None;
        row.holding_sign_in_id = None;
        row.holding_session_key = None;
        row.quiet = false;
        row.claim_lapses_at = None;
        row.claim_lease_started_at = None;
        let ended = wire_time(row.claim_lapsed_at.context("Missing lapse instant")?)
            + millis(write.task_timers().lapse)?;
        row.state_changed_at = stored_time(ended)?;
        row.state_changed_by = None;
        row.state_changed_agent_id = None;
        if let Some(planner) = row.planner_person_id {
            row.lapsed_holder = row.agent_id;
            row.person_id = planner;
            row.state = "planned".into();
            row.state_reason = Some(format!(
                "{} recorded nothing for 24 h",
                super::agent_names::agent_name(
                    &super::agent_names::agent_names(write.transaction(), &[row.space_id]).await?,
                    row.agent_id.context("Missing previous agent")?
                )?
            ));
            TASK_UNCLAIMED
        } else {
            row.state = "failed".into();
            row.ended_at = Some(row.state_changed_at);
            row.state_reason = Some("Ended without a result: nothing recorded for 24 h".into());
            TASK_FINISHED
        }
    })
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
