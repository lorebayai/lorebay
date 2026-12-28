use std::cmp::{Reverse, max};
use std::collections::{BTreeMap, HashMap};
use std::ops::Range;
use std::slice::from_ref;

use chrono::{DateTime, Utc};
use sea_orm::prelude::DateTimeWithTimeZone;
use sea_orm::sea_query::{Cond, Expr, ExprTrait, Func, Query};
use sea_orm::{ColumnTrait, DatabaseTransaction, EntityTrait, QueryFilter, QuerySelect};
use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::feed::FeedFilters;
use super::feed_query::{
    ChangeAccess, FeedAccess, FeedSpace, RecordRead, allow_targets, allowed_records, col, goal_key,
    readable_changes, task_key,
};
use super::seen_reads::OPERATION;
use crate::domain::agent_names::agent_names_for;
use crate::domain::key::{KeyKind, format_key};
use crate::domain::space_access::check_caller_namespace;
use crate::domain::stored::require_stored_id;
use crate::entity::{
    consumer_position, event, indexed_change, parked_event, space_goal, space_task,
};
use crate::repository::{GoalSpendReportRepository, GoalUpdateRepository};
use crate::{Caller, LibraryState};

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
    pub done: i64,
    pub failed: i64,
}

/// Current goal facts with counts of readable changes in the digest window.
#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct GoalDigestRow {
    pub key: String,
    pub title: String,
    pub health: Option<String>,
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
    require_fresh(tx, window.end).await?;
    let access = FeedAccess {
        tx,
        state,
        caller,
        tenant: require_stored_id(&caller.tenant_id)?,
        shared_channel: false,
    };
    let filters = FeedFilters::default();
    let spaces = access.spaces(&filters, OPERATION, None).await?;
    let mut result = Vec::new();
    for space in spaces {
        let changes = changes(&access, &space, &window).await?;
        let rows = goal_rows(&access, &changes, (limit, window.end)).await?;
        let more = changes.goals.len().saturating_sub(rows.len());
        if !rows.is_empty() || changes.done > 0 || changes.failed > 0 {
            result.push(GoalDigestSpace {
                id: space.identity.id,
                name: space.identity.name,
                goals: rows,
                more,
                done: changes.done,
                failed: changes.failed,
            });
        }
    }
    result.sort_by(|a, b| (&a.name, a.id).cmp(&(&b.name, b.id)));
    Ok(result)
}

async fn require_fresh(tx: &DatabaseTransaction, end: DateTime<Utc>) -> anyhow::Result<()> {
    use event::Column as E;
    use parked_event::Column as P;
    let saved = consumer_position::Entity::find_by_id(CONSUMER)
        .one(tx)
        .await?;
    let (xid, seq) = saved
        .as_ref()
        .map_or((0, 0), |p| (p.position_xid, p.position_seq));
    let pending = Cond::any()
        .add(E::Xid.gt(xid))
        .add(E::Xid.eq(xid).and(E::Seq.gt(seq)))
        .add(E::Id.eq(saved.and_then(|p| p.fan_out_event_id)))
        .add(Expr::exists(
            Query::select()
                .expr(Expr::val(1))
                .from(parked_event::Entity)
                .and_where(P::Consumer.eq(CONSUMER))
                .and_where(col(P::EventId).eq(col(E::Id)))
                .and_where(P::AppliedAt.is_null())
                .to_owned(),
        ));
    let behind = event::Entity::find()
        .filter(E::OccurredAt.lt(end.fixed_offset()))
        .filter(pending)
        .select_only()
        .column(E::Id)
        .into_tuple::<Uuid>()
        .one(tx)
        .await?;
    anyhow::ensure!(
        behind.is_none(),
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
}

async fn changes(
    access: &FeedAccess<'_>,
    space: &FeedSpace,
    window: &Range<DateTime<Utc>>,
) -> anyhow::Result<Changes> {
    let rows = change_counts(access, space, window).await?;
    let allowed = allowed_records(access, rows.iter().map(|row| &row.record)).await?;
    let goals = allow_targets(
        access,
        rows.iter()
            .filter_map(|row| row.goal_id.map(RecordRead::Goal)),
    )
    .await?;
    let mut changes = Changes::default();
    for row in rows.iter().filter(|row| row.record.readable(&allowed)) {
        if let Some(goal) = row.goal_id {
            if goals.contains(&RecordRead::Goal(goal)) {
                let counts = changes.goals.entry(goal).or_default();
                counts.add(row);
            }
        } else {
            match row.subkind.as_str() {
                RESULT_DELIVERED => changes.done += row.count,
                TASK_FAILED => changes.failed += row.count,
                _ => {}
            }
        }
    }
    Ok(changes)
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
    let start = space
        .joined_at
        .map_or(window.start, |at| max(window.start, at.to_utc()));
    let query = readable_changes(
        access.tenant,
        None,
        &FeedFilters::default(),
        from_ref(space),
    )
    .filter(C::SpaceId.eq(space.identity.id))
    .filter(C::EventTime.gte(start.fixed_offset()))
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
    changes: &Changes,
    (limit, end): (usize, DateTime<Utc>),
) -> anyhow::Result<Vec<GoalDigestRow>> {
    let mut goals = space_goal::Entity::find()
        .filter(space_goal::Column::TenantId.eq(access.tenant))
        .filter(space_goal::Column::Id.is_in(changes.goals.keys().copied()))
        .all(access.tx)
        .await?;
    goals.sort_by_key(|goal| {
        let counts = &changes.goals[&goal.id];
        (Reverse(counts.total), Reverse(counts.newest), goal.number)
    });
    goals.truncate(limit);
    let ids = goals.iter().map(|goal| goal.id).collect::<Vec<_>>();
    let mut updates = latest_updates(access, &goals, &ids, end).await?;
    let totals = GoalSpendReportRepository::builder()
        .connection(access.tx)
        .build()
        .totals(access.tenant, &ids)
        .await?;
    Ok(goals
        .into_iter()
        .map(|goal| {
            let counts = &changes.goals[&goal.id];
            GoalDigestRow {
                key: format_key(KeyKind::Goal, goal.number),
                title: goal.title,
                health: if goal.state == PROPOSED {
                    Some(PROPOSED.into())
                } else {
                    goal.health
                },
                update: updates.remove(&goal.id),
                results: counts.results,
                answers: counts.answers,
                knowledge: counts.knowledge,
                spend: totals
                    .iter()
                    .filter(|(id, _, _)| *id == goal.id)
                    .map(|(_, unit, amount)| (unit.clone(), *amount))
                    .collect(),
            }
        })
        .collect())
}

async fn latest_updates(
    access: &FeedAccess<'_>,
    goals: &[space_goal::Model],
    ids: &[Uuid],
    end: DateTime<Utc>,
) -> anyhow::Result<HashMap<Uuid, GoalDigestUpdate>> {
    let updates = GoalUpdateRepository::builder()
        .connection(access.tx)
        .build()
        .latest_before(ids, end)
        .await?;
    let spaces = goals.iter().map(|goal| goal.space_id).collect::<Vec<_>>();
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
