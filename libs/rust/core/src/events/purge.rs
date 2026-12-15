use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;

use chrono::Utc;
use futures_util::{FutureExt, future::BoxFuture};
use lorebay_storage::{
    ErasureCause, KeyRange, PurgeFunction, PurgeRequest, PurgeStep, Scope, ScopeKind, StorageError,
};
use sea_orm::sea_query::Expr;
use sea_orm::{
    ColumnTrait, DatabaseTransaction, DbErr, EntityTrait, QueryFilter, QueryOrder, QuerySelect,
    Select,
};
use serde_json::{Value, from_value, to_value};
use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::delete_moment_facts;
use super::facts::json_error;
use crate::entity::{moment_fact as fact, moment_fact_scope as scope_row};

/// Purges names covered by space, record and file removals and erasures; deletions retain facts.
pub fn moment_fact_purge_functions() -> Vec<Arc<dyn PurgeFunction>> {
    [ScopeKind::Space, ScopeKind::Record, ScopeKind::File]
        .into_iter()
        .flat_map(|kind| {
            [ErasureCause::Removal, ErasureCause::Erasure]
                .into_iter()
                .map(move |cause| {
                    Arc::new(MomentFactPurge { kind, cause }) as Arc<dyn PurgeFunction>
                })
        })
        .collect()
}

const MAX_STEP_ROWS: u64 = 1_000;
const STEP_ROWS: u64 = 250;

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct MomentFactPurge {
    kind: ScopeKind,
    cause: ErasureCause,
}

impl PurgeFunction for MomentFactPurge {
    fn name(&self) -> &'static str {
        "core.moment_facts"
    }
    fn scope_kind(&self) -> ScopeKind {
        self.kind
    }
    fn cause(&self) -> ErasureCause {
        self.cause
    }

    fn split<'a>(
        &'a self,
        tx: &'a DatabaseTransaction,
        scope: &'a Scope,
        after: Option<&'a str>,
        limit: u64,
    ) -> BoxFuture<'a, Result<Vec<KeyRange>, StorageError>> {
        async move {
            let rows = ranged(scope, after, None)?
                .select_only()
                .column(scope_row::Column::EventId)
                .limit(limit + 1)
                .into_tuple::<Uuid>()
                .all(tx)
                .await
                .map_err(database_error)?;
            if rows.is_empty() || (after.is_none() && rows.len() as u64 <= limit) {
                return Ok(Vec::new());
            }
            let to = if rows.len() as u64 > limit {
                rows.iter()
                    .take(limit as usize)
                    .next_back()
                    .map(Uuid::to_string)
            } else {
                None
            };
            Ok(vec![KeyRange {
                from: after.map(str::to_owned),
                to,
            }])
        }
        .boxed()
    }

    fn purge<'a>(
        &'a self,
        tx: &'a DatabaseTransaction,
        request: &'a PurgeRequest<'a>,
    ) -> BoxFuture<'a, Result<PurgeStep, StorageError>> {
        async move {
            let query = ranged(request.scope, request.from, request.to)?;
            purge(tx, request, query).await.map_err(database_error)
        }
        .boxed()
    }

    fn replay<'a>(
        &'a self,
        _tx: &'a DatabaseTransaction,
        _part: &'a Value,
    ) -> BoxFuture<'a, Result<(), StorageError>> {
        async { Ok(()) }.boxed()
    }
}

