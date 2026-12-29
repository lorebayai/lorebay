use std::collections::{BTreeMap, BTreeSet};
use std::fmt::{self, Debug, Formatter};
use std::sync::Arc;
use std::time::Duration;

use anyhow::{Context, Result};
use chrono::{DateTime, TimeDelta, Utc};
use futures_util::future::BoxFuture;
use lorebay_core::{Hint, LiveBus, RESYNC_KIND, Scope};
use lorebay_database::is_database_timeout;
use lorebay_jobs::{Job, JobContext, ProcessRole, RunMode, every};

use sea_orm::sea_query::{LockBehavior, LockType};
use sea_orm::{
    ColumnTrait, ConnectionTrait, DatabaseTransaction, DbBackend, DbErr, EntityTrait, QueryFilter,
    QueryOrder, QuerySelect, Select, Set,
};
use serde_json::Value;
use tokio::time::sleep;
use tracing::warn;
use uuid::Uuid;

use crate::entity::live_outbox::{ActiveModel, Column, Entity, Model};

/// The default minimum age of rows recovered by the outbox job (`capacity.advanced.paces.outbox_age`).
pub const OUTBOX_AGE: Duration = Duration::from_secs(1);

/// Drains outbox rows a stopped writer left, at the configured cadence, on every work process.
pub struct LiveOutboxJob {
    bus: Arc<dyn LiveBus>,
    check: Duration,
    age: Duration,
}

impl LiveOutboxJob {
    /// Sets how often the job checks for abandoned outbox rows.
    pub fn with_check(mut self, check: Duration) -> Self {
        self.check = check;
        self
    }

    /// Sets how old an abandoned outbox row must be before the job picks it up.
    pub fn with_age(mut self, age: Duration) -> Self {
        self.age = age;
        self
    }

    pub fn new(bus: Arc<dyn LiveBus>) -> Self {
        let settings = crate::Settings::default();
        Self {
            bus,
            check: settings.outbox_check,
            age: settings.outbox_age,
        }
    }
}

impl Debug for LiveOutboxJob {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("LiveOutboxJob")
            .finish_non_exhaustive()
    }
}

impl Job for LiveOutboxJob {
    fn key(&self) -> &str {
        "live_outbox"
    }

    fn role(&self) -> ProcessRole {
        ProcessRole::Work
    }

    fn mode(&self) -> RunMode {
        RunMode::ClaimsRows
    }

    fn run<'a>(&'a self, context: &'a JobContext) -> BoxFuture<'a, Result<()>> {
        let tick_context = context.clone();
        let bus = self.bus.clone();
        let age = self.age;
        Box::pin(every(context, self.check, async move || {
            drain_tick(&bus, &tick_context, age).await
        }))
    }
}

async fn drain_tick(bus: &Arc<dyn LiveBus>, context: &JobContext, age: Duration) -> Result<()> {
    let cutoff = drain_cutoff(age)?;
    if !context
        .step(has_rows(context.database().connection(), cutoff))
        .await?
    {
        return Ok(());
    }
    let timed_out = drain_outbox_steps(&**bus, context, cutoff).await?;
    if timed_out {
        tokio::select! {
            biased;
            () = context.stopped() => {}
            () = sleep(age * 3) => {}
        }
    }
    Ok(())
}

async fn drain_outbox_steps(
    bus: &dyn LiveBus,
    context: &JobContext,
    cutoff: DateTime<Utc>,
) -> Result<bool> {
    while !context.is_stopping() {
        match context
            .step(bus.drain_step(context.database(), cutoff))
            .await
        {
            Ok(true) => {}
            Ok(false) => return Ok(false),
            Err(error) if is_database_timeout(error.as_ref()) => {
                warn!(%error, "live outbox drain timed out");
                return Ok(true);
            }
            Err(error) => return Err(error),
        }
    }
    Ok(false)
}

pub(crate) fn drain_cutoff(age: Duration) -> Result<DateTime<Utc>> {
    Utc::now()
        .checked_sub_signed(TimeDelta::from_std(age)?)
        .context("live outbox cutoff is outside the timestamp range")
}

pub(crate) async fn has_rows<C: ConnectionTrait>(
    connection: &C,
    older_than: DateTime<Utc>,
) -> Result<bool, DbErr> {
    Ok(eligible_rows(older_than)
        .select_only()
        .column(Column::Id)
        .into_tuple::<Uuid>()
        .one(connection)
        .await?
        .is_some())
}

pub(crate) fn merge_hints(hints: impl IntoIterator<Item = Hint>) -> Vec<Hint> {
    let mut by_scope = BTreeMap::<_, (BTreeSet<String>, Option<i64>)>::new();
    for mut hint in hints {
        let revision = hint.take_display_revision();
        let (kinds, highest) = by_scope
            .entry((hint.scope, revision.is_some()))
            .or_default();
        kinds.extend(hint.kinds);
        *highest = (*highest).max(revision);
    }
    by_scope
        .into_iter()
        .map(|((scope, _), (kinds, revision))| {
            Hint::builder()
                .scope(scope)
                .kinds(kinds)
                .build()
                .with_display_revision(revision)
        })
        .collect()
}

