use chrono::{DateTime, TimeDelta, Utc};
use lorebay_storage::{
    ReadGuard, ScopeKind, StoredTombstone, TombstoneCols, matching_tombstone_exists,
};
use sea_orm::prelude::DateTimeWithTimeZone;
use sea_orm::sea_query::{Alias, Expr, ExprTrait, Func, LockBehavior, LockType, OnConflict, Query};
use sea_orm::{
    ColumnTrait, Condition, ConnectionTrait, DbBackend, DbErr, EntityTrait, QueryFilter,
    QueryOrder, QuerySelect, QueryTrait, Select, Set,
};
use typed_builder::TypedBuilder;
use uuid::Uuid;

use crate::entity::{
    export::{ActiveModel, Column, Entity, Model},
    export_contents as contents, export_revocation_position as position,
};

pub(crate) const REVOCATION_LAG: TimeDelta = TimeDelta::seconds(2);

#[derive(TypedBuilder)]
pub(crate) struct ExportRepository<'a, C> {
    connection: &'a C,
}

impl<C: ConnectionTrait> ExportRepository<'_, C> {
    pub async fn insert_if_free(&self, row: ActiveModel) -> Result<bool, DbErr> {
        let inserted = Entity::insert(row)
            .on_conflict(
                OnConflict::columns([Column::TenantId, Column::RunningScope])
                    .do_nothing()
                    .to_owned(),
            )
            .exec_without_returning(self.connection)
            .await?;
        Ok(inserted != 0)
    }

    pub async fn running(&self, tenant: Uuid, scope: &str) -> Result<Option<Model>, DbErr> {
        Entity::find()
            .filter(Column::TenantId.eq(tenant))
            .filter(Column::RunningScope.eq(scope))
            .one(self.connection)
            .await
    }

    pub async fn by_id(&self, tenant: Uuid, id: Uuid) -> Result<Option<Model>, DbErr> {
        Entity::find_by_id(id)
            .filter(Column::TenantId.eq(tenant))
            .one(self.connection)
            .await
    }

    pub async fn newest(
        &self,
        tenant: Uuid,
        starter: Uuid,
        space: Option<Uuid>,
        now: DateTime<Utc>,
    ) -> Result<Option<Model>, DbErr> {
        Entity::find()
            .filter(Column::TenantId.eq(tenant))
            .filter(Column::StartedBy.eq(starter))
            .filter(match space {
                Some(space) => Column::SpaceId.eq(space),
                None => Column::SpaceId.is_null(),
            })
            .filter(
                Condition::any()
                    .add(Column::ExpiresAt.gt(now.fixed_offset()))
                    .add(
                        Condition::all()
                            .add(Column::RunningScope.is_not_null())
                            .add(Column::RetainUntil.gt(now.fixed_offset())),
                    ),
            )
            .filter(Column::RevokedAt.is_null())
            .filter(
                export_is_voided(
                    export_col(Column::TenantId),
                    since_export_started(self.connection.get_database_backend()),
                )
                .not(),
            )
            .order_by_desc(Column::StartedAt)
            .order_by_desc(Column::Id)
            .one(self.connection)
            .await
    }

    pub async fn is_voided(&self, row: &Model) -> Result<bool, DbErr> {
        Ok(Entity::find_by_id(row.id)
            .filter(Column::TenantId.eq(row.tenant_id))
            .filter(export_is_voided(
                Expr::val(row.tenant_id),
                Expr::val(revocation_since(row)),
            ))
            .one(self.connection)
            .await?
            .is_some())
    }

    pub async fn lock_build(
        &self,
        row: &Model,
        now: DateTime<Utc>,
        lock: LockType,
    ) -> Result<bool, DbErr> {
        let mut query = running()
            .filter(Column::TenantId.eq(row.tenant_id))
            .filter(Column::Id.eq(row.id))
            .filter(Column::RetainUntil.gt(now.fixed_offset()));
        if self.connection.get_database_backend() == DbBackend::Postgres {
            query = query.lock(lock);
        }
        Ok(query.one(self.connection).await?.is_some())
    }

    pub async fn insert_contents(
        &self,
        tenant_id: Uuid,
        export_id: Uuid,
        scopes: &[(ScopeKind, Uuid)],
    ) -> Result<(), DbErr> {
        use contents::Column as C;
        for chunk in scopes.chunks(200) {
            contents::Entity::insert_many(chunk.iter().map(|(kind, id)| contents::ActiveModel {
                tenant_id: Set(tenant_id),
                export_id: Set(export_id),
                scope_kind: Set(kind.as_str().to_owned()),
                scope_id: Set(*id),
            }))
            .on_conflict(
                OnConflict::columns([C::TenantId, C::ExportId, C::ScopeKind, C::ScopeId])
                    .do_nothing()
                    .to_owned(),
            )
            .exec_without_returning(self.connection)
            .await?;
        }
        Ok(())
    }

    pub async fn clear_contents(&self, export_id: Uuid) -> Result<(), DbErr> {
        contents::Entity::delete_many()
            .filter(contents::Column::ExportId.eq(export_id))
            .exec(self.connection)
            .await?;
        Ok(())
    }

    pub async fn delete_contents_batch(&self, exports: &[Uuid], limit: u64) -> Result<bool, DbErr> {
        use contents::Column as C;
        let key = [C::TenantId, C::ExportId, C::ScopeKind, C::ScopeId];
        let batch = contents::Entity::find()
            .select_only()
            .columns(key)
            .filter(C::ExportId.is_in(exports.iter().copied()))
            .limit(limit)
            .into_query();
        let deleted = contents::Entity::delete_many()
            .filter(Expr::tuple(key.into_iter().map(Expr::col)).in_subquery(batch))
            .exec(self.connection)
            .await?;
        Ok(deleted.rows_affected == limit)
    }

    pub async fn matching_exports(
        &self,
        tenant: Uuid,
        tombstone: &StoredTombstone,
        limit: u64,
    ) -> Result<Vec<Model>, DbErr> {
        use contents::Column as C;
        let ids = contents::Entity::find()
            .select_only()
            .column(C::ExportId)
            .filter(C::TenantId.eq(tenant))
            .filter(C::ScopeKind.eq(tombstone.scope.kind.as_str()))
            .filter(C::ScopeId.eq(tombstone.scope.id))
            .into_query();
        Entity::find()
            .filter(Column::TenantId.eq(tenant))
            .filter(Column::RevokedAt.is_null())
            .filter(Column::Id.in_subquery(ids))
            .order_by_asc(Column::Id)
            .limit(limit)
            .all(self.connection)
            .await
    }

    pub async fn lock_unrevoked(&self, tenant: Uuid, ids: &[Uuid]) -> Result<Vec<Model>, DbErr> {
        let mut query = Entity::find()
            .filter(Column::TenantId.eq(tenant))
            .filter(Column::Id.is_in(ids.iter().copied()))
            .filter(Column::RevokedAt.is_null())
            .order_by_asc(Column::Id);
        if self.connection.get_database_backend() == DbBackend::Postgres {
            query = query.lock_exclusive();
        }
        query.all(self.connection).await
    }

    pub async fn revoke(
        &self,
        tenant: Uuid,
        ids: impl IntoIterator<Item = Uuid>,
        tombstone: Uuid,
        now: DateTimeWithTimeZone,
    ) -> Result<(), DbErr> {
        Entity::update_many()
            .col_expr(Column::RevokedAt, Expr::val(now))
            .col_expr(Column::RevokedByTombstoneId, Expr::val(tombstone))
            .col_expr(Column::RunningScope, Expr::val(None::<String>))
            .col_expr(Column::StorageKey, Expr::val(None::<String>))
            .filter(Column::TenantId.eq(tenant))
            .filter(Column::Id.is_in(ids))
            .exec(self.connection)
            .await?;
        Ok(())
    }

    pub async fn next_uncaught(&self) -> Result<Option<Model>, DbErr> {
        uncaught()
            .order_by_asc(Column::ReadyAt)
            .order_by_asc(Column::Id)
            .one(self.connection)
            .await
    }

    pub async fn catch_up(&self, row: &Model, now: DateTimeWithTimeZone) -> Result<bool, DbErr> {
        let updated = Entity::update_many()
            .col_expr(Column::CaughtUpAt, Expr::val(now))
            .filter(Column::TenantId.eq(row.tenant_id))
            .filter(Column::Id.eq(row.id))
            .filter(uncaught_filter())
            .exec(self.connection)
            .await?;
        Ok(updated.rows_affected != 0)
    }

    pub async fn next(
        &self,
        now: DateTime<Utc>,
        skipped: Vec<Uuid>,
    ) -> Result<Option<Model>, DbErr> {
        let mut query = running().filter(Column::RetainUntil.gt(now.fixed_offset()));
        if !skipped.is_empty() {
            query = query.filter(Column::Id.is_not_in(skipped));
        }
        query
            .order_by_asc(Column::StartedAt)
            .order_by_asc(Column::Id)
            .one(self.connection)
            .await
    }

    pub async fn progress(&self, id: Uuid, done: i64, total: i64) -> Result<bool, DbErr> {
        let updated = Entity::update_many()
            .col_expr(Column::ProgressDone, Expr::value(done))
            .col_expr(Column::ProgressTotal, Expr::value(total))
            .filter(Column::Id.eq(id))
            .filter(Column::RunningScope.is_not_null())
            .exec(self.connection)
            .await?;
        Ok(updated.rows_affected != 0)
    }

    pub async fn finish(
        &self,
        id: Uuid,
        row: ActiveModel,
        now: DateTime<Utc>,
    ) -> Result<bool, DbErr> {
        let updated = Entity::update_many()
            .set(row)
            .filter(Column::Id.eq(id))
            .filter(Column::StorageKey.is_null())
            .filter(Column::RevokedAt.is_null())
            .filter(Column::RunningScope.is_not_null())
            .filter(Column::RetainUntil.gt(now.fixed_offset()))
            .exec(self.connection)
            .await?;
        Ok(updated.rows_affected != 0)
    }

    pub async fn expired(&self, now: DateTime<Utc>, limit: u64) -> Result<Vec<Model>, DbErr> {
        let mut query = Entity::find()
            .filter(Column::ExpiresAt.lte(now.fixed_offset()))
            .filter(Column::StorageKey.is_not_null())
            .order_by_asc(Column::ExpiresAt)
            .order_by_asc(Column::Id)
            .limit(limit);
        if self.connection.get_database_backend() == DbBackend::Postgres {
            query = query.lock_with_behavior(LockType::NoKeyUpdate, LockBehavior::SkipLocked);
        }
        query.all(self.connection).await
    }

    pub async fn clear_keys(&self, ids: impl IntoIterator<Item = Uuid>) -> Result<(), DbErr> {
        Entity::update_many()
            .col_expr(Column::StorageKey, Expr::value(None::<String>))
            .filter(Column::Id.is_in(ids))
            .exec(self.connection)
            .await?;
        Ok(())
    }

    pub async fn by_scope(
        &self,
        kind: ScopeKind,
        scope: Uuid,
        after: Option<Uuid>,
        limit: u64,
    ) -> Result<Vec<Model>, DbErr> {
        let column = if kind == ScopeKind::Tenant {
            Column::TenantId
        } else {
            Column::SpaceId
        };
        let mut query = Entity::find().filter(column.eq(scope));
        if let Some(after) = after {
            query = query.filter(Column::Id.gt(after));
        }
        if self.connection.get_database_backend() == DbBackend::Postgres {
            query = query.lock_exclusive();
        }
        query
            .order_by_asc(Column::Id)
            .limit(limit)
            .all(self.connection)
            .await
    }

    pub async fn delete_running(&self, id: Uuid) -> Result<bool, DbErr> {
        let deleted = Entity::delete_by_id(id)
            .filter(Column::RunningScope.is_not_null())
            .filter(Column::StorageKey.is_null())
            .exec(self.connection)
            .await?;
        Ok(deleted.rows_affected != 0)
    }

    pub async fn delete_ids(&self, ids: Vec<Uuid>) -> Result<(), DbErr> {
        if !ids.is_empty() {
            Entity::delete_many()
                .filter(Column::Id.is_in(ids))
                .exec(self.connection)
                .await?;
        }
        Ok(())
    }

    pub async fn referenced_locations(&self, keys: &[String]) -> Result<Vec<String>, DbErr> {
        Entity::find()
            .filter(Column::StorageKey.is_in(keys.iter().cloned()))
            .select_only()
            .column(Column::StorageKey)
            .into_tuple()
            .all(self.connection)
            .await
    }
}

