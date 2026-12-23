use std::sync::Arc;

use chrono::Utc;
use futures_util::future::BoxFuture;
use lorebay_storage::{
    ErasureCause, KeyRange, PurgeFunction, PurgeRequest, PurgeStep, Scope, ScopeKind, StorageError,
};
use sea_orm::sea_query::{
    Alias, DeleteStatement, Expr, ExprTrait, Query, SelectStatement, SimpleExpr,
};
use sea_orm::{
    ColumnTrait, Condition, ConnectionTrait, DatabaseTransaction, EntityTrait, QueryFilter,
};
use serde_json::Value;
use uuid::Uuid;

use super::HomeFilters;
use crate::domain::space_rows_purge::{delete_batch, remove_next_batch};
use crate::entity::{
    home_open as open, home_pin as pin, home_state as home, home_widget as widget,
    space as space_row,
};

/// Registers the purge of Home rows naming a deleted or erased namespace, space, record or account.
pub fn home_purge_functions() -> Vec<Arc<dyn PurgeFunction>> {
    [ErasureCause::Deletion, ErasureCause::Erasure]
        .into_iter()
        .flat_map(|cause| {
            [ScopeKind::Tenant, ScopeKind::Space, ScopeKind::Record].map(|kind| (kind, cause))
        })
        .chain([(ScopeKind::Account, ErasureCause::Deletion)])
        .map(|(kind, cause)| Arc::new(HomePurge(kind, cause)) as Arc<dyn PurgeFunction>)
        .collect()
}

struct HomePurge(ScopeKind, ErasureCause);

impl PurgeFunction for HomePurge {
    // Sorts before the space and tenant row purges, which remove rows these point at.
    fn name(&self) -> &'static str {
        "core.home"
    }

    fn scope_kind(&self) -> ScopeKind {
        self.0
    }

    fn cause(&self) -> ErasureCause {
        self.1
    }

    fn split<'a>(
        &'a self,
        _tx: &'a DatabaseTransaction,
        _scope: &'a Scope,
        _after: Option<&'a str>,
        _limit: u64,
    ) -> BoxFuture<'a, Result<Vec<KeyRange>, StorageError>> {
        Box::pin(async { Ok(Vec::new()) })
    }

    fn purge<'a>(
        &'a self,
        tx: &'a DatabaseTransaction,
        request: &'a PurgeRequest<'a>,
    ) -> BoxFuture<'a, Result<PurgeStep, StorageError>> {
        Box::pin(async move {
            if request.scope.kind != self.0 || request.to.is_some() {
                return Err(StorageError::Corrupt);
            }
            let (kind, id) = (request.scope.kind, request.scope.id);
            let steps = match kind {
                ScopeKind::Tenant | ScopeKind::Account => 4,
                ScopeKind::Space => 2,
                _ => 1,
            };
            let remove = |step, limit| async move {
                match (kind, step) {
                    (ScopeKind::Space, 0) => {
                        remove_pins(tx, pin::Column::SpaceId.eq(id), limit).await
                    }
                    (ScopeKind::Space, 1) => remove_space_from_widgets(tx, id, limit).await,
                    (ScopeKind::Record, 0) => {
                        remove_pins(tx, pin::Column::OuterId.eq(id), limit).await
                    }
                    _ => {
                        let delete = batch(kind, id, step, limit)?;
                        let deleted = tx.execute(&delete).await.map_err(anyhow::Error::from)?;
                        Ok(deleted.rows_affected())
                    }
                }
            };
            let last_key = remove_next_batch(request.from, steps, remove).await?;
            Ok(PurgeStep {
                done: last_key.is_none(),
                last_key,
            })
        })
    }

    fn replay<'a>(
        &'a self,
        _tx: &'a DatabaseTransaction,
        _part: &'a Value,
    ) -> BoxFuture<'a, Result<(), StorageError>> {
        Box::pin(async { Ok(()) })
    }
}

// The tenant lets the child indexes, which lead with it, serve an account's purge.
fn of_account(tenant: impl ColumnTrait, home: impl ColumnTrait, account: Uuid) -> SimpleExpr {
    let homes = Query::select()
        .columns([home::Column::TenantId, home::Column::Id])
        .from(home::Entity)
        .and_where(home::Column::AccountId.eq(account))
        .to_owned();
    Expr::tuple([Expr::col(tenant), Expr::col(home)]).in_subquery(homes)
}

// An open editor's save then answers `home.layout_changed`; the update also locks each Home
// against its person's writes.
async fn raise_revisions(
    tx: &DatabaseTransaction,
    homes: SelectStatement,
) -> Result<(), StorageError> {
    let update = Query::update()
        .table(home::Entity)
        .value(
            home::Column::Revision,
            Expr::col(home::Column::Revision).add(1),
        )
        .value(home::Column::UpdatedAt, Utc::now().fixed_offset())
        .and_where(home::Column::Id.in_subquery(homes))
        .to_owned();
    tx.execute(&update).await.map_err(anyhow::Error::from)?;
    Ok(())
}

async fn remove_pins(
    tx: &DatabaseTransaction,
    filter: SimpleExpr,
    limit: u64,
) -> Result<u64, StorageError> {
    let homes = Query::select()
        .column(pin::Column::HomeId)
        .from(pin::Entity)
        .and_where(filter.clone())
        .to_owned();
    raise_revisions(tx, homes).await?;
    let delete = delete_batch(pin::Entity, filter, limit);
    let deleted = tx.execute(&delete).await.map_err(anyhow::Error::from)?;
    Ok(deleted.rows_affected())
}

