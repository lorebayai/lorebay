use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::slice::from_ref;

use jiff::tz::TimeZone;
use jiff::{Timestamp, ToSpan};
use lorebay_storage::{
    ErasureCause, Scope, ScopeKind, covering_tombstones, non_removal_tombstones,
};
use lorebay_types::{CursorBinding, SortKey, sha256_hex};
use sea_orm::sea_query::{Alias, CaseStatement, Expr, ExprTrait, Func, Query};
use sea_orm::{
    ColumnTrait, Condition, DatabaseTransaction, EntityTrait, FromQueryResult, JoinType,
    QueryFilter, QuerySelect, RelationTrait, Select,
};
use serde::Serialize;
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
use crate::repository::RESULT_BATCH;
use crate::{
    AgentFileError, CallContext, CallOperation, CallTarget, Caller, LibraryState, NamedSpace, Page,
    PageOptions, SpaceAccessError, SpaceIdentity, SponsoredAgent, TargetKind, encode_task_id,
};

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct ReturnedFailed {
    pub space: SpaceIdentity,
    pub time_zone: String,
    /// Previous and current starts, in Unix milliseconds.
    pub starts: [i64; 2],
    pub end: i64,
    /// The visible counts and calendar periods, shared by every page of the same comparison.
    pub version: String,
    pub page: Page<ReturnedFailedSeries>,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct ReturnedFailedSeries {
    /// The goal ID and title, or none for Unfiled.
    pub goal: Option<(Uuid, String)>,
    pub periods: [ReturnedFailedCounts; 2],
}

#[derive(Clone, Debug, Default, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct ReturnedFailedCounts {
    pub checks_failed: u64,
    pub results_returned: u64,
    pub results_declined: u64,
    pub tasks_failed: u64,
    pub reasons: BTreeMap<String, u64>,
}

/// Counts readable outcomes across the reader's open spaces, one row per sponsored agent.
#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct OwnReturnedFailed {
    pub time_zone: String,
    /// Previous and current starts, in Unix milliseconds.
    pub starts: [i64; 2],
    pub end: i64,
    /// The visible counts, agent names and calendar periods, shared by every page of the comparison.
    pub version: String,
    pub page: Page<OwnReturnedFailedSeries>,
}

#[derive(Clone, Debug, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct OwnReturnedFailedSeries {
    pub agent: Uuid,
    pub name: String,
    /// Absent when the agent was created after the current window began.
    pub previous: Option<AgentOutcomeCounts>,
    pub current: AgentOutcomeCounts,
}

#[derive(Clone, Debug, Default, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct AgentOutcomeCounts {
    pub results_returned: u64,
    pub results_declined: u64,
    pub tasks_failed: u64,
    pub tasks_canceled: u64,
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
            let after = decode_after(&binding, page.cursor.as_deref())?;
            let window = Window::new(state.now_millis()?, time_zone)?;
            let space_id = require_stored_id(&space.id)?;
            let scope = ScopeRead {
                tx: handle.transaction(),
                tenant: require_stored_id(&caller.tenant_id)?,
                spaces: from_ref(&space_id),
                window: &window,
            };
            let rows = scope.rows(space_id).await?;
            let series = counts(&scope, (state, caller), rows).await?;
            // The wall-clock end moves even when both periods and every visible count are unchanged.
            let version = sha256_hex(
                &serde_json::to_string(&(space_id, &window.zone, window.starts, &series))
                    .map_err(anyhow::Error::from)?,
            );
            let page = series_page(
                &scope,
                space_id,
                &binding,
                series,
                (after, page.page_size as usize),
            )
            .await?;
            Ok(ReturnedFailed {
                space,
                time_zone: window.zone,
                starts: window.starts,
                end: window.end,
                version,
                page,
            })
        })
        .await
}