fn running() -> Select<Entity> {
    Entity::find()
        .filter(Column::RevokedAt.is_null())
        .filter(Column::RunningScope.is_not_null())
        .filter(Column::StorageKey.is_null())
}

fn uncaught() -> Select<Entity> {
    Entity::find().filter(uncaught_filter())
}

fn uncaught_filter() -> Expr {
    Column::ReadyAt
        .is_not_null()
        .and(Column::CaughtUpAt.is_null())
        .and(Column::RevokedAt.is_null())
}

pub(crate) fn revocation_since(row: &Model) -> DateTimeWithTimeZone {
    row.started_at - REVOCATION_LAG
}

fn since_export_started(backend: DbBackend) -> Expr {
    let started = export_col(Column::StartedAt);
    if backend == DbBackend::Postgres {
        started
            .sub(Func::cust(Alias::new("make_interval")).args([0, 0, 0, 0, 0, 0, 2].map(Expr::val)))
    } else {
        Func::cust(Alias::new("datetime"))
            .args([started, Expr::val("-2 seconds")])
            .into()
    }
}

fn export_col(column: Column) -> Expr {
    Expr::col((Entity, column))
}

pub(crate) fn contents_match(export_id: Expr, tombstone: &TombstoneCols) -> Expr {
    use contents::{Column as C, Entity as Contents};
    Expr::exists(
        Query::select()
            .expr(Expr::val(1))
            .from(Contents)
            .and_where(Expr::col((Contents, C::TenantId)).eq(tombstone.tenant_id.clone()))
            .and_where(Expr::col((Contents, C::ExportId)).eq(export_id))
            .and_where(Expr::col((Contents, C::ScopeKind)).eq(tombstone.scope_kind.clone()))
            .and_where(Expr::col((Contents, C::ScopeId)).eq(tombstone.scope_id.clone()))
            .to_owned(),
    )
}

