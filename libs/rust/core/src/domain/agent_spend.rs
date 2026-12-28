use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::time::Duration;

use jiff::tz::TimeZone;
use jiff::{Timestamp, ToSpan};
use lorebay_http::ApiTime;
use lorebay_messages::{Value, message};
use lorebay_storage::{ErasureCause, Scope, ScopeKind, covering_tombstones};
use lorebay_types::{CursorBinding, SortKey};
use sea_orm::{ColumnTrait, DatabaseTransaction, EntityTrait, QueryFilter};
use serde::Serialize;
use typed_builder::TypedBuilder;
use utoipa::ToSchema;
use uuid::Uuid;

use super::agent_names::agent_names_for_caller;
use super::done_lately::asked_spaces;
use super::goals::{AMOUNT_PRECISION, spend_amount};
use super::live::readable_live_goals;
use super::pagination::{cursor_binding, decode_keyset, encode_keyset};
use super::people::people_names;
use super::stored::require_stored_id;
use crate::entity::space_goal as goal;
use crate::entity::space_goal_spend_report::Model as Report;
use crate::repository::{GoalSpendReportRepository, RESULT_BATCH};
use crate::{
    AgentFileError, CallTarget, Caller, LibraryState, NamedSpace, Page, PageOptions, PersonRef,
    SpaceAccessError, SpaceIdentity, messages,
};

