use std::num::NonZeroU32;
use std::sync::Arc;

use chrono::Utc;
use futures_util::future::BoxFuture;
use lorebay_storage::{
    ErasureCause, KeyRange, PurgeFunction, PurgeRequest, PurgeStep, Scope, ScopeKind, StorageError,
};
use sea_orm::sea_query::{Alias, DeleteStatement, Expr, ExprTrait, LockType, Query, SimpleExpr};
use sea_orm::{
    ColumnTrait, Condition, ConnectionTrait, DatabaseTransaction, EntityTrait, QueryFilter,
    QueryOrder, QuerySelect,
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
pub fn home_purge_functions(batch_rows: NonZeroU32) -> Vec<Arc<dyn PurgeFunction>> {
    let batch = u64::from(batch_rows.get());
    [ErasureCause::Deletion, ErasureCause::Erasure]
        .into_iter()
        .flat_map(|cause| {
            [ScopeKind::Tenant, ScopeKind::Space, ScopeKind::Record].map(|kind| (kind, cause))
        })
        .chain([(ScopeKind::Account, ErasureCause::Deletion)])
        .map(|(kind, cause)| Arc::new(HomePurge(kind, cause, batch)) as Arc<dyn PurgeFunction>)
        .collect()
}

struct HomePurge(ScopeKind, ErasureCause, u64);

/// Rows that name a space or record, as one step of its purge.
#[derive(Clone, Copy)]
enum Naming {
    AddedFromSpace,
    FilteredOnSpace,
    PinsOfRecord,
    PinsOfSpace,
}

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
            let naming: &[Naming] = match kind {
                ScopeKind::Space => &[
                    Naming::PinsOfSpace,
                    Naming::AddedFromSpace,
                    Naming::FilteredOnSpace,
                ],
                ScopeKind::Record => &[Naming::PinsOfRecord],
                _ => &[],
            };
            let last_key = if naming.is_empty() {
                let remove = |step, limit| async move {
                    let delete = batch(kind, id, step, limit)?;
                    let deleted = tx.execute(&delete).await.map_err(anyhow::Error::from)?;
                    Ok(deleted.rows_affected())
                };
                remove_next_batch(request.from, 4, remove).await?
            } else {
                remove_naming(tx, id, naming, request.from, self.2).await?
            };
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

/// Takes one page of rows past `cursor`, and returns where to resume.
async fn remove_naming(
    tx: &DatabaseTransaction,
    scope: Uuid,
    steps: &[Naming],
    cursor: Option<&str>,
    batch: u64,
) -> Result<Option<String>, StorageError> {
    let (start, mut after) = cursor.map(parse_cursor).transpose()?.unwrap_or((0, None));
    for (step, naming) in steps.iter().enumerate().skip(start) {
        let page = naming.page(tx, scope, after.take(), batch).await?;
        let Some(&(last, _)) = page.last() else {
            continue;
        };
        remove_page(tx, scope, *naming, &page).await?;
        if page.len() as u64 == batch {
            return Ok(Some(format!("{step:02}:{last}")));
        }
        let next = step + 1;
        return Ok((next < steps.len()).then(|| format!("{next:02}")));
    }
    Ok(None)
}

fn parse_cursor(cursor: &str) -> Result<(usize, Option<Uuid>), StorageError> {
    let (step, after) = match cursor.split_once(':') {
        Some((step, after)) => (step, Some(after)),
        None => (cursor, None),
    };
    let after = after.map(Uuid::parse_str).transpose();
    Ok((
        step.parse().map_err(|_| StorageError::Corrupt)?,
        after.map_err(|_| StorageError::Corrupt)?,
    ))
}

/// Locks the page's Homes, changes what still names the scope and raises the revision of
/// each Home that changed, so that an open editor's save answers `home.layout_changed`.
async fn remove_page(
    tx: &DatabaseTransaction,
    scope: Uuid,
    naming: Naming,
    page: &[(Uuid, Uuid)],
) -> Result<(), StorageError> {
    // Ascending IDs, so that two purges sharing Homes can't deadlock.
    home::Entity::find()
        .select_only()
        .column(home::Column::Id)
        .filter(home::Column::Id.is_in(page.iter().map(|&(_, home)| home)))
        .order_by_asc(home::Column::Id)
        .lock(LockType::NoKeyUpdate)
        .into_tuple::<Uuid>()
        .all(tx)
        .await
        .map_err(anyhow::Error::from)?;
    let ids = page.iter().map(|&(row, _)| row);
    let changed = match naming {
        Naming::AddedFromSpace => {
            let filter = widget::Column::Id
                .is_in(ids)
                .and(widget::Column::FromSpace.eq(scope));
            let homes = homes_of(tx, widget::Entity, widget::Column::HomeId, &filter).await?;
            widget::Entity::delete_many()
                .filter(filter)
                .exec(tx)
                .await
                .map_err(anyhow::Error::from)?;
            homes
        }
        Naming::FilteredOnSpace => strip_space(tx, scope, ids.collect()).await?,
        Naming::PinsOfRecord | Naming::PinsOfSpace => {
            let filter = pin::Column::Id.is_in(ids).and(naming.pins(scope));
            let homes = homes_of(tx, pin::Entity, pin::Column::HomeId, &filter).await?;
            pin::Entity::delete_many()
                .filter(filter)
                .exec(tx)
                .await
                .map_err(anyhow::Error::from)?;
            homes
        }
    };
    raise_revisions(tx, changed).await
}

async fn homes_of<E: EntityTrait>(
    tx: &DatabaseTransaction,
    entity: E,
    home: E::Column,
    filter: &SimpleExpr,
) -> Result<Vec<Uuid>, StorageError> {
    let query = Query::select()
        .column(home)
        .from(entity)
        .and_where(filter.clone())
        .to_owned();
    let rows = tx.query_all(&query).await.map_err(anyhow::Error::from)?;
    Ok(rows
        .iter()
        .map(|row| row.try_get_by_index(0))
        .collect::<Result<_, _>>()
        .map_err(anyhow::Error::from)?)
}

/// Removes the widgets filtered to the space alone, and the space from the rest.
async fn strip_space(
    tx: &DatabaseTransaction,
    space: Uuid,
    ids: Vec<Uuid>,
) -> Result<Vec<Uuid>, StorageError> {
    let rows = widget::Entity::find()
        .filter(widget::Column::Id.is_in(ids))
        .all(tx)
        .await
        .map_err(anyhow::Error::from)?;
    let name = space.to_string();
    let (mut removed, mut changed) = (Vec::new(), Vec::new());
    // Another filter may hold the same text.
    for row in rows.into_iter().filter(|row| names(row, &name)) {
        changed.push(row.home_id);
        match without_space(&row, &name)? {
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
    Ok(changed)
}

async fn raise_revisions(tx: &DatabaseTransaction, homes: Vec<Uuid>) -> Result<(), StorageError> {
    if homes.is_empty() {
        return Ok(());
    }
    let update = Query::update()
        .table(home::Entity)
        .value(
            home::Column::Revision,
            Expr::col(home::Column::Revision).add(1),
        )
        .value(home::Column::UpdatedAt, Utc::now().fixed_offset())
        .and_where(home::Column::Id.is_in(homes))
        .to_owned();
    tx.execute(&update).await.map_err(anyhow::Error::from)?;
    Ok(())
}

impl Naming {
    fn pins(self, scope: Uuid) -> SimpleExpr {
        match self {
            Self::PinsOfRecord => pin::Column::OuterId.eq(scope),
            _ => pin::Column::SpaceId.eq(scope),
        }
    }

    /// Up to `batch` rows past `after` by primary key, each with its Home.
    async fn page(
        self,
        tx: &DatabaseTransaction,
        scope: Uuid,
        after: Option<Uuid>,
        batch: u64,
    ) -> Result<Vec<(Uuid, Uuid)>, StorageError> {
        let widgets = |filter: SimpleExpr| {
            widget::Entity::find()
                .select_only()
                .columns([widget::Column::Id, widget::Column::HomeId])
                .filter(
                    Condition::all()
                        .add(filter)
                        .add_option(after.map(|after| widget::Column::Id.gt(after))),
                )
                .order_by_asc(widget::Column::Id)
                .limit(batch)
                .into_tuple()
                .all(tx)
        };
        let rows = match self {
            Self::AddedFromSpace => widgets(widget::Column::FromSpace.eq(scope)).await,
            Self::FilteredOnSpace => widgets(mentions(scope)).await,
            Self::PinsOfRecord | Self::PinsOfSpace => {
                pin::Entity::find()
                    .select_only()
                    .columns([pin::Column::Id, pin::Column::HomeId])
                    .filter(
                        Condition::all()
                            .add(self.pins(scope))
                            .add_option(after.map(|after| pin::Column::Id.gt(after))),
                    )
                    .order_by_asc(pin::Column::Id)
                    .limit(batch)
                    .into_tuple()
                    .all(tx)
                    .await
            }
        };
        Ok(rows.map_err(anyhow::Error::from)?)
    }
}

/// Widgets of the space's org whose filters hold its ID.
fn mentions(space: Uuid) -> SimpleExpr {
    let tenant = Query::select()
        .column(space_row::Column::TenantId)
        .from(space_row::Entity)
        .and_where(space_row::Column::Id.eq(space))
        .to_owned();
    widget::Column::TenantId.in_subquery(tenant).and(
        Expr::col(widget::Column::Filters)
            .cast_as(Alias::new("text"))
            .like(format!("%{space}%")),
    )
}

/// The widget's filters without the space, or `None` where no space is left.
fn without_space(row: &widget::Model, space: &str) -> Result<Option<Value>, StorageError> {
    let mut filters: HomeFilters =
        serde_json::from_value(row.filters.clone()).map_err(anyhow::Error::from)?;
    if let Some(spaces) = filters.get_mut("spaces") {
        spaces.retain(|value| value != space);
        // An empty filter would widen the widget to every space.
        if spaces.is_empty() {
            return Ok(None);
        }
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