/// Counts readable outcomes for each agent the reader sponsors, A-Z by name key then ID.
pub async fn read_own_returned_failed(
    state: &LibraryState,
    caller: &Caller,
    (time_zone, page): (Option<&str>, PageOptions),
) -> Result<OwnReturnedFailed, AgentFileError> {
    caller.person()?;
    page.validate(state.settings().core.pages.largest)?;
    state
        .run_read(caller, "get_figure", CallTarget::None, async |handle| {
            let tx = handle.transaction();
            check_agent_read(state, tx, caller).await?;
            let (_, open) =
                asked_spaces(state, handle, caller, (NamedSpace::default(), "get_figure")).await?;
            let tenant = require_stored_id(&caller.tenant_id)?;
            let person = require_stored_id(caller.person_id())?;
            let account = caller
                .account_id
                .as_deref()
                .map(require_stored_id)
                .transpose()?;
            let agents = state
                .sponsored_agents(tx, tenant, (account, person))
                .await?;
            let binding = cursor_binding(format!("returned-failed:reader:{tenant}"), 1, caller);
            let after = decode_after(&binding, page.cursor.as_deref())?;
            let start = agent_start(&agents, after)?;
            let window = Window::new(state.now_millis()?, time_zone)?;
            let spaces: Vec<Uuid> = open.into_keys().collect();
            let scope = ScopeRead {
                tx,
                tenant,
                spaces: &spaces,
                window: &window,
            };
            let series = own_series(&scope, (state, caller), &agents).await?;
            let version = sha256_hex(
                &serde_json::to_string(&(tenant, person, &window.zone, window.starts, &series))
                    .map_err(anyhow::Error::from)?,
            );
            let page = agent_page(&binding, series, (start, page.page_size as usize));
            Ok(OwnReturnedFailed {
                time_zone: window.zone,
                starts: window.starts,
                end: window.end,
                version,
                page,
            })
        })
        .await
}

async fn check_agent_read(
    state: &LibraryState,
    tx: &DatabaseTransaction,
    caller: &Caller,
) -> Result<(), AgentFileError> {
    let call = CallContext::builder()
        .caller(caller)
        .operation(CallOperation::Read("get_agent"))
        .target(CallTarget::None)
        .build();
    state.allow_caller_policy(tx, &call).await??;
    Ok(())
}

fn decode_after(
    binding: &CursorBinding,
    cursor: Option<&str>,
) -> Result<Option<Uuid>, AgentFileError> {
    match decode_keyset(binding, cursor, AgentFileError::InvalidCursor)? {
        Some(position) if position.sort_key == SortKey::Integer(0) => Ok(Some(position.id)),
        Some(_) => Err(AgentFileError::InvalidCursor),
        None => Ok(None),
    }
}

fn agent_start(agents: &[SponsoredAgent], after: Option<Uuid>) -> Result<usize, AgentFileError> {
    let Some(id) = after else {
        return Ok(0);
    };
    agents
        .iter()
        .position(|agent| agent.id == id)
        .map(|index| index + 1)
        .ok_or(AgentFileError::InvalidCursor)
}

fn agent_page(
    binding: &CursorBinding,
    series: Vec<OwnReturnedFailedSeries>,
    (start, limit): (usize, usize),
) -> Page<OwnReturnedFailedSeries> {
    let mut items: Vec<_> = series.into_iter().skip(start).take(limit + 1).collect();
    let more = items.len() > limit;
    items.truncate(limit);
    let next_cursor = items
        .last()
        .filter(|_| more)
        .map(|item| encode_keyset(binding, SortKey::Integer(0), item.agent));
    Page { items, next_cursor }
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
    space: Uuid,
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
    spaces: &'a [Uuid],
    window: &'a Window,
}

