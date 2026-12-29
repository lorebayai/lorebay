use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::iter::once;
use std::sync::Arc;
use std::time::Duration;

use anyhow::{Context, Result};
use chrono::Utc;
use futures_util::future::BoxFuture;
use lorebay_database::Database;
use lorebay_jobs::{JobContext, LeaseKey};
use lorebay_storage::{ErasureCause, Tombstone, covering_tombstones};
use lorebay_types::Parts;
use sea_orm::sea_query::{Expr, ExprTrait, OnConflict};
use sea_orm::{
    ColumnTrait, DatabaseTransaction, EntityTrait, IntoActiveModel, QueryFilter, QuerySelect,
};
use uuid::Uuid;

use crate::entity::{change_index_instance as instance, indexed_change as change};
use crate::{
    Applied, ChangeConsumer, Event, HandlerVersion, Hint, LiveBus, LogHandler, RESYNC_KIND, Scope,
    Start, drain_in_steps,
};

use super::grouping::{Anchor, LIVE_INSTANCE, assign, lock_anchors, remove_empty_cards};
use super::mapping::{anchor, map, scopes, versions};

const CHANGE_INDEX_LEASE: LeaseKey = LeaseKey::new(18);

struct ChangeIndexConsumer {
    bus: Arc<dyn LiveBus>,
    core_namespaces: BTreeSet<String>,
    foreign: BTreeSet<String>,
    grouped_within: Duration,
}

#[derive(Debug, thiserror::Error)]
#[error("{0}")]
struct PublishFailure(anyhow::Error);

struct Batch {
    first_event_id: Uuid,
    anchors: BTreeSet<Anchor>,
    changes: Vec<change::Model>,
}

/// Indexes retained Core space changes independently of the read surfaces. A card takes the changes to
/// one record that come within `grouped_within` of it.
pub fn change_index_consumer(
    bus: Arc<dyn LiveBus>,
    other_kinds: impl IntoIterator<Item = BTreeMap<String, Vec<i16>>>,
    grouped_within: Duration,
) -> Arc<dyn ChangeConsumer> {
    Arc::new(ChangeIndexConsumer {
        bus,
        grouped_within,
        core_namespaces: crate::event_kinds()
            .into_keys()
            .filter_map(|kind| kind.split_once('.').map(|(namespace, _)| namespace.into()))
            .collect(),
        foreign: other_kinds
            .into_iter()
            .flat_map(BTreeMap::into_keys)
            .collect(),
    })
}

impl ChangeConsumer for ChangeIndexConsumer {
    fn name(&self) -> &str {
        "catch_up"
    }

    fn after_commit(&self) -> Option<&dyn LogHandler> {
        Some(self)
    }
}

impl LogHandler for ChangeIndexConsumer {
    fn handler_version(&self) -> HandlerVersion {
        HandlerVersion::builder().library(2).build()
    }

    fn lease_key(&self) -> LeaseKey {
        CHANGE_INDEX_LEASE
    }

    fn start(&self) -> Start {
        // TODO(#1186): Read Core history before the oldest retained event.
        Start::Backfill
    }

    fn versions(&self, kind: &str) -> Option<&[i16]> {
        let (namespace, action) = kind.split_once('.')?;
        // Account events belong to no space; without this, Core's account kinds park all the others.
        if namespace == "account"
            || self.foreign.contains(kind)
            || action.contains('.')
            || !self.core_namespaces.contains(namespace)
        {
            return None;
        }
        versions(kind)
    }

    fn read<'a>(
        &'a self,
        database: &'a Database,
        events: &'a [Event],
    ) -> BoxFuture<'a, Result<Parts>> {
        Box::pin(async move {
            let mut parts = Parts::default();
            if let Some(first) = events.first() {
                let changes = map(database.connection(), events).await?;
                let anchors = changes.iter().map(anchor).collect();
                parts.insert(Arc::new(Batch {
                    first_event_id: first.id,
                    anchors,
                    changes,
                }));
            }
            Ok(parts)
        })
    }

    fn apply<'a>(
        &'a self,
        tx: &'a DatabaseTransaction,
        event: &'a Event,
        read: &'a Parts,
        _after: Option<Uuid>,
    ) -> BoxFuture<'a, Result<Applied>> {
        Box::pin(async move {
            if let Some(batch) = read
                .get::<Arc<Batch>>()
                .filter(|batch| batch.first_event_id == event.id)
            {
                let scopes = apply_batch(tx, batch, self.grouped_within).await?;
                if !scopes.is_empty() {
                    self.bus.publish(tx, &hints(scopes, "feed")).await?;
                }
            }
            Ok(Applied::Done)
        })
    }

    fn committed<'a>(
        &'a self,
        database: &'a Database,
        _events: &'a [Event],
    ) -> BoxFuture<'a, Result<()>> {
        self.bus.drain(database, Duration::ZERO)
    }

    fn committed_in_job<'a>(
        &'a self,
        context: &'a JobContext,
        _events: &'a [Event],
    ) -> BoxFuture<'a, Result<bool>> {
        let cutoff = Utc::now();
        Box::pin(async move { drain_in_steps(&*self.bus, context, cutoff).await })
    }

    fn resync<'a>(
        &'a self,
        database: &'a Database,
        events: &'a [Event],
    ) -> BoxFuture<'a, Result<()>> {
        Box::pin(async move {
            publish_resync(&*self.bus, database, events).await?;
            self.bus.drain(database, Duration::ZERO).await
        })
    }

    fn resync_in_job<'a>(
        &'a self,
        context: &'a JobContext,
        events: &'a [Event],
    ) -> BoxFuture<'a, Result<bool>> {
        Box::pin(async move {
            context
                .step(publish_resync(&*self.bus, context.database(), events))
                .await?;
            let cutoff = Utc::now();
            drain_in_steps(&*self.bus, context, cutoff).await
        })
    }
}

