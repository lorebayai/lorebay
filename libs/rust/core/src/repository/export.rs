use chrono::{DateTime, Utc};
use lorebay_storage::{
    ReadGuard, ScopeKind, StoredTombstone, TombstoneCols, matching_tombstone_exists,
};
use sea_orm::prelude::DateTimeWithTimeZone;
use sea_orm::sea_query::{Expr, ExprTrait, Func, LockBehavior, LockType, OnConflict, Query};
use sea_orm::{
    ColumnTrait, ConnectionTrait, DbBackend, DbErr, EntityTrait, QueryFilter, QueryOrder,
    QuerySelect, QueryTrait, Select, Set,
};
use typed_builder::TypedBuilder;
use uuid::Uuid;

use crate::entity::{
    export::{ActiveModel, Column, Entity, Model},
    export_contents as contents, export_revocation_position as position,
};

#[derive(Clone, Copy, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct ExportContent {
    pub scope_kind: ScopeKind,
    pub scope_id: Uuid,
    pub included_tombstone_id: Option<Uuid>,
}

impl From<(ScopeKind, Uuid)> for ExportContent {
    fn from((scope_kind, scope_id): (ScopeKind, Uuid)) -> Self {
        Self {
            scope_kind,
            scope_id,
            included_tombstone_id: None,
        }
    }
}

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
    ) -> Result<Option<Model>, DbErr> {
        Entity::find()
            .filter(Column::TenantId.eq(tenant))
            .filter(Column::StartedBy.eq(starter))
            .filter(match space {
                Some(space) => Column::SpaceId.eq(space),
                None => Column::SpaceId
                    .is_null()
                    .and(Column::SpaceDeleted.eq(false)),
            })
            // A scope's next export starts after the last lets go, so finish, else start, orders them.
            .order_by_desc(Func::coalesce([
                export_col(Column::ReadyAt),
                export_col(Column::StartedAt),
            ]))
            .order_by_desc(Column::Id)
            .one(self.connection)
            .await
    }

    pub async fn lock_started_by(
        &self,
        tenants: &[Uuid],
        people: &[Uuid],
    ) -> Result<Vec<Model>, DbErr> {
        let mut query = Entity::find()
            .filter(Column::TenantId.is_in(tenants.iter().copied()))
            .filter(Column::StartedBy.is_in(people.iter().copied()))
            .order_by_asc(Column::Id);
        if self.connection.get_database_backend() == DbBackend::Postgres {
            query = query.lock(LockType::NoKeyUpdate);
        }
        query.all(self.connection).await
    }

    /// Leaves the rows to the retention sweep, which takes them as long past keeping.
    pub async fn end(&self, ids: impl IntoIterator<Item = Uuid>) -> Result<(), DbErr> {
        Entity::update_many()
            .col_expr(Column::RunningScope, Expr::val(None::<String>))
            .col_expr(Column::StorageKey, Expr::val(None::<String>))
            .col_expr(
                Column::RetainUntil,
                Expr::val(DateTime::UNIX_EPOCH.fixed_offset()),
            )
            .filter(Column::Id.is_in(ids))
            .exec(self.connection)
            .await?;
        Ok(())
    }

    pub async fn is_voided(&self, row: &Model) -> Result<bool, DbErr> {
        Ok(Entity::find_by_id(row.id)
            .filter(Column::TenantId.eq(row.tenant_id))
            .filter(export_is_voided())
            .one(self.connection)
            .await?
            .is_some())
    }

    pub async fn release_voided_or_lapsed(
        &self,
        tenant: Uuid,
        scope: &str,
        now: DateTimeWithTimeZone,
    ) -> Result<(), DbErr> {
        Entity::update_many()
            .col_expr(Column::RunningScope, Expr::val(None::<String>))
            .filter(Column::TenantId.eq(tenant))
            .filter(Column::RunningScope.eq(scope))
            .filter(export_is_voided().or(Column::RetainUntil.lte(now)))
            .exec(self.connection)
            .await?;
        Ok(())
    }

    pub async fn reserve(&self, id: Uuid, location: &str, total: i64) -> Result<bool, DbErr> {
        let updated = Entity::update_many()
            .col_expr(Column::StorageKey, Expr::val(location))
            .col_expr(Column::ProgressDone, Expr::val(0_i64))
            .col_expr(Column::ProgressTotal, Expr::val(total))
            .filter(Column::Id.eq(id))
            .filter(export_is_voided().not())
            .exec(self.connection)
            .await?;
        Ok(updated.rows_affected != 0)
    }

    pub async fn lock_attempt(
        &self,
        id: Uuid,
        location: Option<&str>,
    ) -> Result<Option<Model>, DbErr> {
        let key = location.map_or_else(
            || Column::StorageKey.is_null(),
            |key| Column::StorageKey.eq(key),
        );
        let mut query = Entity::find_by_id(id).filter(running()).filter(key);
        if self.connection.get_database_backend() == DbBackend::Postgres {
            query = query.lock_exclusive();
        }
        query.one(self.connection).await
    }

    pub async fn insert_contents(
        &self,
        tenant_id: Uuid,
        export_id: Uuid,
        scopes: &[ExportContent],
    ) -> Result<(), DbErr> {
        contents::Entity::insert_many(scopes.iter().map(|content| contents::ActiveModel {
            tenant_id: Set(tenant_id),
            export_id: Set(export_id),
            scope_kind: Set(content.scope_kind.as_str().to_owned()),
            scope_id: Set(content.scope_id),
            included_tombstone_id: Set(content.included_tombstone_id),
        }))
        .on_conflict(OnConflict::new().do_nothing().to_owned())
        .exec_without_returning(self.connection)
        .await?;
        Ok(())
    }

    pub async fn delete_contents_batch(&self, row: &Model, limit: u64) -> Result<bool, DbErr> {
        use contents::Column as C;
        let key = [C::TenantId, C::ExportId, C::ScopeKind, C::ScopeId];
        let batch = contents::Entity::find()
            .select_only()
            .columns(key)
            .filter(C::TenantId.eq(row.tenant_id))
            .filter(C::ExportId.eq(row.id))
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
        let content_ids = || {
            contents::Entity::find()
                .select_only()
                .column(C::ExportId)
                .filter(C::TenantId.eq(tenant))
                .filter(excludes_tombstone(Expr::val(tombstone.id)))
        };
        let own_ids = content_ids()
            .filter(C::ScopeKind.eq(tombstone.scope.kind.as_str()))
            .filter(C::ScopeId.eq(tombstone.scope.id))
            .into_query();
        let mut matches = Column::Id.in_subquery(own_ids);
        if let Some(record_id) = tombstone.covers_record_id {
            let covered_ids = content_ids()
                .filter(C::ScopeKind.eq(ScopeKind::Record.as_str()))
                .filter(C::ScopeId.eq(record_id))
                .into_query();
            matches = matches.or(Column::RecordErasureSince
                .lte(tombstone.created_at)
                .and(Column::Id.in_subquery(covered_ids)));
        }
        Entity::find()
            .filter(Column::TenantId.eq(tenant))
            .filter(Column::RevokedAt.is_null())
            .filter(matches)
            .filter(Column::RevocationSince.lte(tombstone.created_at))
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
        busy: Vec<Uuid>,
    ) -> Result<Option<Model>, DbErr> {
        let mut query = Entity::find()
            .filter(running())
            .filter(Column::RetainUntil.gt(now.fixed_offset()));
        if !skipped.is_empty() {
            query = query.filter(Column::Id.is_not_in(skipped));
        }
        if !busy.is_empty() {
            query = query.filter(Column::TenantId.is_not_in(busy));
        }
        query
            .order_by_asc(Column::StartedAt)
            .order_by_asc(Column::Id)
            .one(self.connection)
            .await
    }

    pub async fn progress(
        &self,
        id: Uuid,
        location: &str,
        done: i64,
        total: i64,
    ) -> Result<bool, DbErr> {
        let updated = Entity::update_many()
            .col_expr(Column::ProgressDone, Expr::value(done))
            .col_expr(Column::ProgressTotal, Expr::value(total))
            .filter(Column::Id.eq(id))
            .filter(attempt(location))
            .exec(self.connection)
            .await?;
        Ok(updated.rows_affected != 0)
    }

    pub async fn finish(
        &self,
        id: Uuid,
        location: &str,
        row: ActiveModel,
        now: DateTime<Utc>,
    ) -> Result<bool, DbErr> {
        let updated = Entity::update_many()
            .set(row)
            .filter(Column::Id.eq(id))
            .filter(attempt(location))
            .filter(export_is_voided().not())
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

    pub async fn referenced_locations(&self, keys: &[String]) -> Result<Vec<String>, DbErr> {
        Entity::find()
            .filter(Column::ReadyAt.is_not_null())
            .filter(Column::StorageKey.is_in(keys.iter().cloned()))
            .select_only()
            .column(Column::StorageKey)
            .into_tuple()
            .all(self.connection)
            .await
    }
}

