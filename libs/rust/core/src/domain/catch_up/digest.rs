use std::cmp::{Reverse, max};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::ops::Range;
use std::slice::from_ref;
use std::sync::Arc;

use chrono::{DateTime, Utc};
use sea_orm::prelude::DateTimeWithTimeZone;
use sea_orm::sea_query::Func;
use sea_orm::{
    ColumnTrait, ConnectionTrait, DatabaseTransaction, EntityTrait, QueryFilter, QuerySelect,
};
use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::feed::FeedFilters;
use super::feed_query::{
    ChangeAccess, FeedAccess, FeedSpace, RecordRead, allow_targets, allowed_records, col, goal_key,
    readable_changes, task_key,
};
use super::mutes::ActiveMutes;
use super::seen_reads::OPERATION;
use crate::domain::agent_names::agent_names_for;
use crate::domain::goals::check_counts;
use crate::domain::key::{KeyKind, format_key};
use crate::domain::short_links::{LinkKind, short_link};
use crate::domain::space_access::check_caller_namespace;
use crate::domain::stored::require_stored_id;
use crate::entity::{consumer_position, event, indexed_change, space_goal, space_task};
use crate::events::after_position;
use crate::repository::{
    GoalSpendReportRepository, GoalUpdateRepository, PersonRequestRepository, goal_rank,
};
use crate::{Caller, LibrarySettings, LibraryState, Position};

const CONSUMER: &str = "catch_up";
const PROPOSED: &str = "proposed";
const RESULT_DELIVERED: &str = "result_delivered";
const TASK_FAILED: &str = "task_failed";

/// A space's changed goals and completed work outside any goal, read as the recipient.
#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct GoalDigestSpace {
    pub id: Uuid,
    pub name: String,
    pub goals: Vec<GoalDigestRow>,
    pub more: usize,
    pub off_track: usize,
    pub at_risk: usize,
    pub on_track: usize,
    pub total_goals: usize,
    pub done: i64,
    pub failed: i64,
    pub done_tasks: Vec<(Uuid, i64)>,
    pub failed_tasks: Vec<(Uuid, i64)>,
}

/// Current goal facts with counts of readable changes in the digest window.
#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct GoalDigestRow {
    pub id: Uuid,
    pub key: String,
    pub title: String,
    pub state: String,
    pub health: Option<String>,
    pub checks_passed: i64,
    pub checks_total: i64,
    pub short_link: Option<String>,
    pub update: Option<GoalDigestUpdate>,
    pub results: i64,
    pub answers: i64,
    pub knowledge: i64,
    pub spend: Vec<(String, f64)>,
}

/// The latest goal update, including its author and the health they stated.
#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct GoalDigestUpdate {
    pub headline: String,
    pub health: String,
    pub author: String,
    pub at: DateTime<Utc>,
}

/// Reads changed goals in the caller's snapshot. An incomplete change index fails the read so the
/// delivery worker retries the same window rather than mailing a permanently incomplete digest.
pub async fn read_goal_changes_in(
    tx: &DatabaseTransaction,
    state: &LibraryState,
    caller: &Caller,
    window: Range<DateTime<Utc>>,
    limit: usize,
) -> anyhow::Result<Vec<GoalDigestSpace>> {
    caller.person()?;
    check_caller_namespace(tx, caller, &caller.tenant_id).await?;
    let tenant = require_stored_id(&caller.tenant_id)?;
    require_fresh(tx, tenant, window.end).await?;
    let access = FeedAccess {
        tx,
        state,
        caller,
        tenant,
        shared_channel: false,
    };
    let filters = FeedFilters::default();
    let mut spaces = access.spaces(&filters, OPERATION, None).await?;
    let mutes = ActiveMutes::load(tx, caller, tenant, true)
        .await?
        .map(Arc::new);
    if let Some(mutes) = mutes.as_ref() {
        for space in &mut spaces {
            space.mutes = Some(mutes.clone());
        }
    }
    let muted_agents: Vec<Uuid> = mutes
        .as_ref()
        .map(|mutes| mutes.agents.iter().copied().collect())
        .unwrap_or_default();
    let mut by_space = Vec::new();
    // Request visibility depends on each space's request policy, as in the Feed.
    for space in spaces {
        let rows = change_counts(&access, &space, &window).await?;
        by_space.push((space, rows));
    }
    let rows = by_space.iter().flat_map(|(_, rows)| rows);
    let allowed = allowed_records(&access, rows.clone().map(|row| &row.record)).await?;
    let goal_ids = rows.filter_map(|row| row.goal_id).collect::<BTreeSet<_>>();
    let allowed_goals = allow_targets(&access, goal_ids.into_iter().map(RecordRead::Goal)).await?;
    let mut changes = by_space
        .iter()
        .map(|(space, rows)| (space.identity.id, changes(rows, &allowed, &allowed_goals)))
        .collect::<HashMap<_, _>>();
    exclude_waiting_results(access.tx, caller.person_id(), &mut changes).await?;
    let (goals, health_totals) =
        goal_rows(&access, &changes, (limit, window.end), &muted_agents).await?;
    Ok(build_digest_spaces(
        by_space,
        &changes,
        goals,
        &health_totals,
    ))
}