impl ScopeRead<'_> {
    async fn rows(&self, space: Uuid) -> Result<Vec<Outcome>, AgentFileError> {
        check_space_live(self.tx, self.tenant, space).await?;
        let spaces = from_ref(&space);
        let mut rows = self
            .group(self.verdicts(spaces, None), verdict::Column::CreatedAt)
            .await?;
        rows.extend(
            self.group(self.failures(spaces, None), task::Column::EndedAt)
                .await?,
        );
        rows.extend(
            self.group(self.findings(space), finding::Column::CreatedAt)
                .await?,
        );
        Ok(rows)
    }

    async fn reader_rows(&self, agents: &[Uuid]) -> Result<Vec<Outcome>, AgentFileError> {
        let mut rows = Vec::new();
        for spaces in self.spaces.chunks(RESULT_BATCH) {
            for batch in agents.chunks(RESULT_BATCH) {
                rows.extend(
                    self.group(
                        self.verdicts(spaces, Some(batch)),
                        verdict::Column::CreatedAt,
                    )
                    .await?,
                );
                rows.extend(
                    self.group(self.failures(spaces, Some(batch)), task::Column::EndedAt)
                        .await?,
                );
                rows.extend(
                    self.group(self.cancels(spaces, batch), task::Column::EndedAt)
                        .await?,
                );
            }
        }
        Ok(rows)
    }

    fn verdicts(&self, spaces: &[Uuid], agents: Option<&[Uuid]>) -> Select<verdict::Entity> {
        let mut query = returned_verdicts(self.tenant, spaces)
            .select_only()
            .column_as(task::Column::SpaceId, "space")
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
            .filter(verdict::Column::Verdict.is_in(["changes_requested", "declined"]));
        if let Some(agents) = agents {
            query = query.filter(result::Column::AgentId.is_in(agents.iter().copied()));
        }
        query
    }

    fn failures(&self, spaces: &[Uuid], agents: Option<&[Uuid]>) -> Select<task::Entity> {
        let decider = task::Column::StateChangedAgentId;
        let reason = CaseStatement::new()
            .case(decider.is_null(), "failed_by_rule")
            .finally("failed_by_agent");
        let actor = Expr::from(Func::coalesce([
            decider.into_expr(),
            task::Column::AgentId.into_expr(),
        ]));
        let mut query = failed_tasks(self.tenant, spaces)
            .select_only()
            .column_as(task::Column::SpaceId, "space")
            .column_as(task::Column::GoalId, "goal")
            .column_as(task::Column::Id, "task")
            .column_as(task::Column::RandomId, "task_random_id")
            .column_as(actor.clone(), "agent")
            .column_as(task::Column::State, "outcome_kind")
            .column_as(Into::<Expr>::into(reason), "reason_code");
        if let Some(agents) = agents {
            query = query.filter(actor.is_in(agents.iter().copied()));
        }
        query
    }

    fn cancels(&self, spaces: &[Uuid], agents: &[Uuid]) -> Select<task::Entity> {
        task::Entity::find()
            .filter(live_tasks(self.tenant, spaces))
            .filter(task::Column::State.eq("canceled"))
            .filter(task::Column::AgentId.is_in(agents.iter().copied()))
            .select_only()
            .column_as(task::Column::SpaceId, "space")
            .column_as(task::Column::GoalId, "goal")
            .column_as(task::Column::Id, "task")
            .column_as(task::Column::RandomId, "task_random_id")
            .column_as(task::Column::AgentId, "agent")
            .column_as(task::Column::State, "outcome_kind")
            .column_as(Expr::val(Option::<String>::None), "reason_code")
    }

    fn findings(&self, space: Uuid) -> Select<finding::Entity> {
        finding::Entity::find()
            .select_only()
            .column_as(goal::Column::SpaceId, "space")
            .column_as(finding::Column::GoalId, "goal")
            .column_as(Expr::val(Option::<Uuid>::None), "task")
            .column_as(Expr::val(Option::<Uuid>::None), "task_random_id")
            .column_as(finding::Column::AgentId, "agent")
            .column_as(Expr::val("check_failed"), "outcome_kind")
            .column_as(Expr::val(Option::<String>::None), "reason_code")
            .join(JoinType::InnerJoin, finding::Relation::SpaceGoal.def())
            .filter(finding::Column::TenantId.eq(self.tenant))
            .filter(goal::Column::SpaceId.eq(space))
            .filter(finding::Column::Verdict.eq("failed"))
            .filter(finding::Column::SetsState.eq(true))
            .filter(live_record(goal::Column::Id))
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
            "space",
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
}