fn running() -> Expr {
    Column::RunningScope
        .is_not_null()
        .and(Column::RevokedAt.is_null())
}

fn attempt(location: &str) -> Expr {
    running().and(Column::StorageKey.eq(location))
}

fn uncaught() -> Select<Entity> {
    Entity::find().filter(uncaught_filter())
}

fn uncaught_filter() -> Expr {
    Column::ReadyAt
        .is_not_null()
        .or(Column::RunningScope.is_null())
        .and(Column::CaughtUpAt.is_null())
        .and(Column::RevokedAt.is_null())
}

fn export_col(column: Column) -> Expr {
    Expr::col((Entity, column))
}

pub(crate) fn contents_match(
    export_id: Expr,
    record_erasure_since: Expr,
    tombstone: &TombstoneCols,
) -> Expr {
    use contents::{Column as C, Entity as Contents};
    Expr::exists(
        Query::select()
            .expr(Expr::val(1))
            .from(Contents)
            .and_where(Expr::col((Contents, C::TenantId)).eq(tombstone.tenant_id.clone()))
            .and_where(Expr::col((Contents, C::ExportId)).eq(export_id))
            .and_where(
                Expr::col((Contents, C::ScopeKind))
                    .eq(tombstone.scope_kind.clone())
                    .and(Expr::col((Contents, C::ScopeId)).eq(tombstone.scope_id.clone()))
                    .or(Expr::col((Contents, C::ScopeKind))
                        .eq(ScopeKind::Record.as_str())
                        .and(
                            Expr::col((Contents, C::ScopeId))
                                .eq(tombstone.covers_record_id.clone()),
                        )
                        .and(tombstone.created_at.clone().gte(record_erasure_since))),
            )
            .and_where(excludes_tombstone(tombstone.id.clone()))
            .to_owned(),
    )
}

fn excludes_tombstone(tombstone_id: Expr) -> Expr {
    let included = Expr::col((contents::Entity, contents::Column::IncludedTombstoneId));
    included.clone().is_null().or(included.ne(tombstone_id))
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

fn export_is_voided() -> Expr {
    export_col(Column::RevokedAt)
        .is_not_null()
        .or(matching_tombstone_exists(
            export_col(Column::TenantId),
            export_col(Column::RevocationSince),
            |tombstone| {
                contents_match(
                    export_col(Column::Id),
                    export_col(Column::RecordErasureSince),
                    &tombstone,
                )
                .and(
                    export_col(Column::CaughtUpAt)
                        .is_null()
                        .or(passed(&tombstone).not()),
                )
            },
        ))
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
        refuse: Expr::exists(query().and_where(export_is_voided()).to_owned()),
    }
}