// The figure contract gives one point for each of 14 local calendar days.
const WINDOW_DAYS: i32 = 14;

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct AgentSpend {
    pub space: SpaceIdentity,
    pub start: ApiTime,
    pub end: ApiTime,
    pub time_zone: String,
    pub page: Page<AgentSpendItem>,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct AgentSpendItem {
    pub refs: [AgentSpendRef; 1],
    pub unit: String,
    pub sponsor: PersonRef,
    pub points: Vec<AgentSpendPoint>,
    pub intervals: Vec<AgentSpendInterval>,
    pub latest: AgentSpendLatest,
    pub total: AgentSpendTotal,
    pub reporting: bool,
    pub lines: [String; 1],
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct AgentSpendPoint {
    pub start: ApiTime,
    pub amount: f64,
    pub incomplete: bool,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct AgentSpendInterval {
    pub amount: f64,
    pub from: ApiTime,
    pub to: ApiTime,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct AgentSpendLatest {
    pub amount: f64,
    pub basis: String,
    pub as_of: ApiTime,
    pub goal: AgentSpendRef,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct AgentSpendRef {
    #[schema(value_type = String, format = "uuid")]
    pub id: Uuid,
    pub name: String,
}

#[derive(Clone, Debug, Default, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct AgentSpendTotal {
    pub amount: f64,
    pub bases: BTreeSet<String>,
}

/// Reads reported amounts per agent and unit, across the goals the person may read.
pub async fn read_agent_spend(
    state: &LibraryState,
    caller: &Caller,
    named: NamedSpace<'_>,
    (zone, page): (Option<&str>, PageOptions),
) -> Result<AgentSpend, AgentFileError> {
    caller.person()?;
    page.validate(state.settings().core.pages.largest)?;
    if named.slug_or_id.is_none() && named.id.is_none() {
        return Err(AgentFileError::NotFound);
    }
    state
        .run_read(caller, "get_figure", CallTarget::None, async |handle| {
            let (space, _) = asked_spaces(state, handle, caller, (named, "get_figure")).await?;
            let space = space.ok_or(AgentFileError::NotFound)?;
            let binding = cursor_binding(format!("agent-spend:{}", space.id), 1, caller);
            let after = decode_keyset(
                &binding,
                page.cursor.as_deref(),
                AgentFileError::InvalidCursor,
            )?
            .map(|position| match position.sort_key {
                SortKey::Text(unit) => Ok((position.id, unit)),
                _ => Err(AgentFileError::InvalidCursor),
            })
            .transpose()?;
            let tx = handle.transaction();
            let scope = (
                require_stored_id(&caller.tenant_id)?,
                require_stored_id(&space.id)?,
            );
            let end = at(state.now_millis()?)?;
            let (time_zone, days) = window(end, zone)?;
            let start = days[0].start;
            let goals = readable_goals(state, caller, tx, scope).await?;
            let names = agent_names_for_caller(tx, &[scope.1], caller).await?;
            let mut reports = Vec::new();
            let mut ids: Vec<_> = goals.keys().copied().collect();
            ids.sort_unstable();
            let repo = GoalSpendReportRepository::builder().connection(tx).build();
            for ids in ids.chunks(RESULT_BATCH) {
                reports.extend(repo.series(scope, ids, (start.0, end.0)).await?);
            }
            reports.retain(|row| names.contains_key(&row.agent_id));
            let series = aggregate(&goals, &days, &reports);
            let page = series_page(
                (tx, state, caller),
                &binding,
                (after, page.page_size as usize),
                series,
                (&names, &goals, start, end),
            )
            .await?;
            Ok(AgentSpend {
                space,
                start,
                end,
                time_zone,
                page,
            })
        })
        .await
}

async fn readable_goals(
    state: &LibraryState,
    caller: &Caller,
    tx: &DatabaseTransaction,
    (tenant, space): (Uuid, Uuid),
) -> Result<HashMap<Uuid, goal::Model>, AgentFileError> {
    let scopes = [(ScopeKind::Tenant, tenant), (ScopeKind::Space, space)]
        .map(|(kind, id)| Scope { kind, id });
    if covering_tombstones(tx, &scopes)
        .await?
        .iter()
        .any(|row| row.cause != ErasureCause::Removal)
    {
        return Err(SpaceAccessError::NotFound.into());
    }
    let goals = goal::Entity::find()
        .filter(goal::Column::TenantId.eq(tenant))
        .filter(goal::Column::SpaceId.eq(space))
        .all(tx)
        .await?;
    let allowed =
        readable_live_goals(state.caller_policy(), tx, Some(caller), goals.iter()).await?;
    Ok(goals
        .into_iter()
        .filter(|goal| allowed.contains(&goal.id))
        .map(|goal| (goal.id, goal))
        .collect())
}

fn at(millis: i64) -> anyhow::Result<ApiTime> {
    ApiTime::from_millis(millis).ok_or_else(|| anyhow::anyhow!("Spend time is out of range"))
}

fn window(now: ApiTime, zone: Option<&str>) -> anyhow::Result<(String, Vec<SpendDay>)> {
    let (name, zone) = zone
        .and_then(|name| TimeZone::get(name).ok().map(|zone| (name, zone)))
        .unwrap_or(("UTC", TimeZone::UTC));
    let today = Timestamp::from_millisecond(now.0.timestamp_millis())?
        .to_zoned_datetime(zone.clone())
        .date();
    let points = (0..WINDOW_DAYS)
        .rev()
        .map(|days| {
            let start = at(today
                .checked_sub(days.days())?
                .to_zoned_datetime(zone.clone())?
                .timestamp()
                .as_millisecond())?;
            Ok(SpendDay {
                start,
                amount: SpendSum::default(),
                incomplete: days == 0,
            })
        })
        .collect::<anyhow::Result<_>>()?;
    Ok((name.to_owned(), points))
}

type SeriesKey = (Uuid, String);
type Goals = HashMap<Uuid, goal::Model>;

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct SpendDay {
    start: ApiTime,
    amount: SpendSum,
    incomplete: bool,
}

#[derive(Clone, Debug)]
struct SpendSum {
    sum: f64,
    correction: f64,
    scale: f64,
}

impl Default for SpendSum {
    fn default() -> Self {
        Self {
            sum: 0.0,
            correction: 0.0,
            scale: 1.0,
        }
    }
}

impl SpendSum {
    fn add(&mut self, amount: f64) {
        let mut term = amount * self.scale;
        let mut sum = self.sum + term;
        // An intermediate sum can exceed the float range before later terms cancel.
        if sum.is_infinite() {
            self.scale *= 0.5;
            self.sum *= 0.5;
            self.correction *= 0.5;
            term *= 0.5;
            sum = self.sum + term;
        }
        self.correction += if self.sum.abs() >= term.abs() {
            (self.sum - sum) + term
        } else {
            (term - sum) + self.sum
        };
        self.sum = sum;
    }

    fn rounded(&self) -> anyhow::Result<f64> {
        let amount = (self.sum + self.correction) / self.scale;
        anyhow::ensure!(amount.is_finite(), "Reported spend sum is out of range");
        let magnitude = amount.abs();
        if magnitude.next_up() - magnitude > AMOUNT_PRECISION.recip() {
            return Ok(amount);
        }
        Ok((amount * AMOUNT_PRECISION).round() / AMOUNT_PRECISION)
    }
}

struct Series<'a> {
    latest: &'a Report,
    points: Vec<SpendDay>,
    intervals: Vec<AgentSpendInterval>,
    total: SpendSum,
    bases: BTreeSet<String>,
}

fn aggregate<'a>(
    goals: &Goals,
    days: &[SpendDay],
    reports: &'a [Report],
) -> BTreeMap<SeriesKey, Series<'a>> {
    let mut series = BTreeMap::new();
    for group in reports.chunk_by(|a, b| {
        a.goal_id == b.goal_id && a.agent_id == b.agent_id && a.unit_key == b.unit_key
    }) {
        let latest = &group[group.len() - 1];
        let series = series
            .entry((latest.agent_id, latest.unit_key.clone()))
            .or_insert_with(|| Series {
                latest,
                points: days.to_vec(),
                intervals: Vec::new(),
                total: SpendSum::default(),
                bases: BTreeSet::new(),
            });
        let order = |row: &Report| (row.as_of, row.created_at, row.id);
        if order(latest) > order(series.latest) {
            series.latest = latest;
        }
        series.total.add(latest.amount);
        series.bases.insert(latest.basis.clone());
        let goal = &goals[&latest.goal_id];
        let start = ApiTime(goal.created_at.min(group[0].as_of).to_utc());
        series.add_goal(days, group, start);
    }
    series
}

impl Series<'_> {
    fn add_goal(&mut self, days: &[SpendDay], reports: &[Report], start: ApiTime) {
        let at = |row: &Report| ApiTime(row.as_of.to_utc());
        let day = |time| days.partition_point(|point| point.start <= time);
        let mut previous = (day(start), 0.0, start);
        for rows in reports.chunk_by(|a, b| day(at(a)) == day(at(b))) {
            let last = &rows[rows.len() - 1];
            let to = at(&rows[0]);
            let end = day(to);
            let (start, amount, from) = previous;
            if end != 0 {
                let baseline = if start == end {
                    amount
                } else {
                    let first_amount = rows[0].amount;
                    self.add_interval((start, end), first_amount - amount, (from, to));
                    first_amount
                };
                if last.amount != baseline {
                    let sum = &mut self.points[end - 1].amount;
                    // Subtracting before summing can erase a small correction across goals.
                    sum.add(-baseline);
                    sum.add(last.amount);
                }
            }
            previous = (end, last.amount, at(last));
        }
    }

    fn add_interval(
        &mut self,
        (start, end): (usize, usize),
        amount: f64,
        (from, to): (ApiTime, ApiTime),
    ) {
        if amount != 0.0 {
            self.intervals.push(AgentSpendInterval { amount, from, to });
            for point in &mut self.points[start.saturating_sub(1)..end] {
                point.incomplete = true;
            }
        }
    }

    fn item(
        mut self,
        (id, name): (Uuid, String),
        sponsor: PersonRef,
        goal: &goal::Model,
        (end, fresh): (ApiTime, Duration),
    ) -> anyhow::Result<AgentSpendItem> {
        let latest = self.latest;
        let unit = latest.unit.clone();
        let as_of = ApiTime(latest.as_of.to_utc());
        let points = self
            .points
            .into_iter()
            .map(|point| {
                Ok(AgentSpendPoint {
                    start: point.start,
                    amount: point.amount.rounded()?,
                    incomplete: point.incomplete,
                })
            })
            .collect::<anyhow::Result<Vec<_>>>()?;
        let amounts = points
            .iter()
            .map(|point| spend_amount(point.amount, &unit))
            .collect::<Vec<_>>();
        let total = AgentSpendTotal {
            amount: self.total.rounded()?,
            bases: self.bases,
        };
        self.intervals
            .sort_by_key(|interval| (interval.from, interval.to));
        let line = message!(
            messages,
            "agent-spend-series",
            agent = Value::Text(name.clone()),
            days = Value::Count(i64::from(WINDOW_DAYS)),
            amounts = Value::Text(amounts.join(", "))
        )
        .english();
        Ok(AgentSpendItem {
            lines: [line],
            refs: [AgentSpendRef { id, name }],
            unit,
            sponsor,
            points,
            intervals: self.intervals,
            latest: AgentSpendLatest {
                amount: latest.amount,
                basis: latest.basis.clone(),
                as_of,
                goal: AgentSpendRef {
                    id: goal.id,
                    name: goal.title.clone(),
                },
            },
            total,
            reporting: end.0 - as_of.0 < chrono::Duration::from_std(fresh)?,
        })
    }
}