#[derive(Default)]
struct GoalHealthTotals {
    off_track: usize,
    at_risk: usize,
    on_track: usize,
    total: usize,
}

async fn exclude_waiting_results(
    tx: &DatabaseTransaction,
    person_id: &str,
    changes: &mut HashMap<Uuid, Changes>,
) -> anyhow::Result<()> {
    let ids: Vec<Uuid> = changes
        .values()
        .flat_map(|space| space.done_tasks.keys().copied())
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    if ids.is_empty() {
        return Ok(());
    }
    let person = require_stored_id(person_id)?;
    let waiting: HashSet<Uuid> = PersonRequestRepository::builder()
        .connection(tx)
        .build()
        .open_results_for_tasks(&ids)
        .await?
        .into_iter()
        .filter(|request| request.waits_on == Some(person))
        .filter_map(|request| request.from_task_id)
        .collect();
    if waiting.is_empty() {
        return Ok(());
    }
    for space in changes.values_mut() {
        for id in &waiting {
            if let Some(count) = space.done_tasks.get_mut(id) {
                *count = count.saturating_sub(1);
                if *count == 0 {
                    space.done_tasks.remove(id);
                }
            }
        }
        space.done = space.done_tasks.values().sum();
    }
    Ok(())
}

fn build_digest_spaces(
    by_space: Vec<(FeedSpace, Vec<ChangeCount>)>,
    changes: &HashMap<Uuid, Changes>,
    mut goals: HashMap<Uuid, Vec<GoalDigestRow>>,
    health_totals: &HashMap<Uuid, GoalHealthTotals>,
) -> Vec<GoalDigestSpace> {
    let mut result = Vec::new();
    for (space, _) in by_space {
        let changes = &changes[&space.identity.id];
        let rows = goals.remove(&space.identity.id).unwrap_or_default();
        let more = changes.goals.len().saturating_sub(rows.len());
        let totals = health_totals.get(&space.identity.id);
        if !rows.is_empty() || changes.done > 0 || changes.failed > 0 {
            result.push(GoalDigestSpace {
                id: space.identity.id,
                name: space.identity.name,
                goals: rows,
                more,
                off_track: totals.map_or(0, |t| t.off_track),
                at_risk: totals.map_or(0, |t| t.at_risk),
                on_track: totals.map_or(0, |t| t.on_track),
                total_goals: totals.map_or(0, |t| t.total),
                done: changes.done,
                failed: changes.failed,
                done_tasks: changes.done_tasks.iter().map(|(&id, &n)| (id, n)).collect(),
                failed_tasks: changes
                    .failed_tasks
                    .iter()
                    .map(|(&id, &n)| (id, n))
                    .collect(),
            });
        }
    }
    result.sort_by(|a, b| (&a.name, a.id).cmp(&(&b.name, b.id)));
    result
}

async fn require_fresh(
    tx: &DatabaseTransaction,
    tenant: Uuid,
    end: DateTime<Utc>,
) -> anyhow::Result<()> {
    use event::Column as E;
    let saved = consumer_position::Entity::find_by_id(CONSUMER)
        .one(tx)
        .await?;
    let (xid, seq) = saved
        .as_ref()
        .map_or((0, 0), |p| (p.position_xid, p.position_seq));
    let in_window = event::Entity::find()
        .filter(E::TenantId.eq(tenant))
        .filter(E::OccurredAt.lt(end.fixed_offset()))
        .select_only()
        .column(E::Id);
    let tail = in_window
        .clone()
        .filter(after_position(
            tx.get_database_backend(),
            Position { xid, seq },
        ))
        .into_tuple::<Uuid>()
        .one(tx)
        .await?;
    let fan_out = if let Some(id) = saved.and_then(|p| p.fan_out_event_id) {
        in_window
            .filter(E::Id.eq(id))
            .into_tuple::<Uuid>()
            .one(tx)
            .await?
    } else {
        None
    };
    anyhow::ensure!(
        tail.is_none() && fan_out.is_none(),
        "The catch-up index has not reached the digest window"
    );
    Ok(())
}

