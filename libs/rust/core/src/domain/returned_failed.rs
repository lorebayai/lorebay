use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::slice::from_ref;

use jiff::tz::TimeZone;
use jiff::{Timestamp, ToSpan};
use lorebay_storage::{
    ErasureCause, Scope, ScopeKind, covering_tombstones, non_removal_tombstones,
};
use lorebay_types::SortKey;
use sea_orm::sea_query::{Alias, CaseStatement, Expr, ExprTrait, Func, Query};
use sea_orm::{
    ColumnTrait, Condition, DatabaseTransaction, EntityTrait, FromQueryResult, JoinType,
    QueryFilter, QuerySelect, RelationTrait, Select,
};
use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::agent_names::agent_names_for_caller;
use super::done_lately::asked_spaces;
use super::live::{ReadRecord, allowed_records};
use super::pagination::{cursor_binding, decode_keyset, encode_keyset};
use super::stored::{require_stored_id, stored_time};
use crate::entity::{
    space_goal as goal, space_goal_finding as finding, space_request_relay as relay,
    space_task as task, space_task_result as result, space_task_verdict as verdict,
};
use crate::{
    AgentFileError, CallTarget, Caller, LibraryState, NamedSpace, Page, PageOptions,
    SpaceAccessError, SpaceIdentity, TargetKind, encode_task_id,
};

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct ReturnedFailed {
    pub space: SpaceIdentity,
    pub time_zone: String,
    /// Previous and current starts, in Unix milliseconds.
    pub starts: [i64; 2],
    pub end: i64,
    pub page: Page<ReturnedFailedSeries>,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct ReturnedFailedSeries {
    /// The goal ID and title, or none for Unfiled.
    pub goal: Option<(Uuid, String)>,
    pub periods: [ReturnedFailedCounts; 2],
}

#[derive(Clone, Debug, Default, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct ReturnedFailedCounts {
    pub checks_failed: u64,
    pub results_returned: u64,
    pub results_declined: u64,
    pub tasks_failed: u64,
    pub reasons: BTreeMap<String, u64>,
}

/// Counts readable outcomes within one space, by the task's current goal.
pub async fn read_returned_failed(
    state: &LibraryState,
    caller: &Caller,
    named: NamedSpace<'_>,
    (time_zone, page): (Option<&str>, PageOptions),
) -> Result<ReturnedFailed, AgentFileError> {
    caller.person()?;
    page.validate(state.settings().core.pages.largest)?;
    if named.slug_or_id.is_none() && named.id.is_none() {
        return Err(AgentFileError::NotFound);
    }
    state
        .run_read(caller, "get_figure", CallTarget::None, async |handle| {
            let (space, _) = asked_spaces(state, handle, caller, (named, "get_figure")).await?;
            let space = space.ok_or(AgentFileError::NotFound)?;
            let binding = cursor_binding(format!("returned-failed:{}", space.id), 1, caller);
            let after = match decode_keyset(
                &binding,
                page.cursor.as_deref(),
                AgentFileError::InvalidCursor,
            )? {
                Some(position) if position.sort_key == SortKey::Integer(0) => Some(position.id),
                Some(_) => return Err(AgentFileError::InvalidCursor),
                None => None,
            };
            let window = Window::new(state.now_millis()?, time_zone)?;
            let scope = ScopeRead {
                tx: handle.transaction(),
                tenant: require_stored_id(&caller.tenant_id)?,
                space: require_stored_id(&space.id)?,
                window: &window,
            };
            let rows = scope.rows().await?;
            let series = counts(&scope, (state, caller), rows).await?;
            let mut items: Vec<_> = series
                .into_iter()
                .filter(|item| {
                    after.is_none_or(|id| item.goal.as_ref().is_none_or(|(goal, _)| *goal > id))
                })
                .take(page.page_size as usize + 1)
                .collect();
            let more = items.len() > page.page_size as usize;
            items.truncate(page.page_size as usize);
            let next_cursor = items.last().filter(|_| more).and_then(|item| {
                item.goal
                    .as_ref()
                    .map(|(id, _)| encode_keyset(&binding, SortKey::Integer(0), *id))
            });
            Ok(ReturnedFailed {
                space,
                time_zone: window.zone,
                starts: window.starts,
                end: window.end,
                page: Page { items, next_cursor },
            })
        })
        .await
}

