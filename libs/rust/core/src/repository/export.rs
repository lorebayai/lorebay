use chrono::{DateTime, Utc};
use sea_orm::sea_query::{Expr, LockBehavior, LockType, OnConflict};
use sea_orm::{
    ColumnTrait, Condition, ConnectionTrait, DbBackend, DbErr, EntityTrait, QueryFilter,
    QueryOrder, QuerySelect, Select,
};
use typed_builder::TypedBuilder;
use uuid::Uuid;

use crate::entity::export::{ActiveModel, Column, Entity, Model};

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
            .order_by_desc(Column::StartedAt)
            .order_by_desc(Column::Id)
            .one(self.connection)
            .await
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

    pub async fn by_tenant(
        &self,
        tenant: Uuid,
        after: Option<Uuid>,
        limit: u64,
    ) -> Result<Vec<Model>, DbErr> {
        let mut query = Entity::find().filter(Column::TenantId.eq(tenant));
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
        .filter(Column::RunningScope.is_not_null())
        .filter(Column::StorageKey.is_null())
}