#[derive(sea_orm::FromQueryResult)]
struct ChangeCount {
    goal_id: Option<Uuid>,
    kind: String,
    subkind: String,
    count: i64,
    newest: DateTimeWithTimeZone,
    #[sea_orm(nested)]
    record: ChangeAccess,
}

#[derive(Default)]
struct Counts {
    total: i64,
    newest: Option<DateTimeWithTimeZone>,
    results: i64,
    answers: i64,
    knowledge: i64,
}

#[derive(Default)]
struct Changes {
    goals: BTreeMap<Uuid, Counts>,
    done: i64,
    failed: i64,
    done_tasks: BTreeMap<Uuid, i64>,
    failed_tasks: BTreeMap<Uuid, i64>,
}

fn changes(
    rows: &[ChangeCount],
    allowed: &HashSet<RecordRead>,
    goals: &HashSet<RecordRead>,
) -> Changes {
    let mut changes = Changes::default();
    for row in rows.iter().filter(|row| row.record.readable(allowed)) {
        if let Some(goal) = row.goal_id {
            if goals.contains(&RecordRead::Goal(goal)) {
                let counts = changes.goals.entry(goal).or_default();
                counts.add(row);
            }
        } else {
            match row.subkind.as_str() {
                RESULT_DELIVERED => {
                    changes.done += row.count;
                    *changes.done_tasks.entry(row.record.record_id).or_default() += row.count;
                }
                TASK_FAILED => {
                    changes.failed += row.count;
                    *changes
                        .failed_tasks
                        .entry(row.record.record_id)
                        .or_default() += row.count;
                }
                _ => {}
            }
        }
    }
    changes
}

impl Counts {
    fn add(&mut self, row: &ChangeCount) {
        self.total += row.count;
        self.newest = max(self.newest, Some(row.newest));
        match row.subkind.as_str() {
            RESULT_DELIVERED | TASK_FAILED => self.results += row.count,
            "answer" => self.answers += row.count,
            _ => {}
        }
        if row.kind == "knowledge" {
            self.knowledge += row.count;
        }
    }
}

async fn change_counts(
    access: &FeedAccess<'_>,
    space: &FeedSpace,
    window: &Range<DateTime<Utc>>,
) -> anyhow::Result<Vec<ChangeCount>> {
    use indexed_change::Column as C;
    let query = readable_changes(
        access.tenant,
        None,
        &FeedFilters::default(),
        from_ref(space),
    )
    .filter(C::SpaceId.eq(space.identity.id))
    .filter(C::EventTime.gte(window.start.fixed_offset()))
    .filter(C::EventTime.lt(window.end.fixed_offset()))
    .select_only()
    .columns([C::GoalId, C::Kind, C::Subkind, C::RecordKind, C::RecordId])
    .expr_as(task_key(), "task_key")
    .expr_as(goal_key(), "goal_key")
    .expr_as(Func::count(col(C::ChangeId)), "count")
    .expr_as(Func::max(col(C::EventTime)), "newest")
    .group_by(C::GoalId)
    .group_by(C::Kind)
    .group_by(C::Subkind)
    .group_by(C::RecordKind)
    .group_by(C::RecordId)
    .group_by(col(space_task::Column::RandomId))
    .group_by(col(space_goal::Column::Id));
    let query = if let Some(joined_at) = space.joined_at {
        query.filter(C::EventTime.gt(joined_at))
    } else {
        query
    };
    Ok(query.into_model::<ChangeCount>().all(access.tx).await?)
}

async fn goal_rows(
    access: &FeedAccess<'_>,
    changes: &HashMap<Uuid, Changes>,
    (limit, end): (usize, DateTime<Utc>),
    muted_agents: &[Uuid],
) -> anyhow::Result<(
    HashMap<Uuid, Vec<GoalDigestRow>>,
    HashMap<Uuid, GoalHealthTotals>,
)> {
    let ids = changes
        .values()
        .flat_map(|changes| changes.goals.keys().copied())
        .collect::<Vec<_>>();
    if ids.is_empty() {
        return Ok((HashMap::new(), HashMap::new()));
    }
    let mut goals = space_goal::Entity::find()
        .filter(space_goal::Column::TenantId.eq(access.tenant))
        .filter(space_goal::Column::Id.is_in(ids))
        .all(access.tx)
        .await?;
    let health_totals = count_goal_health(&goals);
    goals.sort_by_key(|goal| {
        let counts = &changes[&goal.space_id].goals[&goal.id];
        (
            goal.space_id,
            goal_rank(&goal.state, goal.health.as_deref()),
            Reverse(counts.total),
            Reverse(counts.newest),
            goal.number,
        )
    });
    let mut per_space = HashMap::<Uuid, usize>::new();
    goals.retain(|goal| {
        let count = per_space.entry(goal.space_id).or_default();
        *count += 1;
        *count <= limit
    });
    let ids = goals.iter().map(|goal| goal.id).collect::<Vec<_>>();
    let pairs = goals
        .iter()
        .map(|goal| (goal.id, goal.terms_version))
        .collect::<Vec<_>>();
    let updates = latest_updates(access, &goals, &ids, end, muted_agents).await?;
    let checks = if pairs.is_empty() {
        HashMap::new()
    } else {
        check_counts(access.tx, &pairs, end).await?
    };
    let totals = GoalSpendReportRepository::builder()
        .connection(access.tx)
        .build()
        .totals(access.tenant, &ids)
        .await?;
    let rows = build_goal_rows(
        goals,
        GoalLookup {
            changes,
            updates,
            checks,
            totals,
            settings: access.state.settings(),
        },
    );
    Ok((rows, health_totals))
}

