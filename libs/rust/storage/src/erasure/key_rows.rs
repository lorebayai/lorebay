use std::collections::{BTreeMap, HashSet};

use futures_util::{FutureExt, future::BoxFuture};
use sea_orm::sea_query::{Alias, Expr, ExprTrait, Query, SelectStatement};
use sea_orm::{
    ColumnTrait, Condition, DatabaseTransaction, EntityTrait, QueryFilter, QueryOrder, QuerySelect,
};
use serde_json::Value;
use uuid::Uuid;

use super::database_error;
use crate::entity::scope_keys::{Column as K, Entity as Keys, Model};
use crate::{
    ErasureCause, KeyRange, PurgeFunction, PurgeRequest, PurgeStep, Scope, ScopeKind, StorageError,
};

const DEPTHS: [(u8, ScopeKind); 7] = [
    (0, ScopeKind::Version),
    (1, ScopeKind::File),
    (2, ScopeKind::Record),
    (3, ScopeKind::Export),
    (4, ScopeKind::Space),
    (5, ScopeKind::Tenant),
    (5, ScopeKind::Account),
];

pub(super) struct KeyPurge {
    pub kind: ScopeKind,
    pub cause: ErasureCause,
}

impl PurgeFunction for KeyPurge {
    fn name(&self) -> &'static str {
        "storage.keys"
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
            let rows = ranged(tx, scope, after, None, limit + 1).await?;
            if rows.is_empty() || (after.is_none() && rows.len() as u64 <= limit) {
                return Ok(Vec::new());
            }
            let to = rows.iter().take(limit as usize).next_back().map(key);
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
            let rows = ranged(
                tx,
                request.scope,
                request.from,
                request.to,
                request.row_ceiling(),
            )
            .await?;
            if rows.is_empty() {
                return Ok(PurgeStep {
                    done: true,
                    last_key: None,
                });
            }
            let condition = identities(&rows);
            // Ancestors must survive parallel child ranges until their last descendant is gone.
            Keys::delete_many()
                .filter(condition.clone())
                .filter(Expr::exists(children()).not())
                .exec(tx)
                .await
                .map_err(database_error)?;
            let pending: HashSet<_> = Keys::find()
                .filter(condition)
                .all(tx)
                .await
                .map_err(database_error)?
                .iter()
                .map(key)
                .collect();
            let last_key = rows
                .iter()
                .take_while(|row| !pending.contains(&key(row)))
                .last()
                .map(key);
            let after = last_key.as_deref().or(request.from);
            let done = ranged(tx, request.scope, after, request.to, 1)
                .await?
                .is_empty();
            Ok(PurgeStep { done, last_key })
        }
        .boxed()
    }

    fn replay<'a>(
        &'a self,
        _tx: &'a DatabaseTransaction,
        _part: &'a Value,
    ) -> BoxFuture<'a, Result<(), StorageError>> {
        // Tombstone replay erases the scope key; key rows carry no additional replay state.
        async { Ok(()) }.boxed()
    }
}

async fn ranged(
    tx: &DatabaseTransaction,
    scope: &Scope,
    from: Option<&str>,
    to: Option<&str>,
    limit: u64,
) -> Result<Vec<Model>, StorageError> {
    let from = from.map(bound).transpose()?;
    let to = to.map(bound).transpose()?;
    let mut rows = Vec::new();
    for (depth, kind) in DEPTHS {
        if from.is_some_and(|(start, _)| depth < start) || to.is_some_and(|(end, _)| depth > end) {
            continue;
        }
        let mut query = Keys::find()
            .filter(K::ScopeKind.eq(kind.as_str()))
            .filter(under_scope(scope, kind.as_str()))
            .order_by_asc(K::ScopeId);
        if let Some((start, id)) = from
            && start == depth
        {
            query = query.filter(K::ScopeId.gt(id));
        }
        if let Some((end, id)) = to
            && end == depth
        {
            query = query.filter(K::ScopeId.lte(id));
        }
        rows.extend(
            query
                .limit(limit - rows.len() as u64)
                .all(tx)
                .await
                .map_err(database_error)?,
        );
        if rows.len() as u64 == limit {
            break;
        }
    }
    Ok(rows)
}

fn bound(value: &str) -> Result<(u8, Uuid), StorageError> {
    let (depth, id) = value.split_once(':').ok_or(StorageError::Corrupt)?;
    let depth = depth.parse().map_err(|_| StorageError::Corrupt)?;
    if depth > 5 {
        return Err(StorageError::Corrupt);
    }
    Ok((
        depth,
        Uuid::parse_str(id).map_err(|_| StorageError::Corrupt)?,
    ))
}

fn under_scope(scope: &Scope, kind: &str) -> Condition {
    let own = K::ScopeKind
        .eq(scope.kind.as_str())
        .and(K::ScopeId.eq(scope.id));
    match scope.kind {
        ScopeKind::Tenant if kind != ScopeKind::Tenant.as_str() => {
            Condition::all().add(K::TenantId.eq(scope.id))
        }
        ScopeKind::Space if kind != ScopeKind::Space.as_str() => {
            Condition::all().add(K::SpaceId.eq(scope.id))
        }
        ScopeKind::File => Condition::any().add(own).add(
            K::ParentKind
                .eq(ScopeKind::File.as_str())
                .and(K::ParentId.eq(scope.id)),
        ),
        ScopeKind::Record => {
            let files = Query::select()
                .column(K::ScopeId)
                .from(Keys)
                .and_where(K::ParentKind.eq(ScopeKind::Record.as_str()))
                .and_where(K::ParentId.eq(scope.id))
                .to_owned();
            Condition::any()
                .add(own)
                .add(
                    K::ParentKind
                        .eq(ScopeKind::Record.as_str())
                        .and(K::ParentId.eq(scope.id)),
                )
                .add(
                    K::ParentKind
                        .eq(ScopeKind::File.as_str())
                        .and(K::ParentId.in_subquery(files)),
                )
        }
        _ => Condition::all().add(own),
    }
}

fn children() -> SelectStatement {
    let child = Alias::new("child");
    Query::select()
        .expr(Expr::val(1))
        .from_as(Keys, child.clone())
        .and_where(Expr::col((child.clone(), K::ParentKind)).eq(Expr::col((Keys, K::ScopeKind))))
        .and_where(Expr::col((child, K::ParentId)).eq(Expr::col((Keys, K::ScopeId))))
        .to_owned()
}

fn identities(rows: &[Model]) -> Condition {
    let mut by_kind: BTreeMap<&str, Vec<Uuid>> = BTreeMap::new();
    for row in rows {
        by_kind
            .entry(&row.scope_kind)
            .or_default()
            .push(row.scope_id);
    }
    by_kind
        .into_iter()
        .fold(Condition::any(), |condition, (kind, ids)| {
            condition.add(K::ScopeKind.eq(kind).and(K::ScopeId.is_in(ids)))
        })
}

fn key(row: &Model) -> String {
    let depth = DEPTHS
        .iter()
        .find(|(_, kind)| kind.as_str() == row.scope_kind)
        .map_or(5, |(depth, _)| *depth);
    format!("{depth}:{}", row.scope_id)
}