// The figure contract compares two consecutive windows of 30 calendar days.
const WINDOW_DAYS: i32 = 30;

struct Window {
    starts: [i64; 2],
    end: i64,
    zone: String,
}

impl Window {
    fn new(now: i64, zone: Option<&str>) -> anyhow::Result<Self> {
        let (name, zone) = zone
            .and_then(|name| TimeZone::get(name).ok().map(|zone| (name, zone)))
            .unwrap_or(("UTC", TimeZone::UTC));
        let today = Timestamp::from_millisecond(now)?
            .to_zoned_datetime(zone.clone())
            .date();
        let start = |days: i32| -> anyhow::Result<i64> {
            Ok(today
                .checked_sub(days.days())?
                .to_zoned_datetime(zone.clone())?
                .timestamp()
                .as_millisecond())
        };
        Ok(Self {
            starts: [start(2 * WINDOW_DAYS - 1)?, start(WINDOW_DAYS - 1)?],
            end: now,
            zone: name.to_owned(),
        })
    }
}

#[derive(Clone, Debug, FromQueryResult, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct Outcome {
    goal: Option<Uuid>,
    task: Option<Uuid>,
    task_random_id: Option<Uuid>,
    agent: Option<Uuid>,
    outcome_kind: String,
    reason_code: Option<String>,
    current: bool,
    total: i64,
}

struct ScopeRead<'a> {
    tx: &'a DatabaseTransaction,
    tenant: Uuid,
    space: Uuid,
    window: &'a Window,
}

