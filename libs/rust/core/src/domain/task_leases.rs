use std::collections::{BTreeMap, HashMap};
use std::time::Duration;

use anyhow::Context;
use sea_orm::prelude::DateTimeWithTimeZone;
use sea_orm::sea_query::{
    Alias, Asterisk, Expr, ExprTrait, Func, OnConflict, Order, Query, SelectStatement,
    WindowStatement,
};
use sea_orm::{
    ActiveModelTrait, ColumnTrait, Condition, ConnectionTrait, DatabaseTransaction, DbBackend,
    EntityTrait, IntoActiveModel, QueryFilter, QueryOrder, QuerySelect, Set,
};
use serde::Serialize;
use typed_builder::TypedBuilder;
use utoipa::ToSchema;
use uuid::Uuid;

use super::stored::{require_stored_id, stored_time, wire_time};
use super::task_access::{TaskAction, check_task};
use super::tasks::{TaskError, TaskTarget, TaskWrite, full_task};
use crate::entity::{
    agent_activity, space, space_checkpoint as cp, space_person_request as request,
    space_request_hold as hold, space_task as task,
};
use crate::operation::object_refs;
use crate::repository::{PersonRequestRepository, TaskRepository};
use crate::{Caller, EventKind, LibraryState, TASK_CANCELED, TASK_UNCLAIMED, Write, WriteOperation};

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
#[derive(Clone, Debug, Serialize, TypedBuilder, ToSchema)]
#[builder(field_defaults(setter(into)))]
pub struct TaskFlag {
    pub kind: &'static str,
    pub words: String,
}
#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct CancelTaskInput {
    pub reason: String,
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
            let row = agent_activity::ActiveModel {
                tenant_id: Set(tenant),
                agent_id: Set(agent),
                last_called_at: Set(now),
                created_at: Set(now),
                updated_at: Set(now),
            };
            let mut conflict = OnConflict::columns([
                agent_activity::Column::TenantId,
                agent_activity::Column::AgentId,
            ]);
            conflict
                .update_columns([
                    agent_activity::Column::LastCalledAt,
                    agent_activity::Column::UpdatedAt,
                ])
                .action_and_where(
                    Expr::col((agent_activity::Entity, agent_activity::Column::LastCalledAt))
                        .lt(now),
                );
            agent_activity::Entity::insert(row)
                .on_conflict(conflict.to_owned())
                .exec_without_returning(write.transaction())
                .await?;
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
    super::validate_reason_characters(Some(&input.reason))?;
    write
        .begin_operation(caller, WriteOperation::CancelTask, target.into())
        .await??;
    let mut row = check_task(write.access(), caller, target.check(TaskAction::Cancel)).await?;
    let now = write.now_millis()?;
    reconcile_wait(write, &mut row, now).await?;
    let mut cleaner = crate::TextSanitizer::new();
    let mut reason = input.reason;
    cleaner.clean(&mut reason, &format!("T-{}'s cancel reason", row.number));
    super::validate_reason_characters(Some(&reason)).map_err(|_| TaskError::Text {
        field: "reason",
        error: if reason.trim().is_empty() {
            super::TaskTextError::Empty
        } else {
            super::TaskTextError::TooLong(super::TASK_REASON_MAX_CHARACTERS)
        },
    })?;
    confirm_abandoned(write, caller, &row, input.confirm).await?;
    let before = flags(&row, now);
    super::task_state::change_state(
        &mut row,
        super::TaskState::Canceled,
        Some(reason),
        caller,
        write.now_millis()?,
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
    write.record(
        WriteOperation::CancelTask,
        &caller.tenant_id,
        vec![object_refs("task", row.id, Some(row.space_id))],
    );
    Ok(TaskWrite {
        read: full_task(
            &caller.tenant_id,
            write.handle(),
            row,
            None,
            write.now_millis()?,
        )
        .await?,
        removed: cleaner.into_removals(),
    })
}