fn count_goal_health(goals: &[space_goal::Model]) -> HashMap<Uuid, GoalHealthTotals> {
    let mut totals = HashMap::<Uuid, GoalHealthTotals>::new();
    for goal in goals {
        let entry = totals.entry(goal.space_id).or_default();
        entry.total += 1;
        if matches!(goal.state.as_str(), "achieved" | "dropped") {
            continue;
        }
        match goal.health.as_deref() {
            Some("off_track") => entry.off_track += 1,
            Some("at_risk") => entry.at_risk += 1,
            Some("on_track") => entry.on_track += 1,
            _ => {}
        }
    }
    totals
}

struct GoalLookup<'a> {
    changes: &'a HashMap<Uuid, Changes>,
    updates: HashMap<Uuid, GoalDigestUpdate>,
    checks: HashMap<Uuid, (usize, usize)>,
    totals: Vec<(Uuid, String, f64)>,
    settings: &'a LibrarySettings,
}

fn build_goal_rows(
    goals: Vec<space_goal::Model>,
    mut lookup: GoalLookup<'_>,
) -> HashMap<Uuid, Vec<GoalDigestRow>> {
    let mut rows = HashMap::<Uuid, Vec<GoalDigestRow>>::new();
    for goal in goals {
        let counts = &lookup.changes[&goal.space_id].goals[&goal.id];
        let (passed, total) = lookup.checks.get(&goal.id).copied().unwrap_or((0, 0));
        rows.entry(goal.space_id).or_default().push(GoalDigestRow {
            id: goal.id,
            key: format_key(KeyKind::Goal, goal.number),
            title: goal.title,
            health: if goal.state == PROPOSED {
                Some(PROPOSED.into())
            } else {
                goal.health
            },
            state: goal.state,
            checks_passed: i64::try_from(passed).unwrap_or(i64::MAX),
            checks_total: i64::try_from(total).unwrap_or(i64::MAX),
            short_link: short_link(lookup.settings, LinkKind::Goal, &goal.link_token),
            update: lookup.updates.remove(&goal.id),
            results: counts.results,
            answers: counts.answers,
            knowledge: counts.knowledge,
            spend: lookup
                .totals
                .iter()
                .filter(|(id, _, _)| *id == goal.id)
                .map(|(_, unit, amount)| (unit.clone(), *amount))
                .collect(),
        });
    }
    rows
}

async fn latest_updates(
    access: &FeedAccess<'_>,
    goals: &[space_goal::Model],
    ids: &[Uuid],
    end: DateTime<Utc>,
    muted_agents: &[Uuid],
) -> anyhow::Result<HashMap<Uuid, GoalDigestUpdate>> {
    let updates = GoalUpdateRepository::builder()
        .connection(access.tx)
        .build()
        .latest_before(ids, end, muted_agents)
        .await?;
    let spaces = goals
        .iter()
        .map(|goal| goal.space_id)
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect::<Vec<_>>();
    let authors = agent_names_for(
        access.tx,
        &access.caller.tenant_id,
        &spaces,
        access.caller.person_id(),
    )
    .await?;
    let updates = updates
        .into_iter()
        .map(|update| {
            let author = authors
                .get(&update.agent_id)
                .cloned()
                .ok_or_else(|| anyhow::anyhow!("Missing goal update author"))?;
            Ok((
                update.goal_id,
                GoalDigestUpdate {
                    headline: update.headline,
                    health: update.health,
                    author,
                    at: update.created_at.to_utc(),
                },
            ))
        })
        .collect::<anyhow::Result<HashMap<_, _>>>()?;
    Ok(updates)
}