impl ScopeRead<'_> {
    async fn rows(&self) -> Result<Vec<Outcome>, AgentFileError> {
        let scopes = [
            Scope {
                kind: ScopeKind::Tenant,
                id: self.tenant,
            },
            Scope {
                kind: ScopeKind::Space,
                id: self.space,
            },
        ];
        if covering_tombstones(self.tx, &scopes)
            .await?
            .iter()
            .any(|row| row.cause != ErasureCause::Removal)
        {
            return Err(SpaceAccessError::NotFound.into());
        }
        let mut rows = self
            .group(self.verdicts(), verdict::Column::CreatedAt)
            .await?;
        rows.extend(self.group(self.failures(), task::Column::EndedAt).await?);
        rows.extend(
            self.group(self.findings(), finding::Column::CreatedAt)
                .await?,
        );
        Ok(rows)
    }

    fn verdicts(&self) -> Select<verdict::Entity> {
        let voided = Query::select()
            .column(relay::Column::Id)
            .from(relay::Entity)
            .and_where(relay::Column::TenantId.eq(self.tenant))
            .and_where(
                Expr::col((relay::Entity, relay::Column::Id))
                    .equals((verdict::Entity, verdict::Column::Id)),
            )
            .and_where(relay::Column::VoidedAt.is_not_null())
            .to_owned();
        verdict::Entity::find()
            .select_only()
            .column_as(task::Column::GoalId, "goal")
            .column_as(task::Column::Id, "task")
            .column_as(task::Column::RandomId, "task_random_id")
            .column_as(result::Column::AgentId, "agent")
            .column_as(verdict::Column::Verdict, "outcome_kind")
            .column_as(
                Expr::from(Func::coalesce([
                    verdict::Column::ReturnTag.into_expr(),
                    verdict::Column::DeclineReason.into_expr(),
                ])),
                "reason_code",
            )
            .join(
                JoinType::InnerJoin,
                verdict::Relation::SpaceTaskResult.def(),
            )
            .join(JoinType::InnerJoin, result::Relation::SpaceTask.def())
            .filter(verdict::Column::TenantId.eq(self.tenant))
            .filter(verdict::Column::SpaceId.eq(self.space))
            .filter(verdict::Column::Verdict.is_in(["changes_requested", "declined"]))
            .filter(self.tasks())
            .filter(live_record(result::Column::Id))
            .filter(Expr::not_exists(voided))
    }

    fn failures(&self) -> Select<task::Entity> {
        let decider = task::Column::StateChangedAgentId;
        let reason = CaseStatement::new()
            .case(decider.is_null(), "failed_by_rule")
            .finally("failed_by_agent");
        task::Entity::find()
            .select_only()
            .column_as(task::Column::GoalId, "goal")
            .column_as(task::Column::Id, "task")
            .column_as(task::Column::RandomId, "task_random_id")
            .column_as(
                Expr::from(Func::coalesce([
                    decider.into_expr(),
                    task::Column::AgentId.into_expr(),
                ])),
                "agent",
            )
            .column_as(task::Column::State, "outcome_kind")
            .column_as(Into::<Expr>::into(reason), "reason_code")
            .filter(self.tasks())
            .filter(task::Column::State.eq("failed"))
    }

    fn findings(&self) -> Select<finding::Entity> {
        finding::Entity::find()
            .select_only()
            .column_as(finding::Column::GoalId, "goal")
            .column_as(Expr::val(Option::<Uuid>::None), "task")
            .column_as(Expr::val(Option::<Uuid>::None), "task_random_id")
            .column_as(finding::Column::AgentId, "agent")
            .column_as(Expr::val("check_failed"), "outcome_kind")
            .column_as(Expr::val(Option::<String>::None), "reason_code")
            .join(JoinType::InnerJoin, finding::Relation::SpaceGoal.def())
            .filter(finding::Column::TenantId.eq(self.tenant))
            .filter(goal::Column::SpaceId.eq(self.space))
            .filter(finding::Column::Verdict.eq("failed"))
            .filter(finding::Column::SetsState.eq(true))
            .filter(live_record(goal::Column::Id))
    }

    fn tasks(&self) -> Condition {
        Condition::all()
            .add(task::Column::TenantId.eq(self.tenant))
            .add(task::Column::SpaceId.eq(self.space))
            .add(live_record(task::Column::Id))
    }

    async fn group<E: EntityTrait>(
        &self,
        mut query: Select<E>,
        at: impl ColumnTrait,
    ) -> Result<Vec<Outcome>, AgentFileError> {
        query = query
            .column_as(at.gte(stored_time(self.window.starts[1])?), "current")
            .column_as(Expr::from(Func::count(Expr::val(1))), "total")
            .filter(at.gte(stored_time(self.window.starts[0])?))
            .filter(at.lte(stored_time(self.window.end)?));
        for key in [
            "goal",
            "task",
            "task_random_id",
            "agent",
            "outcome_kind",
            "reason_code",
            "current",
        ] {
            query = query.group_by(Expr::col(Alias::new(key)));
        }
        Ok(query.into_model::<Outcome>().all(self.tx).await?)
    }

    fn record(&self, id: Uuid, target_id: String) -> ReadRecord {
        ReadRecord {
            tenant_id: self.tenant,
            space_id: self.space,
            id,
            target_id,
        }
    }
}

fn live_record(column: impl ColumnTrait) -> Expr {
    Expr::not_exists(non_removal_tombstones(
        ScopeKind::Record,
        column.into_expr(),
    ))
}

async fn counts(
    scope: &ScopeRead<'_>,
    (state, caller): (&LibraryState, &Caller),
    rows: Vec<Outcome>,
) -> Result<Vec<ReturnedFailedSeries>, AgentFileError> {
    if rows.is_empty() {
        return Ok(Vec::new());
    }
    let (goal_ids, task_ids) = policy_records(scope, &rows);
    let goals = allowed_records(
        state.caller_policy(),
        scope.tx,
        caller,
        ("get_goal", TargetKind::Goal),
        &goal_ids,
    )
    .await?;
    let tasks = allowed_records(
        state.caller_policy(),
        scope.tx,
        caller,
        ("get_task", TargetKind::Task),
        &task_ids,
    )
    .await?;
    let agents = agent_names_for_caller(scope.tx, from_ref(&scope.space), caller).await?;
    let titles = goal_titles(scope, &goals, state.settings().core.pages.list).await?;
    let mut series = BTreeMap::<(bool, Option<Uuid>), ReturnedFailedSeries>::new();
    for row in rows {
        if row.task.is_some_and(|id| !tasks.contains(&id))
            || row.agent.is_some_and(|id| !agents.contains_key(&id))
        {
            continue;
        }
        let goal = match row.goal {
            None => None,
            Some(id) if matches!(titles.get(&id), Some(GoalTitle::Visible(_))) => Some(id),
            Some(id)
                if matches!(titles.get(&id), Some(GoalTitle::Removed)) && row.task.is_some() =>
            {
                None
            }
            Some(_) => continue,
        };
        let series = series
            .entry((goal.is_none(), goal))
            .or_insert_with(|| ReturnedFailedSeries {
                goal: goal.and_then(|id| match titles.get(&id) {
                    Some(GoalTitle::Visible(title)) => Some((id, title.clone())),
                    _ => None,
                }),
                periods: Default::default(),
            });
        series.periods[usize::from(row.current)].add(row)?;
    }
    Ok(series.into_values().collect())
}

