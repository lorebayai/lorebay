use std::collections::{BTreeMap, HashSet};
use std::sync::Arc;

use chrono::Utc;
use futures_util::{FutureExt, future::BoxFuture};
use lorebay_storage::{
    ErasureCause, KeyRange, PurgeFunction, PurgeRequest, PurgeStep, Scope, ScopeKind, StorageError,
};
use sea_orm::prelude::DateTimeWithTimeZone;
use sea_orm::sea_query::{Alias, Expr, ExprTrait, Query, SimpleExpr};
use sea_orm::{
    ColumnTrait, DatabaseTransaction, DbErr, EntityTrait, QueryFilter, QueryOrder, QuerySelect,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use typed_builder::TypedBuilder;
use uuid::Uuid;

use crate::entity::{space_comment as comment, space_comment_target as target};

/// Purges comment text and counters covered by deletion or erasure.
pub fn comment_purge_functions() -> Vec<Arc<dyn PurgeFunction>> {
    [
        ScopeKind::Tenant,
        ScopeKind::Space,
        ScopeKind::Record,
        ScopeKind::File,
        ScopeKind::Version,
    ]
    .into_iter()
    .flat_map(|kind| {
        [ErasureCause::Deletion, ErasureCause::Erasure]
            .into_iter()
            .map(move |cause| Arc::new(CommentPurge { kind, cause }) as Arc<dyn PurgeFunction>)
    })
    .chain([Arc::new(CommentTextRemovalPurge) as Arc<dyn PurgeFunction>])
    .collect()
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct CommentPurge {
    kind: ScopeKind,
    cause: ErasureCause,
}

enum Key {
    Comment(Uuid),
    Target(Uuid, String),
}

impl Key {
    fn parse(key: &str) -> Result<Self, StorageError> {
        let (table, key) = key.split_once(':').ok_or(StorageError::Corrupt)?;
        let parse_id = |id| Uuid::parse_str(id).map_err(|_| StorageError::Corrupt);
        match table {
            "comment" => Ok(Self::Comment(parse_id(key)?)),
            "target" => {
                let (id, kind) = key.split_once(':').ok_or(StorageError::Corrupt)?;
                Ok(Self::Target(parse_id(id)?, kind.to_owned()))
            }
            _ => Err(StorageError::Corrupt),
        }
    }

    fn encode(&self) -> String {
        match self {
            Self::Comment(id) => format!("comment:{id}"),
            Self::Target(id, kind) => format!("target:{id}:{kind}"),
        }
    }
}

impl PurgeFunction for CommentPurge {
    fn name(&self) -> &'static str {
        "core.comments"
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
            let to = (rows.len() as u64 > limit)
                .then(|| {
                    rows.iter()
                        .take(limit as usize)
                        .next_back()
                        .map(Key::encode)
                })
                .flatten();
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
            let mut rows = ranged(
                tx,
                request.scope,
                request.from,
                request.to,
                request.step_rows + 1,
            )
            .await?;
            let more = rows.len() as u64 > request.step_rows;
            rows.truncate(request.step_rows as usize);
            let mut comments = Vec::new();
            let mut targets: BTreeMap<&str, Vec<Uuid>> = BTreeMap::new();
            for key in &rows {
                match key {
                    Key::Comment(id) => comments.push(*id),
                    Key::Target(id, kind) => targets.entry(kind).or_default().push(*id),
                }
            }
            purge_comments(tx, request.scope, &comments)
                .await
                .map_err(database_error)?;
            let deleted = purge_targets(tx, request.scope, targets)
                .await
                .map_err(database_error)?;
            let left = deleted as usize + comments.len() < rows.len();
            // Another range may still hold comments for a target. Resume before its row.
            let last = if left {
                rows[..comments.len()].last()
            } else {
                rows.last()
            };
            Ok(PurgeStep {
                done: !more && !left,
                last_key: last.map(Key::encode),
            })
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

async fn ranged(
    tx: &DatabaseTransaction,
    scope: &Scope,
    from: Option<&str>,
    to: Option<&str>,
    limit: u64,
) -> Result<Vec<Key>, StorageError> {
    let from = from.map(Key::parse).transpose()?;
    let to = to.map(Key::parse).transpose()?;
    let mut keys = Vec::new();
    if !matches!(from, Some(Key::Target(..))) {
        keys = comment_keys(tx, scope, from.as_ref(), to.as_ref(), limit)
            .await
            .map_err(database_error)?;
    }
    if scope.kind != ScopeKind::Version
        && !matches!(to, Some(Key::Comment(_)))
        && (keys.len() as u64) < limit
    {
        let targets = target_keys(
            tx,
            scope,
            from.as_ref(),
            to.as_ref(),
            limit - keys.len() as u64,
        )
        .await
        .map_err(database_error)?;
        keys.extend(targets);
    }
    Ok(keys)
}

async fn comment_keys(
    tx: &DatabaseTransaction,
    scope: &Scope,
    from: Option<&Key>,
    to: Option<&Key>,
    limit: u64,
) -> Result<Vec<Key>, DbErr> {
    let mut query = comment::Entity::find()
        .select_only()
        .column(comment::Column::Id)
        .filter(in_scope(scope))
        .order_by_asc(comment::Column::Id)
        .limit(limit);
    if let Some(Key::Comment(id)) = from {
        query = query.filter(comment::Column::Id.gt(*id));
    }
    if let Some(Key::Comment(id)) = to {
        query = query.filter(comment::Column::Id.lte(*id));
    }
    Ok(query
        .into_tuple::<Uuid>()
        .all(tx)
        .await?
        .into_iter()
        .map(Key::Comment)
        .collect())
}

async fn target_keys(
    tx: &DatabaseTransaction,
    scope: &Scope,
    from: Option<&Key>,
    to: Option<&Key>,
    limit: u64,
) -> Result<Vec<Key>, DbErr> {
    use target::Column::{RecordId, RecordKind};

    let mut query = target::Entity::find()
        .select_only()
        .columns([RecordId, RecordKind])
        .filter(in_scope(scope))
        .order_by_asc(RecordId)
        .order_by_asc(RecordKind)
        .limit(limit);
    if let Some(Key::Target(id, kind)) = from {
        query = query.filter(
            RecordId
                .gt(*id)
                .or(RecordId.eq(*id).and(RecordKind.gt(kind.as_str()))),
        );
    }
    if let Some(Key::Target(id, kind)) = to {
        query = query.filter(
            RecordId
                .lt(*id)
                .or(RecordId.eq(*id).and(RecordKind.lte(kind.as_str()))),
        );
    }
    Ok(query
        .into_tuple::<(Uuid, String)>()
        .all(tx)
        .await?
        .into_iter()
        .map(|(id, kind)| Key::Target(id, kind))
        .collect())
}

fn in_scope(scope: &Scope) -> SimpleExpr {
    use comment::Column::{OuterId, RecordId, RecordKind, SpaceId, TenantId, VersionId};

    // Both tables use the same identifiers for tenant, space and record scope.
    let id = scope.id;
    match scope.kind {
        ScopeKind::Tenant => Expr::col(TenantId).eq(id),
        ScopeKind::Space => Expr::col(SpaceId).eq(id),
        ScopeKind::Record => Expr::col(OuterId).eq(id).or(Expr::col(RecordKind)
            .eq("proposal")
            .and(Expr::col(RecordId).eq(id))),
        ScopeKind::File => Expr::col(RecordKind)
            .eq("file")
            .and(Expr::col(RecordId).eq(id)),
        ScopeKind::Version => Expr::col(VersionId).eq(id),
        _ => Expr::val(false),
    }
}

async fn purge_comments(
    tx: &DatabaseTransaction,
    scope: &Scope,
    ids: &[Uuid],
) -> Result<(), DbErr> {
    if ids.is_empty() {
        return Ok(());
    }
    let keep = if scope.kind == ScopeKind::Version {
        clear_thread_starters(tx, scope.id, ids).await?
    } else {
        HashSet::new()
    };
    comment::Entity::delete_many()
        .filter(comment::Column::Id.is_in(ids.iter().copied().filter(|id| !keep.contains(id))))
        .exec(tx)
        .await?;
    Ok(())
}

async fn clear_thread_starters(
    tx: &DatabaseTransaction,
    version_id: Uuid,
    ids: &[Uuid],
) -> Result<HashSet<Uuid>, DbErr> {
    use comment::{Column as Col, Entity};

    let reply = Alias::new("reply");
    let replies = Query::select()
        .expr(Expr::val(1))
        .from_as(Entity, reply.clone())
        .and_where(Expr::col((reply.clone(), Col::ThreadId)).equals((Entity, Col::Id)))
        .and_where(Expr::col((reply.clone(), Col::RecordKind)).equals((Entity, Col::RecordKind)))
        .and_where(Expr::col((reply.clone(), Col::RecordId)).equals((Entity, Col::RecordId)))
        .and_where(Expr::col((reply.clone(), Col::TenantId)).equals((Entity, Col::TenantId)))
        .and_where(Expr::col((reply.clone(), Col::State)).is_in(["live", "text_removed"]))
        .and_where(Expr::col((reply, Col::VersionId)).ne(version_id))
        .to_owned();
    let structural: HashSet<Uuid> = Entity::find()
        .select_only()
        .column(Col::Id)
        .filter(Col::Id.is_in(ids.iter().copied()))
        .filter(Col::ThreadId.is_null())
        .filter(Expr::exists(replies))
        .into_tuple()
        .all(tx)
        .await?
        .into_iter()
        .collect();
    let now = Utc::now().fixed_offset();
    Entity::update_many()
        .col_expr(Col::Body, Expr::value(Option::<String>::None))
        .col_expr(Col::Mentions, Expr::value(Option::<Value>::None))
        .col_expr(Col::State, Expr::value("deleted"))
        .col_expr(Col::RemovedBy, Expr::value(Option::<Uuid>::None))
        .col_expr(
            Col::RemovedAt,
            Expr::value(Option::<DateTimeWithTimeZone>::None),
        )
        .col_expr(Col::DeletedAt, Expr::value(now))
        .col_expr(Col::UpdatedAt, Expr::value(now))
        .filter(Col::Id.is_in(structural.iter().copied()))
        .filter(Col::State.ne("deleted"))
        .exec(tx)
        .await?;
    Ok(structural)
}

async fn purge_targets(
    tx: &DatabaseTransaction,
    scope: &Scope,
    targets: BTreeMap<&str, Vec<Uuid>>,
) -> Result<u64, DbErr> {
    use comment::{Column as Col, Entity};
    use target::{Column as TargetCol, Entity as Target};

    let mut affected = 0;
    for (kind, ids) in targets {
        let comments = Query::select()
            .expr(Expr::val(1))
            .from(Entity)
            .and_where(Expr::col((Entity, Col::RecordId)).equals((Target, TargetCol::RecordId)))
            .and_where(Expr::col((Entity, Col::RecordKind)).equals((Target, TargetCol::RecordKind)))
            .and_where(Expr::col((Entity, Col::TenantId)).equals((Target, TargetCol::TenantId)))
            .to_owned();
        affected += Target::delete_many()
            .filter(in_scope(scope))
            .filter(TargetCol::RecordKind.eq(kind))
            .filter(TargetCol::RecordId.is_in(ids))
            .filter(Expr::exists(comments).not())
            .exec(tx)
            .await?
            .rows_affected;
    }
    Ok(affected)
}

fn database_error(error: DbErr) -> StorageError {
    StorageError::Other(error.into())
}

pub(super) const COMMENT_TEXT_REMOVAL: &str = "core.comment_text_removal";

#[derive(Clone, Debug, Deserialize, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(super) struct CommentTextRemovalPart {
    pub tenant_id: Uuid,
    pub comment_id: Uuid,
    pub removed_by: Uuid,
    pub removed_at_millis: i64,
}

struct CommentTextRemovalPurge;

impl PurgeFunction for CommentTextRemovalPurge {
    fn name(&self) -> &'static str {
        COMMENT_TEXT_REMOVAL
    }

    fn scope_kind(&self) -> ScopeKind {
        ScopeKind::Record
    }

    fn cause(&self) -> ErasureCause {
        ErasureCause::Removal
    }

    fn split<'a>(
        &'a self,
        _tx: &'a DatabaseTransaction,
        _scope: &'a Scope,
        _after: Option<&'a str>,
        _limit: u64,
    ) -> BoxFuture<'a, Result<Vec<KeyRange>, StorageError>> {
        async { Ok(Vec::new()) }.boxed()
    }

    fn purge<'a>(
        &'a self,
        tx: &'a DatabaseTransaction,
        request: &'a PurgeRequest<'a>,
    ) -> BoxFuture<'a, Result<PurgeStep, StorageError>> {
        async move {
            if let Some(part) = request.part {
                self.replay(tx, part).await?;
            }
            Ok(PurgeStep {
                done: true,
                last_key: None,
            })
        }
        .boxed()
    }

    fn replay<'a>(
        &'a self,
        tx: &'a DatabaseTransaction,
        part: &'a Value,
    ) -> BoxFuture<'a, Result<(), StorageError>> {
        async move {
            use comment::Column as Col;

            let part: CommentTextRemovalPart =
                serde_json::from_value(part.clone()).map_err(|_| StorageError::Corrupt)?;
            let now = super::super::stored::stored_time(part.removed_at_millis)
                .map_err(database_error)?;
            comment::Entity::update_many()
                .filter(Col::TenantId.eq(part.tenant_id))
                .filter(Col::Id.eq(part.comment_id))
                .filter(Col::State.ne("deleted"))
                .col_expr(Col::State, Expr::value("text_removed"))
                .col_expr(Col::Body, Expr::value(Option::<String>::None))
                .col_expr(Col::Mentions, Expr::value(Option::<Value>::None))
                .col_expr(Col::RemovedBy, Expr::value(part.removed_by))
                .col_expr(Col::RemovedAt, Expr::value(now))
                .col_expr(Col::UpdatedAt, Expr::value(now))
                .exec(tx)
                .await
                .map_err(database_error)?;
            Ok(())
        }
        .boxed()
    }
}