#[cfg(feature = "postgres")]
pub(crate) async fn oldest_row(
    transaction: &DatabaseTransaction,
    older_than: DateTime<Utc>,
) -> Result<Option<DateTime<Utc>>, DbErr> {
    eligible_rows(older_than)
        .select_only()
        .column(Column::CreatedAt)
        .order_by_asc(Column::CreatedAt)
        .into_tuple::<DateTime<Utc>>()
        .one(transaction)
        .await
}

pub(crate) async fn take_rows(
    transaction: &DatabaseTransaction,
    older_than: DateTime<Utc>,
    batch: u64,
) -> Result<Vec<Hint>, DbErr> {
    let mut query = eligible_rows(older_than)
        .order_by_asc(Column::CreatedAt)
        .order_by_asc(Column::Id)
        .limit(batch);
    if transaction.get_database_backend() == DbBackend::Postgres {
        query = query.lock_with_behavior(LockType::Update, LockBehavior::SkipLocked);
    }
    let rows = query.all(transaction).await?;
    if rows.is_empty() {
        return Ok(Vec::new());
    }
    let ids: Vec<_> = rows.iter().map(|row| row.id).collect();
    let hints = rows
        .into_iter()
        .map(outbox_hint)
        .collect::<Result<Vec<_>, _>>()?;
    Entity::delete_many()
        .filter(Column::Id.is_in(ids))
        .exec(transaction)
        .await?;
    Ok(merge_hints(hints))
}

pub(crate) fn validate_hint(hint: &Hint) -> Result<(), DbErr> {
    if hint.scope == Scope::All && (hint.kinds.len() != 1 || !hint.kinds.contains(RESYNC_KIND)) {
        return Err(DbErr::Custom(
            "the all scope requires the resync kind alone".into(),
        ));
    }
    Ok(())
}

pub(crate) async fn write_hints(
    transaction: &DatabaseTransaction,
    hints: &[Hint],
    now: DateTime<Utc>,
) -> Result<(), DbErr> {
    if hints.is_empty() {
        return Ok(());
    }
    for hint in hints {
        validate_hint(hint)?;
    }
    Entity::insert_many(hints.iter().map(|hint| outbox_row(hint, now)))
        .exec_without_returning(transaction)
        .await?;
    Ok(())
}

fn eligible_rows(older_than: DateTime<Utc>) -> Select<Entity> {
    Entity::find().filter(Column::CreatedAt.lte(older_than.fixed_offset()))
}

fn outbox_hint(row: Model) -> Result<Hint, DbErr> {
    let scope = match (row.scope_kind.as_str(), row.tenant_id, row.scope_id) {
        ("account", None, Some(account_id)) => Scope::Account { account_id },
        ("all", None, None) => Scope::All,
        ("live_view", Some(tenant_id), Some(object_id)) => Scope::LiveView {
            tenant_id,
            object_id,
        },
        ("space", Some(tenant_id), Some(space_id)) => Scope::Space {
            tenant_id,
            space_id,
        },
        ("tenant", Some(tenant_id), None) => Scope::Tenant { tenant_id },
        _ => return Err(DbErr::Custom("invalid scope in the live outbox".into())),
    };
    let kinds: BTreeSet<String> =
        serde_json::from_value(row.kinds).map_err(|error| DbErr::Json(error.to_string()))?;
    let hint = Hint::builder().scope(scope).kinds(kinds).build();
    validate_hint(&hint)?;
    Ok(hint)
}

fn outbox_row(hint: &Hint, now: DateTime<Utc>) -> ActiveModel {
    let (scope_kind, tenant_id, scope_id) = match hint.scope {
        Scope::Account { account_id } => ("account", None, Some(account_id)),
        Scope::All => ("all", None, None),
        Scope::LiveView {
            tenant_id,
            object_id,
        } => ("live_view", Some(tenant_id), Some(object_id)),
        Scope::Space {
            tenant_id,
            space_id,
        } => ("space", Some(tenant_id), Some(space_id)),
        Scope::Tenant { tenant_id } => ("tenant", Some(tenant_id), None),
    };
    ActiveModel {
        id: Set(Uuid::now_v7()),
        scope_kind: Set(scope_kind.into()),
        tenant_id: Set(tenant_id),
        scope_id: Set(scope_id),
        kinds: Set(Value::Array(
            hint.kinds.iter().cloned().map(Value::String).collect(),
        )),
        created_at: Set(now.fixed_offset()),
    }
}
