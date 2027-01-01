use std::collections::BTreeSet;
use std::sync::Arc;

use futures_util::future::BoxFuture;
use lorebay_storage::{
    ErasureCause, KeyRange, PurgeFunction, PurgeRequest, PurgeStep, Scope, ScopeKind, StorageError,
};
use sea_orm::prelude::DateTimeWithTimeZone;
use sea_orm::sea_query::{CaseStatement, Expr, ExprTrait, Func, Query, SelectStatement};
use sea_orm::{
    ColumnTrait, Condition, ConnectionTrait, DatabaseTransaction, DbErr, EntityTrait, QueryFilter,
    QueryOrder, QuerySelect, Select,
};
use serde_json::Value;
use uuid::Uuid;

use crate::entity::{
    change_card as card, change_index_instance as instance, indexed_change as change,
    last_look as look, mute, seen_change as seen, seen_position as position,
};

use super::grouping::{CardKey, card_key, lock_anchors, pair, remove_empty_cards};
use super::mapping::anchor;

#[derive(Clone, Copy)]
enum Table {
    Changes,
    Look,
    Mutes,
    Positions,
    Seen,
}

struct CatchUpPurge(ScopeKind, ErasureCause, Table);

/// Removes change rows and their reader state using keys kept in the index.
pub fn catch_up_purge_functions() -> Vec<Arc<dyn PurgeFunction>> {
    [
        ScopeKind::Tenant,
        ScopeKind::Space,
        ScopeKind::Record,
        ScopeKind::File,
        ScopeKind::Version,
    ]
    .into_iter()
    .flat_map(|kind| [ErasureCause::Deletion, ErasureCause::Erasure].map(|cause| (kind, cause)))
    .chain([(ScopeKind::Account, ErasureCause::Deletion)])
    .flat_map(|(kind, cause)| {
        [
            Table::Seen,
            Table::Look,
            Table::Mutes,
            Table::Changes,
            Table::Positions,
        ]
        .into_iter()
        .filter(move |table| match table {
            Table::Seen => true,
            Table::Look | Table::Mutes => kind != ScopeKind::Version,
            Table::Positions => matches!(
                kind,
                ScopeKind::Tenant | ScopeKind::Space | ScopeKind::Account
            ),
            Table::Changes => kind != ScopeKind::Account,
        })
        .map(move |table| Arc::new(CatchUpPurge(kind, cause, table)) as Arc<dyn PurgeFunction>)
    })
    .collect()
}