/// Removes the widgets added from the space or filtered to it alone, and the space from the rest.
async fn remove_space_from_widgets(
    tx: &DatabaseTransaction,
    space: Uuid,
    limit: u64,
) -> Result<u64, StorageError> {
    let ids = widgets_naming(tx, space, limit).await?;
    if ids.is_empty() {
        return Ok(0);
    }
    let homes = Query::select()
        .column(widget::Column::HomeId)
        .from(widget::Entity)
        .and_where(widget::Column::Id.is_in(ids.iter().copied()))
        .to_owned();
    raise_revisions(tx, homes).await?;
    // Read again under the Homes' locks.
    let rows = widget::Entity::find()
        .filter(widget::Column::Id.is_in(ids))
        .all(tx)
        .await
        .map_err(anyhow::Error::from)?;
    let count = rows.len() as u64;
    let mut removed = Vec::new();
    for row in rows {
        match without_space(&row, space)? {
            // Each widget keeps its own other values, so no one update covers the batch.
            Some(filters) => {
                widget::Entity::update_many()
                    .col_expr(widget::Column::Filters, Expr::value(filters))
                    .filter(widget::Column::Id.eq(row.id))
                    .exec(tx)
                    .await
                    .map_err(anyhow::Error::from)?;
            }
            None => removed.push(row.id),
        }
    }
    widget::Entity::delete_many()
        .filter(widget::Column::Id.is_in(removed))
        .exec(tx)
        .await
        .map_err(anyhow::Error::from)?;
    Ok(count)
}

/// Up to `limit` widgets added from the space or filtering on it.
async fn widgets_naming(
    tx: &DatabaseTransaction,
    space: Uuid,
    limit: u64,
) -> Result<Vec<Uuid>, StorageError> {
    let tenant = Query::select()
        .column(space_row::Column::TenantId)
        .from(space_row::Entity)
        .and_where(space_row::Column::Id.eq(space))
        .to_owned();
    let mentioned = Condition::any()
        .add(widget::Column::FromSpace.eq(space))
        .add(
            Condition::all()
                .add(widget::Column::TenantId.in_subquery(tenant))
                .add(
                    Expr::col(widget::Column::Filters)
                        .cast_as(Alias::new("text"))
                        .like(format!("%{space}%")),
                ),
        );
    let name = space.to_string();
    let rows = widget::Entity::find()
        .filter(mentioned)
        .all(tx)
        .await
        .map_err(anyhow::Error::from)?;
    // Another filter may hold the same text, so only rows this step changes count.
    Ok(rows
        .into_iter()
        .filter(|row| row.from_space == Some(space) || names(row, &name))
        .take(usize::try_from(limit).map_err(anyhow::Error::from)?)
        .map(|row| row.id)
        .collect())
}

/// The widget's filters without the space, or `None` where the widget goes with it.
fn without_space(row: &widget::Model, space: Uuid) -> Result<Option<Value>, StorageError> {
    let mut filters: HomeFilters =
        serde_json::from_value(row.filters.clone()).map_err(anyhow::Error::from)?;
    if let Some(spaces) = filters.get_mut("spaces") {
        spaces.retain(|value| *value != space.to_string());
        // An empty filter would widen the widget to every space.
        if spaces.is_empty() {
            return Ok(None);
        }
    }
    if row.from_space == Some(space) {
        return Ok(None);
    }
    Ok(Some(
        serde_json::to_value(filters).map_err(anyhow::Error::from)?,
    ))
}

fn names(row: &widget::Model, space: &str) -> bool {
    row.filters["spaces"]
        .as_array()
        .is_some_and(|spaces| spaces.iter().any(|value| value == space))
}

/// One batch of a scope's rows, children first; the purge cursor persists the step numbers.
fn batch(
    kind: ScopeKind,
    id: Uuid,
    step: usize,
    limit: u64,
) -> Result<DeleteStatement, StorageError> {
    Ok(match (kind, step) {
        (ScopeKind::Tenant, 0) => delete_batch(open::Entity, open::Column::TenantId.eq(id), limit),
        (ScopeKind::Tenant, 1) => delete_batch(pin::Entity, pin::Column::TenantId.eq(id), limit),
        (ScopeKind::Tenant, 2) => {
            delete_batch(widget::Entity, widget::Column::TenantId.eq(id), limit)
        }
        (ScopeKind::Tenant, 3) => delete_batch(home::Entity, home::Column::TenantId.eq(id), limit),
        (ScopeKind::Account, 0) => delete_batch(
            open::Entity,
            of_account(open::Column::TenantId, open::Column::HomeId, id),
            limit,
        ),
        (ScopeKind::Account, 1) => delete_batch(
            pin::Entity,
            of_account(pin::Column::TenantId, pin::Column::HomeId, id),
            limit,
        ),
        (ScopeKind::Account, 2) => delete_batch(
            widget::Entity,
            of_account(widget::Column::TenantId, widget::Column::HomeId, id),
            limit,
        ),
        (ScopeKind::Account, 3) => {
            delete_batch(home::Entity, home::Column::AccountId.eq(id), limit)
        }
        _ => return Err(StorageError::Corrupt),
    })
}