pub(super) async fn check_space_live(
    tx: &DatabaseTransaction,
    tenant: Uuid,
    space: Uuid,
) -> Result<(), AgentFileError> {
    let scopes = [
        Scope {
            kind: ScopeKind::Tenant,
            id: tenant,
        },
        Scope {
            kind: ScopeKind::Space,
            id: space,
        },
    ];
    if covering_tombstones(tx, &scopes)
        .await?
        .iter()
        .any(|row| row.cause != ErasureCause::Removal)
    {
        return Err(SpaceAccessError::NotFound.into());
    }
    Ok(())
}

/// Returned and declined verdict query without a verdict filter so callers pick `IN` or `=`.
pub(super) fn returned_verdicts(tenant: Uuid, spaces: &[Uuid]) -> Select<verdict::Entity> {
    let voided = Query::select()
        .column(relay::Column::Id)
        .from(relay::Entity)
        .and_where(relay::Column::TenantId.eq(tenant))
        .and_where(
            Expr::col((relay::Entity, relay::Column::Id))
                .equals((verdict::Entity, verdict::Column::Id)),
        )
        .and_where(relay::Column::VoidedAt.is_not_null())
        .to_owned();
    verdict::Entity::find()
        .join(
            JoinType::InnerJoin,
            verdict::Relation::SpaceTaskResult.def(),
        )
        .join(JoinType::InnerJoin, result::Relation::SpaceTask.def())
        .filter(verdict::Column::TenantId.eq(tenant))
        .filter(verdict::Column::SpaceId.is_in(spaces.iter().copied()))
        .filter(live_tasks(tenant, spaces))
        .filter(live_record(result::Column::Id))
        .filter(Expr::not_exists(voided))
}

pub(super) fn failed_tasks(tenant: Uuid, spaces: &[Uuid]) -> Select<task::Entity> {
    task::Entity::find()
        .filter(live_tasks(tenant, spaces))
        .filter(task::Column::State.eq("failed"))
}

fn live_tasks(tenant: Uuid, spaces: &[Uuid]) -> Condition {
    Condition::all()
        .add(task::Column::TenantId.eq(tenant))
        .add(task::Column::SpaceId.is_in(spaces.iter().copied()))
        .add(live_record(task::Column::Id))
}

fn live_record(column: impl ColumnTrait) -> Expr {
    Expr::not_exists(non_removal_tombstones(
        ScopeKind::Record,
        column.into_expr(),
    ))
}

pub(super) type PolicyRecord = (Uuid, Option<Uuid>, Option<(Uuid, Uuid)>);

pub(super) struct Readable {
    goals: HashSet<Uuid>,
    tasks: HashSet<Uuid>,
    agents: Option<HashMap<Uuid, String>>,
    tombstones: HashMap<Uuid, ErasureCause>,
}

impl Readable {
    pub(super) async fn load(
        tx: &DatabaseTransaction,
        tenant: Uuid,
        (state, caller): (&LibraryState, &Caller),
        records: &[PolicyRecord],
    ) -> Result<Self, AgentFileError> {
        let mut readable = Self::load_records(tx, tenant, (state, caller), records).await?;
        let spaces: Vec<Uuid> = records
            .iter()
            .map(|(space, _, _)| *space)
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect();
        readable.agents = Some(agent_names_for_caller(tx, &spaces, caller).await?);
        Ok(readable)
    }

    async fn load_records(
        tx: &DatabaseTransaction,
        tenant: Uuid,
        (state, caller): (&LibraryState, &Caller),
        records: &[PolicyRecord],
    ) -> Result<Self, AgentFileError> {
        let (goal_ids, task_ids) = policy_records(tenant, records);
        let policy = state.caller_policy();
        let goals = allowed_records(
            policy,
            tx,
            caller,
            ("get_goal", TargetKind::Goal),
            &goal_ids,
        )
        .await?;
        let tasks = allowed_records(
            policy,
            tx,
            caller,
            ("get_task", TargetKind::Task),
            &task_ids,
        )
        .await?;
        let tombstones = goal_tombstones(tx, &goals).await?;
        Ok(Self {
            goals,
            tasks,
            agents: None,
            tombstones,
        })
    }