impl PurgeFunction for CatchUpPurge {
    fn name(&self) -> &'static str {
        // Storage completes all claims for a function before moving to the next name.
        match self.2 {
            Table::Seen => "catch_up.1_seen",
            Table::Look => "catch_up.2_look",
            Table::Mutes => "catch_up.2_mutes",
            Table::Changes => "catch_up.3_changes",
            Table::Positions => "catch_up.4_positions",
        }
    }
    fn scope_kind(&self) -> ScopeKind {
        self.0
    }
    fn cause(&self) -> ErasureCause {
        self.1
    }

    fn split<'a>(
        &'a self,
        tx: &'a DatabaseTransaction,
        scope: &'a Scope,
        after: Option<&'a str>,
        limit: u64,
    ) -> BoxFuture<'a, Result<Vec<KeyRange>, StorageError>> {
        Box::pin(async move { split(tx, scope, self.2, after, limit).await })
    }

    fn purge<'a>(
        &'a self,
        tx: &'a DatabaseTransaction,
        request: &'a PurgeRequest<'a>,
    ) -> BoxFuture<'a, Result<PurgeStep, StorageError>> {
        Box::pin(async move {
            let removed = match self.2 {
                Table::Seen => remove_marks(tx, seen_marks(request.scope), request).await?,
                Table::Look => remove_marks(tx, last_looks(request.scope), request).await?,
                Table::Mutes => remove_marks(tx, mute_marks(request.scope), request).await?,
                Table::Changes => remove_changes(tx, request).await?,
                Table::Positions => remove_marks(tx, positions(request.scope), request).await?,
            };
            Ok(PurgeStep::builder()
                .done(removed.is_none())
                .last_key(removed)
                .build())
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

async fn split(
    tx: &DatabaseTransaction,
    scope: &Scope,
    table: Table,
    after: Option<&str>,
    limit: u64,
) -> Result<Vec<KeyRange>, StorageError> {
    let extra = limit.saturating_sub(1);
    let bounds = match table {
        Table::Seen => seen_marks(scope).boundary(tx, after, extra).await?,
        Table::Look => last_looks(scope).boundary(tx, after, extra).await?,
        Table::Mutes => mute_marks(scope).boundary(tx, after, extra).await?,
        Table::Positions => positions(scope).boundary(tx, after, extra).await?,
        Table::Changes => changes_in_range(scope, after, None)?
            .offset(extra)
            .limit(2)
            .select_only()
            .columns([change::Column::InstanceNumber, change::Column::ChangeId])
            .into_tuple::<CardKey>()
            .all(tx)
            .await
            .map_err(anyhow::Error::from)?
            .into_iter()
            .map(change_cursor)
            .collect(),
    };
    if bounds.len() < 2 && after.is_none() {
        return Ok(Vec::new());
    }
    Ok(vec![KeyRange {
        from: after.map(str::to_owned),
        to: (bounds.len() == 2).then(|| bounds[0].clone()),
    }])
}

struct Marks<E: EntityTrait> {
    columns: [E::Column; 3],
    filter: Condition,
}

fn seen_marks(scope: &Scope) -> Marks<seen::Entity> {
    use seen::Column as S;
    let (filter, columns) = match scope.kind {
        ScopeKind::Account => (
            S::AccountId.eq(scope.id),
            [S::TenantId, S::PersonId, S::ChangeId],
        ),
        ScopeKind::Tenant => (
            S::TenantId.eq(scope.id),
            [S::TenantId, S::PersonId, S::ChangeId],
        ),
        ScopeKind::Space => (
            S::SpaceId.eq(scope.id),
            [S::ChangeId, S::TenantId, S::PersonId],
        ),
        _ => (
            S::ChangeId.in_subquery(
                Query::select()
                    .from(change::Entity)
                    .column(change::Column::ChangeId)
                    .cond_where(change_scope(scope))
                    .to_owned(),
            ),
            [S::ChangeId, S::TenantId, S::PersonId],
        ),
    };
    Marks {
        columns,
        filter: filter.into(),
    }
}

fn last_looks(scope: &Scope) -> Marks<look::Entity> {
    use look::Column as L;
    let (filter, columns) = match scope.kind {
        ScopeKind::Account => (
            L::AccountId.eq(scope.id).into(),
            [L::TenantId, L::PersonId, L::ObjectId],
        ),
        ScopeKind::Tenant => (
            L::TenantId.eq(scope.id).into(),
            [L::TenantId, L::PersonId, L::ObjectId],
        ),
        ScopeKind::Space => (
            L::SpaceId.eq(scope.id).into(),
            [L::ObjectId, L::TenantId, L::PersonId],
        ),
        _ => (
            Condition::any()
                .add(L::ObjectId.eq(scope.id))
                .add(L::OutermostId.eq(scope.id)),
            [L::ObjectId, L::TenantId, L::PersonId],
        ),
    };
    Marks { columns, filter }
}

fn positions(scope: &Scope) -> Marks<position::Entity> {
    use position::Column as P;
    let column = match scope.kind {
        ScopeKind::Account => P::AccountId,
        ScopeKind::Space => P::SpaceId,
        _ => P::TenantId,
    };
    Marks {
        columns: [P::TenantId, P::PositionId, P::Id],
        filter: column.eq(scope.id).into(),
    }
}

fn mute_marks(scope: &Scope) -> Marks<mute::Entity> {
    use mute::Column as M;
    let filter = match scope.kind {
        ScopeKind::Account => M::AccountId.eq(scope.id).into(),
        ScopeKind::Tenant => M::TenantId.eq(scope.id).into(),
        ScopeKind::Space => M::SpaceId.eq(scope.id).into(),
        _ => Condition::any()
            .add(M::AgentId.eq(scope.id))
            .add(M::GoalId.eq(scope.id)),
    };
    Marks {
        columns: [M::TenantId, M::PersonId, M::Id],
        filter,
    }
}

fn change_scope(scope: &Scope) -> Condition {
    use change::Column as C;
    let condition = match scope.kind {
        ScopeKind::Tenant => Condition::all().add(C::TenantId.eq(scope.id)),
        ScopeKind::Space => Condition::all().add(C::SpaceId.eq(scope.id)),
        ScopeKind::Version => Condition::all().add(C::VersionId.eq(scope.id)),
        _ => Condition::any()
            .add(C::RecordId.eq(scope.id))
            .add(C::OutermostId.eq(scope.id)),
    };
    Condition::all().add(condition).add(
        C::InstanceNumber.in_subquery(
            Query::select()
                .column(instance::Column::Number)
                .from(instance::Entity)
                .to_owned(),
        ),
    )
}

type MarkKey = (Uuid, Uuid, Uuid);

impl<E: EntityTrait> Marks<E> {
    fn key(&self) -> Expr {
        Expr::tuple(self.columns.map(Expr::col))
    }

    fn ranged(&self, from: Option<&str>, to: Option<&str>) -> Result<Select<E>, StorageError> {
        let [first, second, third] = self.columns;
        let query = E::find()
            .select_only()
            .columns(self.columns)
            .filter(self.filter.clone())
            .order_by_asc(first)
            .order_by_asc(second)
            .order_by_asc(third);
        range(query, self.key(), from, to, |cursor| {
            parse_mark(cursor).map(mark_values)
        })
    }

    async fn boundary(
        &self,
        tx: &DatabaseTransaction,
        after: Option<&str>,
        offset: u64,
    ) -> Result<Vec<String>, StorageError> {
        Ok(self
            .ranged(after, None)?
            .offset(offset)
            .limit(2)
            .into_tuple::<MarkKey>()
            .all(tx)
            .await
            .map_err(anyhow::Error::from)?
            .into_iter()
            .map(mark_cursor)
            .collect())
    }
}

fn mark_values((first, second, third): MarkKey) -> Expr {
    Expr::tuple([first, second, third].map(Expr::val))
}

fn mark_cursor((first, second, third): MarkKey) -> String {
    format!("{first}:{second}:{third}")
}

fn range<E: EntityTrait>(
    mut query: Select<E>,
    key: Expr,
    from: Option<&str>,
    to: Option<&str>,
    parse: impl Fn(&str) -> Result<Expr, StorageError>,
) -> Result<Select<E>, StorageError> {
    if let Some(from) = from {
        query = query.filter(key.clone().gt(parse(from)?));
    }
    if let Some(to) = to {
        query = query.filter(key.lte(parse(to)?));
    }
    Ok(query)
}

async fn remove_marks<E: EntityTrait>(
    tx: &DatabaseTransaction,
    marks: Marks<E>,
    request: &PurgeRequest<'_>,
) -> Result<Option<String>, StorageError> {
    let rows = marks
        .ranged(request.from, request.to)?
        .limit(request.step_rows)
        .into_tuple::<MarkKey>()
        .all(tx)
        .await
        .map_err(anyhow::Error::from)?;
    let Some(&last) = rows.last() else {
        return Ok(None);
    };
    E::delete_many()
        .filter(marks.key().is_in(rows.into_iter().map(mark_values)))
        .exec(tx)
        .await
        .map_err(anyhow::Error::from)?;
    Ok(Some(mark_cursor(last)))
}

fn parse_mark(cursor: &str) -> Result<(Uuid, Uuid, Uuid), StorageError> {
    let mut ids = cursor
        .split(':')
        .map(|value| value.parse::<Uuid>().map_err(|_| StorageError::Corrupt));
    Ok((
        ids.next().ok_or(StorageError::Corrupt)??,
        ids.next().ok_or(StorageError::Corrupt)??,
        ids.next().ok_or(StorageError::Corrupt)??,
    ))
}

fn change_key() -> Expr {
    use change::Column as C;
    Expr::tuple([C::InstanceNumber, C::ChangeId].map(Expr::col))
}

fn changes_in_range(
    scope: &Scope,
    from: Option<&str>,
    to: Option<&str>,
) -> Result<Select<change::Entity>, StorageError> {
    use change::Column as C;
    let query = change::Entity::find()
        .filter(change_scope(scope))
        .order_by_asc(C::InstanceNumber)
        .order_by_asc(C::ChangeId);
    range(query, change_key(), from, to, |cursor| {
        let (instance, id) = cursor.split_once(':').ok_or(StorageError::Corrupt)?;
        Ok(pair((
            instance.parse().map_err(|_| StorageError::Corrupt)?,
            id.parse().map_err(|_| StorageError::Corrupt)?,
        )))
    })
}

fn change_cursor((instance, change): CardKey) -> String {
    format!("{instance:020}:{change}")
}

async fn remove_changes(
    tx: &DatabaseTransaction,
    request: &PurgeRequest<'_>,
) -> Result<Option<String>, StorageError> {
    let rows = changes_in_range(request.scope, request.from, request.to)?
        .limit(request.step_rows)
        .all(tx)
        .await
        .map_err(anyhow::Error::from)?;
    let Some(last) = rows.last() else {
        return Ok(None);
    };
    lock_anchors(tx, rows.iter().map(anchor))
        .await
        .map_err(anyhow::Error::from)?;
    change::Entity::delete_many()
        .filter(
            change_key().is_in(
                rows.iter()
                    .map(|row| pair((row.instance_number, row.change_id))),
            ),
        )
        .exec(tx)
        .await
        .map_err(anyhow::Error::from)?;
    narrow_cards(
        tx,
        rows.iter()
            .map(|row| (row.instance_number, row.card_id))
            .collect(),
    )
    .await
    .map_err(anyhow::Error::from)?;
    Ok(Some(change_cursor((last.instance_number, last.change_id))))
}

async fn narrow_cards(tx: &DatabaseTransaction, affected: BTreeSet<CardKey>) -> Result<(), DbErr> {
    let cards = card::Entity::find()
        .filter(card_key().is_in(affected.iter().copied().map(pair)))
        .all(tx)
        .await?;
    let mut survivors: BTreeSet<_> = cards
        .iter()
        .map(|card| (card.instance_number, card.merged_into.unwrap_or(card.id)))
        .collect();
    if survivors.is_empty() {
        return Ok(());
    }
    let mut spans = Vec::new();
    for row in tx.query_all(&remaining_spans(&survivors)).await? {
        let key = (row.try_get_by_index(0)?, row.try_get_by_index(1)?);
        survivors.remove(&key);
        spans.push((key, row.try_get_by_index(2)?, row.try_get_by_index(3)?));
    }
    save_spans(tx, &spans).await?;
    let aliases = cards
        .into_iter()
        .filter(|card| card.merged_into.is_some())
        .map(|card| (card.instance_number, card.id));
    remove_empty_cards(tx, survivors.into_iter().chain(aliases).collect()).await
}

fn remaining_spans(cards: &BTreeSet<CardKey>) -> SelectStatement {
    use card::Column as C;
    use change::Column as I;
    let instance = || Expr::col((card::Entity, C::InstanceNumber));
    let live = || {
        Func::coalesce([
            Expr::col((card::Entity, C::MergedInto)),
            Expr::col((card::Entity, C::Id)),
        ])
    };
    let names = |column| Expr::tuple([instance(), Expr::col((card::Entity, column))]);
    let keys = || cards.iter().copied().map(pair);
    let targeted = Condition::any()
        .add(names(C::Id).is_in(keys()))
        .add(names(C::MergedInto).is_in(keys()));
    Query::select()
        .expr(instance())
        .expr(live())
        .expr(Func::min(Expr::col(I::EventTime)))
        .expr(Func::max(Expr::col(I::EventTime)))
        .from(card::Entity)
        .inner_join(
            change::Entity,
            Condition::all()
                .add(instance().eq(Expr::col((change::Entity, I::InstanceNumber))))
                .add(Expr::col((card::Entity, C::Id)).eq(Expr::col(I::CardId))),
        )
        .cond_where(targeted)
        .add_group_by([instance(), live().into()])
        .to_owned()
}

async fn save_spans(
    tx: &DatabaseTransaction,
    spans: &[(CardKey, DateTimeWithTimeZone, DateTimeWithTimeZone)],
) -> Result<(), DbErr> {
    use card::Column as C;
    // The full statement binds eight values per survivor, below SQLite's parameter budget.
    for batch in spans.chunks(100) {
        let (mut first, mut last) = (CaseStatement::new(), CaseStatement::new());
        for &(key, first_at, last_at) in batch {
            first = first.case(card_key().eq(pair(key)), Expr::val(first_at));
            last = last.case(card_key().eq(pair(key)), Expr::val(last_at));
        }
        card::Entity::update_many()
            .filter(card_key().is_in(batch.iter().map(|(key, _, _)| pair(*key))))
            .col_expr(C::FirstAt, first.into())
            .col_expr(C::LastAt, last.into())
            .exec(tx)
            .await?;
    }
    Ok(())
}
