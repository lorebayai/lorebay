use std::cmp::Reverse;
use std::slice::from_ref;

use chrono::{DateTime, FixedOffset, Utc};
use lorebay_database::cursor_timestamp;
use lorebay_messages::Catalogs;
use lorebay_types::{CursorBinding, KeysetPosition, SortKey};
use sea_orm::sea_query::{CaseStatement, Expr, ExprTrait, Func};
use sea_orm::{
    ColumnTrait, DatabaseTransaction, FromQueryResult, QueryFilter, QueryOrder, QuerySelect,
};
use serde_json::Value;
use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::done_lately::asked_spaces;
use super::key::{KeyKind, format_key};
use super::pagination::{cursor_binding, decode_keyset, encode_keyset};
use super::returned_failed::{Readable, check_space_live, failed_tasks, returned_verdicts};
use super::stored::{require_stored_id, wire_time};
use super::tasks::LIST_TASKS;
use crate::entity::{
    space_task as task, space_task_result as result, space_task_verdict as verdict,
};
use crate::{
    AgentFileError, CallTarget, Caller, LibraryState, NamedSpace, Page, PageOptions, SpaceIdentity,
    StoredReason, encode_task_id,
};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TaskOutcomeKind {
    Declined,
    Failed,
    Returned,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct TaskOutcome {
    pub id: Uuid,
    pub kind: TaskOutcomeKind,
    pub at: i64,
    pub task_id: String,
    pub task_key: String,
    pub title: String,
    pub result: Option<(Uuid, i64)>,
    pub agent: Option<(Uuid, String)>,
    pub reason_code: Option<String>,
    pub reason: Option<String>,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct TaskOutcomes {
    pub space: SpaceIdentity,
    pub page: Page<TaskOutcome>,
}

#[derive(Clone, Debug, FromQueryResult)]
struct VerdictRow {
    id: Uuid,
    at: DateTime<FixedOffset>,
    goal: Option<Uuid>,
    task: Uuid,
    task_random_id: Uuid,
    number: i64,
    title: String,
    agent: Uuid,
    result_id: Uuid,
    result_version: i64,
    reason_code: Option<String>,
    reason: Option<String>,
}

#[derive(Clone, Debug, FromQueryResult)]
struct FailedRow {
    id: Uuid,
    at: DateTime<FixedOffset>,
    goal: Option<Uuid>,
    task: Uuid,
    task_random_id: Uuid,
    number: i64,
    title: String,
    agent: Option<Uuid>,
    reason_code: String,
    state_reason: Option<String>,
    state_reason_code: Option<String>,
    state_reason_values: Option<Value>,
}

struct Candidate {
    id: Uuid,
    at: DateTime<FixedOffset>,
    kind: TaskOutcomeKind,
    goal: Option<Uuid>,
    task: Uuid,
    task_random_id: Uuid,
    number: i64,
    title: String,
    agent: Option<Uuid>,
    result: Option<(Uuid, i64)>,
    reason_code: Option<String>,
    reason: Option<String>,
}

impl Candidate {
    fn from_verdict(kind: TaskOutcomeKind, row: VerdictRow) -> Self {
        Self {
            id: row.id,
            at: row.at,
            kind,
            goal: row.goal,
            task: row.task,
            task_random_id: row.task_random_id,
            number: row.number,
            title: row.title,
            agent: Some(row.agent),
            result: Some((row.result_id, row.result_version)),
            reason_code: row.reason_code,
            reason: row.reason,
        }
    }

    fn from_failed(row: FailedRow, catalogs: &Catalogs) -> Self {
        let reason = StoredReason::from_columns(
            &row.state_reason,
            &row.state_reason_code,
            &row.state_reason_values,
        )
        .map(|stored| stored.message(catalogs).english());
        Self {
            id: row.id,
            at: row.at,
            kind: TaskOutcomeKind::Failed,
            goal: row.goal,
            task: row.task,
            task_random_id: row.task_random_id,
            number: row.number,
            title: row.title,
            agent: row.agent,
            result: None,
            reason_code: Some(row.reason_code),
            reason,
        }
    }

    fn position(&self) -> (DateTime<Utc>, Uuid) {
        (self.at.with_timezone(&Utc), self.id)
    }

    fn into_outcome(self, agent: Option<(Uuid, String)>) -> TaskOutcome {
        TaskOutcome {
            id: self.id,
            kind: self.kind,
            at: wire_time(self.at),
            task_id: encode_task_id(self.task_random_id),
            task_key: format_key(KeyKind::Task, self.number),
            title: self.title,
            result: self.result,
            agent,
            reason_code: self.reason_code,
            reason: self.reason,
        }
    }
}

/// Lists returned results, declined results and failed tasks in one space, newest first.
pub async fn list_task_outcomes(
    state: &LibraryState,
    caller: &Caller,
    named: NamedSpace<'_>,
    page: PageOptions,
) -> Result<TaskOutcomes, AgentFileError> {
    caller.person()?;
    page.validate(state.settings().core.pages.largest)?;
    if named.slug_or_id.is_none() && named.id.is_none() {
        return Err(AgentFileError::NotFound);
    }
    state
        .run_read(caller, LIST_TASKS, CallTarget::None, async |handle| {
            let (space, _) = asked_spaces(state, handle, caller, (named, LIST_TASKS)).await?;
            let space = space.ok_or(AgentFileError::NotFound)?;
            let tenant = require_stored_id(&caller.tenant_id)?;
            let space_id = require_stored_id(&space.id)?;
            let binding = cursor_binding(format!("task-outcomes:{}", space.id), 1, caller);
            let after = decode_after(&binding, page.cursor.as_deref())?;
            let tx = handle.transaction();
            check_space_live(tx, tenant, space_id).await?;
            let limit = page.page_size as usize;
            let want = limit.saturating_add(1);
            let mut visible = Vec::with_capacity(want);
            let mut position = after;
            loop {
                let mut batch = fetch_batch(
                    tx,
                    (tenant, space_id),
                    handle.catalogs(),
                    position,
                    want as u64,
                )
                .await?;
                batch.sort_by_key(|left| Reverse(left.position()));
                batch.truncate(want);
                let exhausted = batch.len() < want;
                position = batch.last().map(Candidate::position);
                append_visible(tx, (tenant, space_id), (state, caller), batch, &mut visible)
                    .await?;
                if exhausted || visible.len() >= want {
                    break;
                }
            }
            let more = visible.len() > limit;
            visible.truncate(limit);
            let next_cursor = visible.last().filter(|_| more).map(|(position, _)| {
                encode_keyset(&binding, SortKey::Time(position.0.into()), position.1)
            });
            let items = visible.into_iter().map(|(_, item)| item).collect();
            Ok(TaskOutcomes {
                space,
                page: Page { items, next_cursor },
            })
        })
        .await
}

fn decode_after(
    binding: &CursorBinding,
    cursor: Option<&str>,
) -> Result<Option<(DateTime<Utc>, Uuid)>, AgentFileError> {
    let Some(KeysetPosition { sort_key, id }) =
        decode_keyset(binding, cursor, AgentFileError::InvalidCursor)?
    else {
        return Ok(None);
    };
    let SortKey::Time(at) = sort_key else {
        return Err(AgentFileError::InvalidCursor);
    };
    let at = cursor_timestamp(at).ok_or(AgentFileError::InvalidCursor)?;
    Ok(Some((at, id)))
}

async fn append_visible(
    tx: &DatabaseTransaction,
    scope: (Uuid, Uuid),
    caller: (&LibraryState, &Caller),
    batch: Vec<Candidate>,
    visible: &mut Vec<((DateTime<Utc>, Uuid), TaskOutcome)>,
) -> Result<(), AgentFileError> {
    if batch.is_empty() {
        return Ok(());
    }
    let (tenant, space) = scope;
    let records: Vec<_> = batch
        .iter()
        .map(|row| (space, row.goal, Some((row.task, row.task_random_id))))
        .collect();
    let readable = Readable::load(tx, tenant, caller, &records).await?;
    for row in batch {
        if readable
            .goal_of(row.goal, Some(row.task), row.agent)
            .is_none()
        {
            continue;
        }
        let agent = row
            .agent
            .and_then(|id| readable.agent_name(id).map(|name| (id, name.to_owned())));
        visible.push((row.position(), row.into_outcome(agent)));
    }
    Ok(())
}

async fn fetch_batch(
    tx: &DatabaseTransaction,
    (tenant, space): (Uuid, Uuid),
    catalogs: &Catalogs,
    after: Option<(DateTime<Utc>, Uuid)>,
    limit: u64,
) -> Result<Vec<Candidate>, AgentFileError> {
    let returned = verdict_rows(
        tx,
        (tenant, space),
        ("changes_requested", verdict::Column::ReturnTag),
        after,
        limit,
    )
    .await?;
    let declined = verdict_rows(
        tx,
        (tenant, space),
        ("declined", verdict::Column::DeclineReason),
        after,
        limit,
    )
    .await?;
    let failed = failed_rows(tx, (tenant, space), after, limit).await?;
    let mut batch = Vec::with_capacity(returned.len() + declined.len() + failed.len());
    batch.extend(
        returned
            .into_iter()
            .map(|row| Candidate::from_verdict(TaskOutcomeKind::Returned, row)),
    );
    batch.extend(
        declined
            .into_iter()
            .map(|row| Candidate::from_verdict(TaskOutcomeKind::Declined, row)),
    );
    batch.extend(
        failed
            .into_iter()
            .map(|row| Candidate::from_failed(row, catalogs)),
    );
    Ok(batch)
}

async fn verdict_rows(
    tx: &DatabaseTransaction,
    (tenant, space): (Uuid, Uuid),
    (kind, code_column): (&str, verdict::Column),
    after: Option<(DateTime<Utc>, Uuid)>,
    limit: u64,
) -> Result<Vec<VerdictRow>, AgentFileError> {
    let at_col = Expr::col((verdict::Entity, verdict::Column::CreatedAt));
    let id_col = Expr::col((verdict::Entity, verdict::Column::Id));
    let mut query = returned_verdicts(tenant, from_ref(&space))
        .select_only()
        .column_as(id_col.clone(), "id")
        .column_as(at_col.clone(), "at")
        .column_as(task::Column::GoalId, "goal")
        .column_as(Expr::col((task::Entity, task::Column::Id)), "task")
        .column_as(task::Column::RandomId, "task_random_id")
        .column_as(task::Column::Number, "number")
        .column_as(task::Column::Title, "title")
        .column_as(result::Column::AgentId, "agent")
        .column_as(Expr::col((result::Entity, result::Column::Id)), "result_id")
        .column_as(result::Column::Version, "result_version")
        .column_as(code_column, "reason_code")
        .column_as(verdict::Column::Reason, "reason")
        .filter(verdict::Column::Verdict.eq(kind));
    if let Some((after_at, after_id)) = after {
        let columns = Expr::tuple([at_col.clone(), id_col.clone()]);
        let values = Expr::tuple([Expr::val(after_at.fixed_offset()), Expr::val(after_id)]);
        query = query.filter(columns.lt(values));
    }
    Ok(query
        .order_by_desc(at_col)
        .order_by_desc(id_col)
        .limit(limit)
        .into_model::<VerdictRow>()
        .all(tx)
        .await?)
}

async fn failed_rows(
    tx: &DatabaseTransaction,
    (tenant, space): (Uuid, Uuid),
    after: Option<(DateTime<Utc>, Uuid)>,
    limit: u64,
) -> Result<Vec<FailedRow>, AgentFileError> {
    let decider = task::Column::StateChangedAgentId;
    let reason = CaseStatement::new()
        .case(decider.is_null(), "failed_by_rule")
        .finally("failed_by_agent");
    let mut query = failed_tasks(tenant, from_ref(&space))
        .select_only()
        .column_as(task::Column::Id, "id")
        .column_as(task::Column::EndedAt, "at")
        .column_as(task::Column::GoalId, "goal")
        .column_as(task::Column::Id, "task")
        .column_as(task::Column::RandomId, "task_random_id")
        .column_as(task::Column::Number, "number")
        .column_as(task::Column::Title, "title")
        .column_as(
            Expr::from(Func::coalesce([
                decider.into_expr(),
                task::Column::AgentId.into_expr(),
            ])),
            "agent",
        )
        .column_as(Into::<Expr>::into(reason), "reason_code")
        .column_as(task::Column::StateReason, "state_reason")
        .column_as(task::Column::StateReasonCode, "state_reason_code")
        .column_as(task::Column::StateReasonValues, "state_reason_values")
        .filter(task::Column::EndedAt.is_not_null());
    if let Some((after_at, after_id)) = after {
        let columns = Expr::tuple([
            Expr::col(task::Column::EndedAt),
            Expr::col(task::Column::Id),
        ]);
        let values = Expr::tuple([Expr::val(after_at.fixed_offset()), Expr::val(after_id)]);
        query = query.filter(columns.lt(values));
    }
    Ok(query
        .order_by_desc(task::Column::EndedAt)
        .order_by_desc(task::Column::Id)
        .limit(limit)
        .into_model::<FailedRow>()
        .all(tx)
        .await?)
}