    /// Returns `None` when the row is hidden, or `Some(goal)` with deleted/removed goals unfiled for tasks.
    pub(super) fn goal_of(
        &self,
        goal: Option<Uuid>,
        task: Option<Uuid>,
        agent: Option<Uuid>,
    ) -> Option<Option<Uuid>> {
        if task.is_some_and(|id| !self.tasks.contains(&id)) {
            return None;
        }
        if let Some(agents) = &self.agents
            && agent.is_some_and(|id| !agents.contains_key(&id))
        {
            return None;
        }
        match goal {
            None => Some(None),
            Some(id) if self.goals.contains(&id) => match self.tombstones.get(&id) {
                None => Some(Some(id)),
                Some(ErasureCause::Deletion | ErasureCause::Removal) if task.is_some() => {
                    Some(None)
                }
                _ => None,
            },
            _ => None,
        }
    }

    pub(super) fn agent_name(&self, id: Uuid) -> Option<&str> {
        self.agents
            .as_ref()
            .and_then(|agents| agents.get(&id))
            .map(String::as_str)
    }
}

type SeriesCounts = (Option<Uuid>, [ReturnedFailedCounts; 2]);

async fn counts(
    scope: &ScopeRead<'_>,
    (state, caller): (&LibraryState, &Caller),
    rows: Vec<Outcome>,
) -> Result<Vec<SeriesCounts>, AgentFileError> {
    if rows.is_empty() {
        return Ok(Vec::new());
    }
    let records: Vec<_> = rows
        .iter()
        .map(|row| (row.space, row.goal, row.task.zip(row.task_random_id)))
        .collect();
    let readable = Readable::load(scope.tx, scope.tenant, (state, caller), &records).await?;
    let mut series = BTreeMap::<_, [ReturnedFailedCounts; 2]>::new();
    for row in rows {
        let Some(goal) = readable.goal_of(row.goal, row.task, row.agent) else {
            continue;
        };
        series.entry((goal.is_none(), goal)).or_default()[usize::from(row.current)].add(row)?;
    }
    Ok(series
        .into_iter()
        .map(|((_, goal), counts)| (goal, counts))
        .collect())
}

async fn own_series(
    scope: &ScopeRead<'_>,
    (state, caller): (&LibraryState, &Caller),
    agents: &[SponsoredAgent],
) -> Result<Vec<OwnReturnedFailedSeries>, AgentFileError> {
    let mut series: Vec<OwnReturnedFailedSeries> = agents
        .iter()
        .map(|agent| OwnReturnedFailedSeries {
            agent: agent.id,
            name: agent.name.clone(),
            previous: (agent.created_at.timestamp_millis() < scope.window.starts[1])
                .then(AgentOutcomeCounts::default),
            current: AgentOutcomeCounts::default(),
        })
        .collect();
    if agents.is_empty() || scope.spaces.is_empty() {
        return Ok(series);
    }
    let agent_ids: Vec<Uuid> = agents.iter().map(|agent| agent.id).collect();
    let rows = scope.reader_rows(&agent_ids).await?;
    if rows.is_empty() {
        return Ok(series);
    }
    let records: Vec<_> = rows
        .iter()
        .map(|row| (row.space, row.goal, row.task.zip(row.task_random_id)))
        .collect();
    let readable =
        Readable::load_records(scope.tx, scope.tenant, (state, caller), &records).await?;
    let positions: HashMap<Uuid, usize> = series
        .iter()
        .enumerate()
        .map(|(index, item)| (item.agent, index))
        .collect();
    for row in rows {
        let Some(agent) = row.agent else {
            continue;
        };
        let Some(&index) = positions.get(&agent) else {
            continue;
        };
        if readable.goal_of(row.goal, row.task, None).is_none() {
            continue;
        }
        let item = &mut series[index];
        if row.current {
            item.current.add(&row)?;
        } else if let Some(previous) = &mut item.previous {
            previous.add(&row)?;
        }
    }
    Ok(series)
}

