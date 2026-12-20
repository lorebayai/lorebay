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
    QueryOrder, QuerySelect,
};
use serde_json::Value;
use uuid::Uuid;

use crate::entity::{
    change_card as card, change_index_instance as instance, indexed_change as change,
    last_look as look, seen_change as seen,
};

use super::grouping::lock_anchors;
use super::mapping::anchor;

const STEP_ROWS: u64 = 250;

struct CatchUpPurge(ScopeKind, ErasureCause);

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
    .map(|(kind, cause)| Arc::new(CatchUpPurge(kind, cause)) as Arc<dyn PurgeFunction>)
    .collect()
}

impl PurgeFunction for CatchUpPurge {
    fn name(&self) -> &'static str {
        "catch_up.rows"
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
        // A split must not let the change phase erase the keys still needed by the seen phase.
        Box::pin(async { Ok(Vec::new()) })
    }

    fn purge<'a>(
        &'a self,
        tx: &'a DatabaseTransaction,
        request: &'a PurgeRequest<'a>,
    ) -> BoxFuture<'a, Result<PurgeStep, StorageError>> {
        Box::pin(async move { purge(tx, request.scope, request.from).await })
    }

    fn replay<'a>(
        &'a self,
        _tx: &'a DatabaseTransaction,
        _part: &'a Value,
    ) -> BoxFuture<'a, Result<(), StorageError>> {
        Box::pin(async { Ok(()) })
    }
}

async fn purge(
    tx: &DatabaseTransaction,
    scope: &Scope,
    after: Option<&str>,
) -> Result<PurgeStep, StorageError> {
    use look::Column as L;
    use seen::Column as S;
    let (phase, key) = after
        .and_then(|cursor| cursor.split_once(':'))
        .unwrap_or(("1", ""));
    if phase == "1" {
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
        if let Some(key) = remove_marks::<seen::Entity>(tx, columns, filter.into(), key).await? {
            return Ok(step(Some(format!("1:{key}"))));
        }
    }
    if phase <= "2" && scope.kind != ScopeKind::Version {
        let filter = match scope.kind {
            ScopeKind::Account => Condition::all().add(L::AccountId.eq(scope.id)),
            ScopeKind::Tenant => Condition::all().add(L::TenantId.eq(scope.id)),
            ScopeKind::Space => Condition::all().add(L::SpaceId.eq(scope.id)),
            _ => Condition::any()
                .add(L::ObjectId.eq(scope.id))
                .add(L::OutermostId.eq(scope.id)),
        };
        let cursor = if phase == "2" { key } else { "" };
        let columns = if matches!(scope.kind, ScopeKind::Tenant | ScopeKind::Account) {
            [L::TenantId, L::PersonId, L::ObjectId]
        } else {
            [L::ObjectId, L::TenantId, L::PersonId]
        };
        if let Some(key) = remove_marks::<look::Entity>(tx, columns, filter, cursor).await? {
            return Ok(step(Some(format!("2:{key}"))));
        }
    }
    if scope.kind == ScopeKind::Account {
        return Ok(step(None));
    }
    let removed = remove_changes(tx, scope, if phase == "3" { key } else { "" }).await?;
    Ok(step(removed))
}

fn step(key: Option<String>) -> PurgeStep {
    PurgeStep::builder()
        .done(key.is_none())
        .last_key(key)
        .build()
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

async fn remove_marks<E: EntityTrait>(
    tx: &DatabaseTransaction,
    [key, tenant, person]: [E::Column; 3],
    filter: Condition,
    cursor: &str,
) -> Result<Option<String>, StorageError> {
    let columns = || Expr::tuple([key, tenant, person].map(Expr::col));
    let mut query = E::find()
        .select_only()
        .columns([key, tenant, person])
        .filter(filter);
    if !cursor.is_empty() {
        let (key, tenant, person) = parse_mark(cursor)?;
        query = query.filter(columns().gt(Expr::tuple([key, tenant, person].map(Expr::val))));
    }
    let rows = query
        .order_by_asc(key)
        .order_by_asc(tenant)
        .order_by_asc(person)
        .limit(STEP_ROWS)
        .into_tuple::<(Uuid, Uuid, Uuid)>()
        .all(tx)
        .await
        .map_err(anyhow::Error::from)?;
    let Some((id, tenant_id, person_id)) = rows.last() else {
        return Ok(None);
    };
    E::delete_many()
        .filter(
            columns().is_in(
                rows.iter()
                    .map(|&(id, tenant, person)| Expr::tuple([id, tenant, person].map(Expr::val))),
            ),
        )
        .exec(tx)
        .await
        .map_err(anyhow::Error::from)?;
    Ok(Some(format!("{id}:{tenant_id}:{person_id}")))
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

async fn remove_changes(
    tx: &DatabaseTransaction,
    scope: &Scope,
    cursor: &str,
) -> Result<Option<String>, StorageError> {
    use change::Column as C;
    let columns = || Expr::tuple([C::InstanceNumber, C::ChangeId].map(Expr::col));
    let mut query = change::Entity::find().filter(change_scope(scope));
    if !cursor.is_empty() {
        let (instance, id) = cursor.split_once(':').ok_or(StorageError::Corrupt)?;
        query = query.filter(columns().gt(pair((
            instance.parse().map_err(|_| StorageError::Corrupt)?,
            id.parse().map_err(|_| StorageError::Corrupt)?,
        ))));
    }
    let rows = query
        .order_by_asc(C::InstanceNumber)
        .order_by_asc(C::ChangeId)
        .limit(STEP_ROWS)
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
            columns().is_in(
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
    Ok(Some(format!(
        "3:{:020}:{}",
        last.instance_number, last.change_id
    )))
}

type CardKey = (i64, Uuid);

fn pair((instance, id): CardKey) -> Expr {
    Expr::tuple([Expr::val(instance), Expr::val(id)])
}

fn card_key() -> Expr {
    Expr::tuple([card::Column::InstanceNumber, card::Column::Id].map(Expr::col))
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
        .and_where(Expr::tuple([instance(), live().into()]).is_in(cards.iter().copied().map(pair)))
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

async fn remove_empty_cards(tx: &DatabaseTransaction, cards: Vec<CardKey>) -> Result<(), DbErr> {
    use card::Column as C;
    use change::Column as I;
    let owned = Query::select()
        .expr(Expr::val(1))
        .from(change::Entity)
        .and_where(Expr::col(I::CardId).eq(Expr::col((card::Entity, C::Id))))
        .and_where(
            Expr::col((change::Entity, I::InstanceNumber))
                .eq(Expr::col((card::Entity, C::InstanceNumber))),
        )
        .to_owned();
    for batch in cards.chunks(STEP_ROWS as usize) {
        card::Entity::delete_many()
            .filter(card_key().is_in(batch.iter().copied().map(pair)))
            .filter(Expr::exists(owned.clone()).not())
            .exec(tx)
            .await?;
    }
    Ok(())
}