async fn purge(
    tx: &DatabaseTransaction,
    request: &PurgeRequest<'_>,
    query: Select<scope_row::Entity>,
) -> Result<PurgeStep, DbErr> {
    let mut matched = query.limit(STEP_ROWS + 1).all(tx).await?;
    let more = matched.len() as u64 > STEP_ROWS;
    matched.truncate(STEP_ROWS as usize);
    if matched.is_empty() {
        return Ok(PurgeStep {
            done: true,
            last_key: None,
        });
    }
    // Deletion of emptied facts needs FOR UPDATE; all purges lock in event ID order.
    let facts: Vec<(Uuid, Value)> = fact::Entity::find()
        .select_only()
        .columns([fact::Column::EventId, fact::Column::Names])
        .filter(fact::Column::EventId.is_in(matched.iter().map(|row| row.event_id)))
        .order_by_asc(fact::Column::EventId)
        .lock_exclusive()
        .into_tuple()
        .all(tx)
        .await?;
    let counts = scope_counts(tx, &facts).await?;
    let mut facts: HashMap<_, _> = facts.into_iter().collect();
    let mut changed = 0;
    let (mut empty, mut surviving) = (Vec::new(), Vec::new());
    let (mut processed, mut last_key) = (0, None);
    for scope in &matched {
        if let Some(row) = facts.remove(&scope.event_id) {
            let mut names: BTreeMap<Uuid, String> = from_value(row).map_err(json_error)?;
            let ids: Vec<Uuid> = from_value(scope.name_ids.clone()).map_err(json_error)?;
            for id in ids {
                names.remove(&id);
            }
            let cost = if names.is_empty() {
                1 + counts.get(&scope.event_id).copied().unwrap_or(0) as u64
            } else {
                2
            };
            if changed + cost > MAX_STEP_ROWS && processed > 0 {
                break;
            }
            changed += cost;
            if names.is_empty() {
                empty.push(scope.event_id);
            } else {
                surviving.push((scope.event_id, names));
            }
        }
        processed += 1;
        last_key = Some(scope.event_id.to_string());
    }
    delete_moment_facts(tx, &empty).await?;
    update_surviving(tx, request.scope, &surviving).await?;
    Ok(PurgeStep {
        done: !more && processed == matched.len(),
        last_key,
    })
}

async fn scope_counts(
    tx: &DatabaseTransaction,
    facts: &[(Uuid, Value)],
) -> Result<HashMap<Uuid, i64>, DbErr> {
    Ok(scope_row::Entity::find()
        .select_only()
        .column(scope_row::Column::EventId)
        .column_as(scope_row::Column::EventId.count(), "count")
        .filter(scope_row::Column::EventId.is_in(facts.iter().map(|(id, _)| *id)))
        .group_by(scope_row::Column::EventId)
        .into_tuple::<(Uuid, i64)>()
        .all(tx)
        .await?
        .into_iter()
        .collect())
}

async fn update_surviving(
    tx: &DatabaseTransaction,
    scope: &Scope,
    rows: &[(Uuid, BTreeMap<Uuid, String>)],
) -> Result<(), DbErr> {
    // Each surviving fact writes a different JSON object, so it needs its own update.
    for (id, names) in rows {
        fact::Entity::update_many()
            .col_expr(
                fact::Column::Names,
                Expr::value(to_value(names).map_err(json_error)?),
            )
            .col_expr(
                fact::Column::UpdatedAt,
                Expr::value(Utc::now().fixed_offset()),
            )
            .filter(fact::Column::EventId.eq(*id))
            .exec(tx)
            .await?;
    }
    if !rows.is_empty() {
        scope_row::Entity::delete_many()
            .filter(scope_row::Column::ScopeKind.eq(scope.kind.as_str()))
            .filter(scope_row::Column::ScopeId.eq(scope.id))
            .filter(scope_row::Column::EventId.is_in(rows.iter().map(|(id, _)| *id)))
            .exec(tx)
            .await?;
    }
    Ok(())
}

fn ranged(
    scope: &Scope,
    after: Option<&str>,
    to: Option<&str>,
) -> Result<Select<scope_row::Entity>, StorageError> {
    let mut query = scope_row::Entity::find()
        .filter(scope_row::Column::ScopeKind.eq(scope.kind.as_str()))
        .filter(scope_row::Column::ScopeId.eq(scope.id))
        .order_by_asc(scope_row::Column::EventId);
    if let Some(after) = after {
        query = query.filter(
            scope_row::Column::EventId
                .gt(Uuid::parse_str(after).map_err(|_| StorageError::Corrupt)?),
        );
    }
    if let Some(to) = to {
        query = query.filter(
            scope_row::Column::EventId.lte(Uuid::parse_str(to).map_err(|_| StorageError::Corrupt)?),
        );
    }
    Ok(query)
}

fn database_error(error: DbErr) -> StorageError {
    StorageError::Other(error.into())
}