fn policy_records(scope: &ScopeRead<'_>, rows: &[Outcome]) -> (Vec<ReadRecord>, Vec<ReadRecord>) {
    let goals = rows
        .iter()
        .filter_map(|row| row.goal)
        .collect::<BTreeSet<_>>()
        .into_iter()
        .map(|id| scope.record(id, id.to_string()))
        .collect();
    let tasks = rows
        .iter()
        .filter_map(|row| row.task.zip(row.task_random_id))
        .collect::<BTreeMap<_, _>>()
        .into_iter()
        .map(|(id, random_id)| scope.record(id, encode_task_id(random_id)))
        .collect();
    (goals, tasks)
}

enum GoalTitle {
    Removed,
    Visible(String),
}

async fn goal_titles(
    scope: &ScopeRead<'_>,
    allowed: &HashSet<Uuid>,
    batch_size: u16,
) -> Result<HashMap<Uuid, GoalTitle>, AgentFileError> {
    let scopes = allowed
        .iter()
        .map(|&id| Scope {
            kind: ScopeKind::Record,
            id,
        })
        .collect::<Vec<_>>();
    let mut tombstones = HashMap::new();
    for entry in covering_tombstones(scope.tx, &scopes).await? {
        let cause = tombstones.entry(entry.scope.id).or_insert(entry.cause);
        if entry.cause == ErasureCause::Erasure {
            *cause = entry.cause;
        }
    }
    let ids = allowed
        .iter()
        .filter(|id| !tombstones.contains_key(*id))
        .copied()
        .collect::<Vec<_>>();
    let mut titles = tombstones
        .into_iter()
        .filter_map(|(id, cause)| {
            (cause != ErasureCause::Erasure).then_some((id, GoalTitle::Removed))
        })
        .collect::<HashMap<_, _>>();
    for ids in ids.chunks(usize::from(batch_size)) {
        let visible = goal::Entity::find()
            .select_only()
            .columns([goal::Column::Id, goal::Column::Title])
            .filter(goal::Column::TenantId.eq(scope.tenant))
            .filter(goal::Column::SpaceId.eq(scope.space))
            .filter(goal::Column::Id.is_in(ids.iter().copied()))
            .into_tuple::<(Uuid, String)>()
            .all(scope.tx)
            .await?;
        titles.extend(
            visible
                .into_iter()
                .map(|(id, title)| (id, GoalTitle::Visible(title))),
        );
    }
    Ok(titles)
}

impl ReturnedFailedCounts {
    fn add(&mut self, row: Outcome) -> anyhow::Result<()> {
        let total = u64::try_from(row.total)?;
        let reason = match row.outcome_kind.as_str() {
            "changes_requested" => {
                self.results_returned += total;
                row.reason_code
            }
            "declined" => {
                self.results_declined += total;
                row.reason_code
            }
            "check_failed" => {
                self.checks_failed += total;
                None
            }
            "failed" => {
                self.tasks_failed += total;
                row.reason_code
            }
            _ => anyhow::bail!("unexpected returned and failed outcome"),
        };
        if let Some(reason) = reason {
            *self.reasons.entry(reason).or_default() += total;
        }
        Ok(())
    }
}