fn passed(tombstone: &TombstoneCols) -> Expr {
    use position::{Column as P, Entity as Position};
    let time = Expr::col((Position, P::TombstoneCreatedAt));
    Expr::exists(
        Query::select()
            .expr(Expr::val(1))
            .from(Position)
            .and_where(P::Id.eq(true))
            .and_where(time.clone().is_not_null())
            .and_where(
                tombstone.created_at.clone().lt(time.clone()).or(tombstone
                    .created_at
                    .clone()
                    .eq(time)
                    .and(
                        tombstone
                            .id
                            .clone()
                            .lte(Expr::col((Position, P::TombstoneId))),
                    )),
            )
            .to_owned(),
    )
}

fn export_is_voided(tenant_id: Expr, since: Expr) -> Expr {
    export_col(Column::RevokedAt)
        .is_not_null()
        .or(matching_tombstone_exists(tenant_id, since, |tombstone| {
            contents_match(export_col(Column::Id), &tombstone).and(
                export_col(Column::CaughtUpAt)
                    .is_null()
                    .or(passed(&tombstone).not()),
            )
        }))
}

pub(crate) fn export_read_guard(row: &Model, now: DateTime<Utc>) -> ReadGuard {
    let query = || {
        Query::select()
            .expr(Expr::val(1))
            .from(Entity)
            .and_where(Column::TenantId.eq(row.tenant_id))
            .and_where(Column::Id.eq(row.id))
            .to_owned()
    };
    ReadGuard {
        live: Expr::exists(
            query()
                .and_where(Column::ReadyAt.is_not_null())
                .and_where(Column::ExpiresAt.gt(now.fixed_offset()))
                .and_where(Column::StorageKey.is_not_null())
                .to_owned(),
        ),
        refuse: Expr::exists(
            query()
                .and_where(export_is_voided(
                    Expr::val(row.tenant_id),
                    Expr::val(revocation_since(row)),
                ))
                .to_owned(),
        ),
    }
}