pub(super) fn flags(row: &task::Model, now: i64) -> Vec<TaskFlag> {
    let working = row.state == "working";
    [
        (
            working && row.quiet,
            "quiet",
            format!(
                "Quiet for {}",
                age(now - wire_time(row.last_holder_write_at))
            ),
        ),
        (
            working && row.claim_lapsed_at.is_some(),
            "claim_lapsed",
            "claim lapsed".into(),
        ),
        (
            row.state == "planned" && now - wire_time(row.state_changed_at) >= DAY_MS,
            "not_started",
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

pub(super) async fn renew(
    write: &mut Write<'_>,
    caller: &Caller,
    row: &mut task::Model,
) -> anyhow::Result<()> {
    if row.holder != caller.agent_id() || row.holder.is_none() {
        return Ok(());
    }
    let now = write.now_millis()?;
    reconcile_wait(write, row, now).await?;
    let before = flags(row, now);
    row.last_holder_write_at = stored_time(write.now_millis()?)?;
    row.claim_lapsed_at = None;
    row.lapsed_holder = None;
    row.quiet = false;
    let deadline = stored_time(now + millis(write.task_timers().claim_lease)?)?;
    row.claim_lapses_at = (row.state == "working").then_some(deadline);
    flag_event(write, &caller.tenant_id, row, &before, now)?;
    row.clone()
        .into_active_model()
        .reset_all()
        .update(write.transaction())
        .await?;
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
    settle_task_blockers(write, row).await?;
    let blocked = PersonRequestRepository::builder()
        .connection(write.transaction())
        .build()
        .open_holding_for_tasks(&[row.id])
        .await?
        .iter()
        .any(|request| request.requester_agent_id == row.holder);
    let before = row.clone();
    let mut at = at;
    if blocked {
        row.state = "waiting".into();
        row.state_reason = None;
        suspend_claim(row);
    } else if row.state == "waiting" {
        at = last_hold_end(write, row, at).await?;
        row.state = "working".into();
        row.state_reason = None;
        row.claim_lapses_at = Some(stored_time(at + millis(write.task_timers().claim_lease)?)?);
    }
    if *row != before {
        if row.state != before.state {
            row.state_changed_at = stored_time(at)?;
            row.last_activity_at = Ord::max(row.last_activity_at, row.state_changed_at);
            row.state_changed_by = write
                .task_fact_caller(at)
                .map(|caller| require_stored_id(&caller.person_id))
                .transpose()?;
            row.state_changed_agent_id = write.task_fact_caller(at).and_then(Caller::agent_id);
        }
        row.clone()
            .into_active_model()
            .reset_all()
            .update(write.transaction())
            .await?;
        let tenant = task_tenant(write, row).await?;
        task_event(
            write,
            &tenant,
            row,
            crate::TASK_CHANGED,
            wire_time(row.state_changed_at),
        )?;
        flag_event(
            write,
            &tenant,
            row,
            &flags(&before, write.now_millis()?),
            at,
        )?;
    }
    Ok(())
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
    let now = write.now_millis()?;
    let due = task::Entity::find()
        .filter(task::Column::State.eq("working"))
        .filter(task::Column::ClaimLapsesAt.lte(stored_time(now)?))
        .filter(
            Condition::any()
                .add(task::Column::ClaimLapsedAt.is_null())
                .add(
                    task::Column::ClaimLapsedAt
                        .lte(stored_time(now - millis(write.task_timers().lapse)?)?),
                ),
        )
        .order_by_asc(task::Column::Id)
        .lock_exclusive()
        .one(write.transaction())
        .await?;
    let Some(mut row) = due else {
        write.finish_without_record();
        return Ok(false);
    };
    let tenant = task_tenant(write, &row).await?;
    let before = flags(&row, now);
    reconcile_wait(write, &mut row, now).await?;
    if row.state == "waiting" {
        write.finish_without_record();
        return Ok(true);
    }
    let kind = lapse_outcome(write, &mut row).await?;
    let repository = TaskRepository::builder()
        .connection(write.transaction())
        .build();
    let model = row.clone().into_active_model().reset_all();
    if kind == TASK_UNCLAIMED {
        repository.return_to_planners(&[row.id], model).await?;
    } else {
        repository.update(model).await?;
    }
    let at = wire_time(if kind == TASK_FLAGS_CHANGED {
        row.claim_lapsed_at.context("Missing lapse instant")?
    } else {
        row.state_changed_at
    });
    if kind == TASK_FINISHED {
        super::request_decide::withdraw_task_requests(write, (&tenant, None), &row).await?;
    }
    flag_event(write, &tenant, &row, &before, at)?;
    if kind != TASK_FLAGS_CHANGED {
        task_event(write, &tenant, &row, kind, at)?;
    }
    Ok(true)
}

pub async fn change_quiet_flags(
    write: &mut Write<'_>,
    after: Option<Uuid>,
) -> anyhow::Result<Option<Uuid>> {
    write.begin_task_time(WriteOperation::ChangeQuietFlags)?;
    let mut query = task::Entity::find().filter(task::Column::State.is_in(["working", "waiting"]));
    if let Some(after) = after {
        query = query.filter(task::Column::Id.gt(after));
    }
    let rows = query
        .order_by_asc(task::Column::Id)
        .limit(50)
        .lock_exclusive()
        .all(write.transaction())
        .await?;
    let mut gaps = HashMap::new();
    for mut row in rows.iter().cloned() {
        let tenant = task_tenant(write, &row).await?;
        if !gaps.contains_key(&tenant) {
            gaps.insert(
                tenant.clone(),
                median_gaps(
                    write.transaction(),
                    require_stored_id(&tenant)?,
                    rows.iter().filter_map(|row| row.holder).collect(),
                )
                .await?,
            );
        }
        let now = write.now_millis()?;
        let before = flags(&row, now);
        reconcile_wait(write, &mut row, now).await?;
        let quiet = quiet(
            &row,
            now,
            gaps.get(&tenant).context("Task tenant gaps missing")?,
            write.task_timers(),
        )?;
        if quiet != row.quiet {
            row.quiet = quiet;
            row.clone()
                .into_active_model()
                .reset_all()
                .update(write.transaction())
                .await?;
            flag_event(write, &tenant, &row, &before, now)?;
        }
    }
    write.finish_without_record();
    Ok(rows.last().map(|row| row.id))
}

fn task_event(
    write: &mut Write<'_>,
    tenant: &str,
    row: &task::Model,
    kind: EventKind,
    at: i64,
) -> anyhow::Result<()> {
    write.record_task_fact(
        kind,
        tenant,
        (
            vec![object_refs("task", row.id, Some(row.space_id))],
            BTreeMap::new(),
        ),
        at,
    )
}

fn flag_event(
    write: &mut Write<'_>,
    tenant: &str,
    row: &task::Model,
    before: &[TaskFlag],
    at: i64,
) -> anyhow::Result<()> {
    let after = flags(row, write.now_millis()?);
    let kinds = |flags: &[TaskFlag]| flags.iter().map(|f| f.kind).collect::<Vec<_>>();
    if kinds(before) != kinds(&after) {
        write.record_task_fact(
            TASK_FLAGS_CHANGED,
            tenant,
            (
                vec![object_refs("task", row.id, Some(row.space_id))],
                BTreeMap::from([
                    ("before".into(), serde_json::json!({"flags":before})),
                    ("after".into(), serde_json::json!({"flags":after})),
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

async fn median_gaps(
    tx: &DatabaseTransaction,
    tenant: Uuid,
    mut agents: Vec<Uuid>,
) -> anyhow::Result<HashMap<Uuid, f64>> {
    agents.sort_unstable();
    agents.dedup();
    if agents.is_empty() {
        return Ok(HashMap::new());
    }
    let gap = Alias::new("gap");
    let rank = Alias::new("rank");
    let count = Alias::new("count");
    let gaps = checkpoint_gaps(tx.get_database_backend(), tenant, agents);
    let ranked = Query::select()
        .column(cp::Column::AgentId)
        .column(gap.clone())
        .expr_window_as(
            Func::cust(Alias::new("row_number")),
            WindowStatement::partition_by(cp::Column::AgentId)
                .order_by(gap.clone(), Order::Asc)
                .take(),
            rank.clone(),
        )
        .expr_window_as(
            Expr::col(Asterisk).count(),
            WindowStatement::partition_by(cp::Column::AgentId).take(),
            count.clone(),
        )
        .from_subquery(gaps, Alias::new("gaps"))
        .to_owned();
    let query = Query::select()
        .column(cp::Column::AgentId)
        .expr_as(Expr::col(gap).avg(), Alias::new("median"))
        .from_subquery(ranked, Alias::new("ranked"))
        .and_where(Expr::col(count.clone()).gte(5))
        .and_where(
            Expr::col(rank.clone())
                .eq(Expr::col(count.clone()).add(1).div(2))
                .or(Expr::col(rank).eq(Expr::col(count).add(2).div(2))),
        )
        .group_by_col(cp::Column::AgentId)
        .to_owned();
    let rows = tx.query_all(&query).await?;
    rows.into_iter()
        .map(|row| Ok((row.try_get_by_index(0)?, row.try_get_by_index(1)?)))
        .collect()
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
            row.quiet
                || row.claim_lapses_at.is_some_and(|at| wire_time(at) <= now)
                || quiet(
                    row,
                    now,
                    &median_gaps(
                        write.transaction(),
                        require_stored_id(&caller.tenant_id)?,
                        row.holder.into_iter().collect(),
                    )
                    .await?,
                    write.task_timers(),
                )?
        }
        "planned" => now - wire_time(row.state_changed_at) >= DAY_MS,
        "waiting" => agent_activity::Entity::find_by_id((
            require_stored_id(&caller.tenant_id)?,
            row.holder.context("Waiting task has no holder")?,
        ))
        .lock_exclusive()
        .one(write.transaction())
        .await?
        .is_some_and(|activity| now - wire_time(activity.last_called_at) >= DAY_MS),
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

fn checkpoint_gaps(backend: DbBackend, tenant: Uuid, agents: Vec<Uuid>) -> SelectStatement {
    let previous = Alias::new("previous");
    let gap = Alias::new("gap");
    let prior = Query::select()
        .columns([cp::Column::AgentId, cp::Column::CreatedAt])
        .expr_window_as(
            Func::cust(Alias::new("lag")).arg(Expr::col(cp::Column::CreatedAt)),
            WindowStatement::partition_by(cp::Column::AgentId)
                .order_by(cp::Column::CreatedAt, Order::Asc)
                .order_by(cp::Column::Id, Order::Asc)
                .take(),
            previous.clone(),
        )
        .from(cp::Entity)
        .and_where(Expr::col(cp::Column::AgentId).is_in(agents))
        .and_where(
            Expr::col(cp::Column::TaskId).in_subquery(
                Query::select()
                    .column((task::Entity, task::Column::Id))
                    .from(task::Entity)
                    .inner_join(
                        space::Entity,
                        Expr::col((space::Entity, space::Column::Id))
                            .equals((task::Entity, task::Column::SpaceId)),
                    )
                    .and_where(Expr::col((space::Entity, space::Column::TenantId)).eq(tenant))
                    .to_owned(),
            ),
        )
        .to_owned();
    let difference = if backend == DbBackend::Postgres {
        Expr::expr(Func::cust(Alias::new("date_part")).args([
            Expr::val("epoch"),
            Expr::col(cp::Column::CreatedAt).sub(Expr::col(previous.clone())),
        ]))
        .mul(1000)
    } else {
        Expr::expr(Func::cust(Alias::new("julianday")).arg(Expr::col(cp::Column::CreatedAt)))
            .sub(Func::cust(Alias::new("julianday")).arg(Expr::col(previous.clone())))
            .mul(86_400_000)
    };
    Query::select()
        .column(cp::Column::AgentId)
        .expr_as(difference, gap.clone())
        .from_subquery(prior, Alias::new("prior"))
        .and_where(Expr::col(previous).is_not_null())
        .to_owned()
}

async fn last_hold_end(write: &Write<'_>, row: &task::Model, fallback: i64) -> anyhow::Result<i64> {
    let last: Option<Option<DateTimeWithTimeZone>> = request::Entity::find()
        .select_only()
        .column_as(request::Column::DecidedAt.max(), "last_end")
        .filter(request::Column::FromTaskId.eq(row.id))
        .filter(request::Column::RequesterAgentId.eq(row.holder))
        .filter(request::Column::Blocking.eq(true))
        .filter(request::Column::Kind.is_in(["question", "approval"]))
        .into_tuple()
        .one(write.transaction())
        .await?;
    Ok(last.flatten().map(wire_time).unwrap_or(fallback))
}

async fn lapse_outcome(write: &Write<'_>, row: &mut task::Model) -> anyhow::Result<EventKind> {
    Ok(if row.claim_lapsed_at.is_none() {
        row.claim_lapsed_at = row.claim_lapses_at;
        TASK_FLAGS_CHANGED
    } else {
        row.holder = None;
        row.quiet = false;
        row.claim_lapses_at = None;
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

async fn settle_task_blockers(write: &mut Write<'_>, row: &task::Model) -> anyhow::Result<()> {
    use super::request_decide::{HoldAction, lock_request, settle_or_take_back};
    let now = stored_time(write.now_millis()?)?;
    loop {
        let pending = Query::select()
            .column(request::Column::Id)
            .from(request::Entity)
            .cond_where(blocking_condition(row))
            .to_owned();
        let due = hold::Entity::find()
            .filter(hold::Column::RequestId.in_subquery(pending))
            .filter(hold::Column::State.eq("held"))
            .filter(hold::Column::DeadlineAt.lte(now))
            .order_by_asc(hold::Column::DeadlineAt)
            .order_by_asc(hold::Column::Id)
            .one(write.transaction())
            .await?;
        let Some(hold) = due else {
            return Ok(());
        };
        let mut request = lock_request(
            write,
            &hold.space_id.to_string(),
            &hold.request_id.to_string(),
        )
        .await?;
        settle_or_take_back(
            write,
            &mut request,
            now.with_timezone(&chrono::Utc),
            HoldAction::Keep,
        )
        .await?;
    }
}

fn blocking_condition(row: &task::Model) -> Condition {
    Condition::all()
        .add(request::Column::FromTaskId.eq(row.id))
        .add(request::Column::RequesterAgentId.eq(row.holder))
        .add(request::Column::Blocking.eq(true))
        .add(request::Column::Kind.is_in(["question", "approval"]))
        .add(request::Column::Status.eq("pending"))
}

pub(super) fn suspend_claim(row: &mut task::Model) {
    row.claim_lapses_at = None;
    row.claim_lapsed_at = None;
    row.quiet = false;
}