fn policy_records(tenant: Uuid, rows: &[PolicyRecord]) -> (Vec<ReadRecord>, Vec<ReadRecord>) {
    let record = |space_id, id, target_id| ReadRecord {
        tenant_id: tenant,
        space_id,
        id,
        target_id,
    };
    let goals = rows
        .iter()
        .filter_map(|(space, goal, _)| goal.map(|id| (*space, id)))
        .collect::<BTreeSet<_>>()
        .into_iter()
        .map(|(space, id)| record(space, id, id.to_string()))
        .collect();
    let tasks = rows
        .iter()
        .filter_map(|(space, _, task)| task.map(|(id, random_id)| ((*space, id), random_id)))
        .collect::<BTreeMap<_, _>>()
        .into_iter()
        .map(|((space, id), random_id)| record(space, id, encode_task_id(random_id)))
        .collect();
    (goals, tasks)
}

async fn goal_tombstones(
    tx: &DatabaseTransaction,
    allowed: &HashSet<Uuid>,
) -> Result<HashMap<Uuid, ErasureCause>, AgentFileError> {
    let scopes = allowed
        .iter()
        .map(|&id| Scope {
            kind: ScopeKind::Record,
            id,
        })
        .collect::<Vec<_>>();
    let mut tombstones = HashMap::new();
    for entry in covering_tombstones(tx, &scopes).await? {
        let cause = tombstones.entry(entry.scope.id).or_insert(entry.cause);
        if entry.cause == ErasureCause::Erasure {
            *cause = entry.cause;
        }
    }
    Ok(tombstones)
}

async fn series_page(
    scope: &ScopeRead<'_>,
    space: Uuid,
    binding: &CursorBinding,
    series: Vec<SeriesCounts>,
    (after, limit): (Option<Uuid>, usize),
) -> Result<Page<ReturnedFailedSeries>, AgentFileError> {
    let mut selected = series
        .into_iter()
        .filter(|(goal, _)| after.is_none_or(|id| goal.is_none_or(|goal| goal > id)))
        .take(limit + 1)
        .collect::<Vec<_>>();
    let more = selected.len() > limit;
    selected.truncate(limit);
    let next_cursor = selected
        .last()
        .filter(|_| more)
        .and_then(|(goal, _)| goal.map(|id| encode_keyset(binding, SortKey::Integer(0), id)));
    let ids = selected
        .iter()
        .filter_map(|(goal, _)| *goal)
        .collect::<Vec<_>>();
    let mut titles = goal_titles(scope, space, &ids).await?;
    let items = selected
        .into_iter()
        .map(|(id, periods)| {
            let goal = id
                .map(|id| {
                    titles
                        .remove(&id)
                        .map(|title| (id, title))
                        .ok_or(AgentFileError::NotFound)
                })
                .transpose()?;
            Ok(ReturnedFailedSeries { goal, periods })
        })
        .collect::<Result<_, AgentFileError>>()?;
    Ok(Page { items, next_cursor })
}

async fn goal_titles(
    scope: &ScopeRead<'_>,
    space: Uuid,
    ids: &[Uuid],
) -> Result<HashMap<Uuid, String>, AgentFileError> {
    let mut titles = HashMap::new();
    for ids in ids.chunks(RESULT_BATCH) {
        titles.extend(
            goal::Entity::find()
                .select_only()
                .columns([goal::Column::Id, goal::Column::Title])
                .filter(goal::Column::TenantId.eq(scope.tenant))
                .filter(goal::Column::SpaceId.eq(space))
                .filter(goal::Column::Id.is_in(ids.iter().copied()))
                .into_tuple::<(Uuid, String)>()
                .all(scope.tx)
                .await?,
        );
    }
    Ok(titles)
}

impl AgentOutcomeCounts {
    fn add(&mut self, row: &Outcome) -> anyhow::Result<()> {
        let total = u64::try_from(row.total)?;
        match row.outcome_kind.as_str() {
            "changes_requested" => self.results_returned += total,
            "declined" => self.results_declined += total,
            "failed" => self.tasks_failed += total,
            "canceled" => self.tasks_canceled += total,
            _ => anyhow::bail!("unexpected returned and failed outcome"),
        }
        Ok(())
    }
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