async fn series_page(
    (tx, state, caller): (&DatabaseTransaction, &LibraryState, &Caller),
    binding: &CursorBinding,
    (after, limit): (Option<SeriesKey>, usize),
    series: BTreeMap<SeriesKey, Series<'_>>,
    (agents, goals, start, end): (&HashMap<Uuid, String>, &Goals, ApiTime, ApiTime),
) -> Result<Page<AgentSpendItem>, AgentFileError> {
    let mut page: Vec<_> = series
        .into_iter()
        .filter(|(key, series)| {
            after.as_ref().is_none_or(|after| key > after)
                && (ApiTime(series.latest.as_of.to_utc()) >= start
                    || goals[&series.latest.goal_id].state == "active")
        })
        .take(limit + 1)
        .collect();
    let more = page.len() > limit;
    page.truncate(limit);
    let next_cursor = page
        .last()
        .filter(|_| more)
        .map(|((agent, unit), _)| encode_keyset(binding, SortKey::Text(unit.clone()), *agent));
    let ids: Vec<_> = page
        .iter()
        .map(|(_, series)| series.latest.sponsor_person_id.to_string())
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    let people = people_names(tx, &caller.tenant_id, &ids).await?;
    let items = page
        .into_iter()
        .map(|((id, _), series)| {
            let latest = series.latest;
            let by = latest.sponsor_person_id;
            let name = people
                .get(&by.to_string())
                .ok_or_else(|| anyhow::anyhow!("Missing spend sponsor"))?;
            let sponsor = PersonRef {
                id: by,
                name: name.clone(),
                former: false,
            };
            series.item(
                (id, agents[&id].clone()),
                sponsor,
                &goals[&latest.goal_id],
                (end, state.settings().core.tasks.goal_spend_fresh_for),
            )
        })
        .collect::<anyhow::Result<_>>()?;
    Ok(Page { items, next_cursor })
}
