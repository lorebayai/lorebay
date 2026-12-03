use std::collections::{BTreeMap, HashSet};

use futures_util::{FutureExt, future::BoxFuture};
use sea_orm::sea_query::{Alias, Expr, ExprTrait, Query, SelectStatement};
use sea_orm::{
    ColumnTrait, Condition, DatabaseTransaction, EntityTrait, Order, QueryFilter, QueryOrder,
    QuerySelect, Select,
};
use serde_json::Value;
use uuid::Uuid;

use super::database_error;
use crate::entity::scope_keys::{Column as K, Entity as Keys, Model};
use crate::{
    ErasureCause, KeyRange, PurgeFunction, PurgeRequest, PurgeStep, Scope, ScopeKind, StorageError,
};

const CHUNK_ROWS: u64 = 1_000;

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
            let rows = ranged(scope, after, None)?
                .limit(limit + 1)
                .all(tx)
                .await
                .map_err(database_error)?;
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
            let rows = ranged(request.scope, request.from, request.to)?
                .limit(CHUNK_ROWS)
                .all(tx)
                .await
                .map_err(database_error)?;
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
            let done = ranged(request.scope, after, request.to)?
                .one(tx)
                .await
                .map_err(database_error)?
                .is_none();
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

fn ranged(
    scope: &Scope,
    from: Option<&str>,
    to: Option<&str>,
) -> Result<Select<Keys>, StorageError> {
    let mut query = Keys::find().filter(under_scope(scope));
    for (bound, lower) in [(from, true), (to, false)] {
        let Some(bound) = bound else { continue };
        let (depth, id) = bound.split_once(':').ok_or(StorageError::Corrupt)?;
        let depth: i32 = depth.parse().map_err(|_| StorageError::Corrupt)?;
        let id = Uuid::parse_str(id).map_err(|_| StorageError::Corrupt)?;
        query = if lower {
            query.filter(rank().gt(depth).or(rank().eq(depth).and(K::ScopeId.gt(id))))
        } else {
            query.filter(
                rank()
                    .lt(depth)
                    .or(rank().eq(depth).and(K::ScopeId.lte(id))),
            )
        };
    }
    Ok(query.order_by(rank(), Order::Asc).order_by_asc(K::ScopeId))
}

fn under_scope(scope: &Scope) -> Condition {
    let own = K::ScopeKind
        .eq(scope.kind.as_str())
        .and(K::ScopeId.eq(scope.id));
    match scope.kind {
        ScopeKind::Tenant => Condition::any().add(own).add(K::TenantId.eq(scope.id)),
        ScopeKind::Space => Condition::any().add(own).add(K::SpaceId.eq(scope.id)),
        ScopeKind::File => Condition::any()
            .add(own)
            .add(K::ParentKind.eq("file").and(K::ParentId.eq(scope.id))),
        ScopeKind::Record => {
            let files = Query::select()
                .column(K::ScopeId)
                .from(Keys)
                .and_where(K::ParentKind.eq("record"))
                .and_where(K::ParentId.eq(scope.id))
                .to_owned();
            Condition::any()
                .add(own)
                .add(K::ParentKind.eq("record").and(K::ParentId.eq(scope.id)))
                .add(K::ParentKind.eq("file").and(K::ParentId.in_subquery(files)))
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
    let depth = match row.scope_kind.as_str() {
        "version" => 0,
        "file" => 1,
        "record" => 2,
        "export" => 3,
        "space" => 4,
        _ => 5,
    };
    format!("{depth}:{}", row.scope_id)
}

fn rank() -> Expr {
    Expr::case(K::ScopeKind.eq("version"), 0)
        .case(K::ScopeKind.eq("file"), 1)
        .case(K::ScopeKind.eq("record"), 2)
        .case(K::ScopeKind.eq("export"), 3)
        .case(K::ScopeKind.eq("space"), 4)
        .finally(5)
        .into()
}