async fn publish_resync(bus: &dyn LiveBus, database: &Database, events: &[Event]) -> Result<()> {
    let hints = hints(indexed_scopes(database, events).await?, RESYNC_KIND);
    if !hints.is_empty() {
        database
            .write(async |tx| bus.publish(tx, &hints).await.map_err(PublishFailure))
            .await?;
    }
    Ok(())
}

fn is_hidden_tombstone(tombstone: &Tombstone) -> bool {
    matches!(
        tombstone.cause,
        ErasureCause::Deletion | ErasureCause::Erasure
    )
}

async fn apply_batch(
    tx: &DatabaseTransaction,
    batch: Arc<Batch>,
    grouped_within: Duration,
) -> Result<BTreeSet<Scope>> {
    use change::Column as C;
    let mut changes = batch.changes.clone();
    if changes.is_empty() {
        return Ok(BTreeSet::new());
    }
    lock_anchors(tx, batch.anchors.iter().copied()).await?;
    discard_indexed(tx, &mut changes).await?;
    let requested = changes.iter().flat_map(scopes).collect::<Vec<_>>();
    let hidden = covering_tombstones(tx, &requested)
        .await?
        .iter()
        .filter(|tombstone| is_hidden_tombstone(tombstone))
        .map(|tombstone| tombstone.scope)
        .collect::<HashSet<_>>();
    changes.retain(|row| !scopes(row).any(|scope| hidden.contains(&scope)));
    if changes.is_empty() {
        return Ok(BTreeSet::new());
    }
    changes.sort_unstable_by_key(|row| (row.event_time, row.change_id));
    let scopes = changes
        .iter()
        .flat_map(|row| live_scopes((row.tenant_id, row.space_id, row.goal_id, row.task_id)))
        .collect();
    let order = allocate_orders(tx, i64::try_from(changes.len())?).await?;
    let mut aliases = BTreeSet::new();
    for (offset, row) in changes.iter_mut().enumerate() {
        let matched = (anchor(row), grouped_within);
        row.card_id = assign(tx, row, matched, &mut aliases).await?;
        row.write_order = order + i64::try_from(offset)?;
    }
    for rows in changes.chunks(32) {
        change::Entity::insert_many(rows.iter().cloned().map(IntoActiveModel::into_active_model))
            .on_conflict(
                OnConflict::columns([C::InstanceNumber, C::ChangeId])
                    .do_nothing()
                    .to_owned(),
            )
            .exec(tx)
            .await?;
    }
    remove_empty_cards(tx, aliases).await?;
    Ok(scopes)
}

async fn discard_indexed(tx: &DatabaseTransaction, changes: &mut Vec<change::Model>) -> Result<()> {
    use change::Column as C;
    let mut seen: BTreeSet<Uuid> = change::Entity::find()
        .select_only()
        .column(C::ChangeId)
        .filter(C::InstanceNumber.eq(LIVE_INSTANCE))
        .filter(
            C::ChangeId.is_in(
                changes
                    .iter()
                    .map(|row| row.change_id)
                    .collect::<BTreeSet<_>>(),
            ),
        )
        .into_tuple()
        .all(tx)
        .await?
        .into_iter()
        .collect();
    changes.retain(|row| seen.insert(row.change_id));
    Ok(())
}

async fn allocate_orders(tx: &DatabaseTransaction, count: i64) -> Result<i64> {
    use instance::Column as C;
    // TODO(#1186): Allocate within the writer's registered instance during a rebuild.
    let rows = instance::Entity::update_many()
        .filter(C::Number.eq(LIVE_INSTANCE))
        .col_expr(C::NextWriteOrder, Expr::col(C::NextWriteOrder).add(count))
        .exec_with_returning(tx)
        .await?;
    Ok(rows
        .first()
        .context("missing live change index instance")?
        .next_write_order
        - count
        + 1)
}

async fn indexed_scopes(database: &Database, events: &[Event]) -> Result<BTreeSet<Scope>> {
    use change::Column as C;
    let mut scopes = BTreeSet::new();
    for batch in events.chunks(250) {
        let rows = change::Entity::find()
            .select_only()
            .columns([C::TenantId, C::SpaceId, C::GoalId, C::TaskId])
            .filter(C::InstanceNumber.eq(LIVE_INSTANCE))
            .filter(C::ChangeId.is_in(batch.iter().map(|event| event.id)))
            .into_tuple::<(Uuid, Uuid, Option<Uuid>, Option<Uuid>)>()
            .all(database.connection())
            .await?;
        scopes.extend(rows.into_iter().flat_map(live_scopes));
    }
    Ok(scopes)
}

fn live_scopes(
    (tenant_id, space_id, goal_id, task_id): (Uuid, Uuid, Option<Uuid>, Option<Uuid>),
) -> impl Iterator<Item = Scope> {
    once(Scope::Space {
        tenant_id,
        space_id,
    })
    .chain(
        [goal_id, task_id]
            .into_iter()
            .flatten()
            .map(move |object_id| Scope::LiveView {
                tenant_id,
                object_id,
            }),
    )
}

fn hints(scopes: BTreeSet<Scope>, kind: &str) -> Vec<Hint> {
    scopes
        .into_iter()
        .map(|scope| Hint {
            scope,
            kinds: [kind.into()].into(),
        })
        .collect()
}
